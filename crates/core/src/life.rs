//! The condition of the player: what eating, drinking, sleeping and medicine give, and what the
//! time, a harmful environment and animals take (`docs/adr/0022-life-wildlife-and-combat.md`). It
//! follows from the facts and the game time, and is never stored.

use crate::{clock::GameTime, environment::Environment};

/// The shortest [`Command::Sleep`](crate::command::Command::Sleep).
pub const LEAST_SLEEP: GameTime = GameTime(6 * GameTime::HOUR.0);

/// What harms, as an item kind names what it `protects` against.
pub(crate) const HARMS: [&str; 4] = ["oxygen", "temperature", "radiation", "toxins"];

/// Full health, and the most of each need.
const MOST: u32 = 100;
/// The least that the needs leave of the ceiling of health, so that they never kill.
const FLOOR: u32 = 25;
/// How much health one sleep mends.
const SLEEP_HEALS: u32 = 25;
/// The time in which each need grows from 0 to [`MOST`].
const HUNGER_FULL: GameTime = GameTime(3 * GameTime::DAY.0);
const THIRST_FULL: GameTime = GameTime(2 * GameTime::DAY.0);
const FATIGUE_FULL: GameTime = GameTime::DAY;

/// Health is counted in this many parts of a point, the time units of an hour: so a harm of whole
/// points per hour takes a whole number of parts in each unit of time.
const POINT: u64 = GameTime::HOUR.0;

/// What each of [`HARMS`] takes, in points of health per standard hour.
pub(crate) type Harm = [u32; 4];

/// The most that each harm takes: what the ranges of an environment can give.
const MOST_HARM: Harm = [120, 99_680, 99_999_999, 100];

/// What an environment takes from a player whom nothing protects (ADR 0022, E1).
pub(crate) fn harm_of(environment: &Environment) -> Harm {
    // Rounded up, and 0 for what does not reach past the threshold.
    let past = |x: f64, most: u32| (libm::ceil(x) as u32).min(most);
    let [oxygen, temperature, radiation, toxins] = MOST_HARM;
    let lack = 10_000.0 - environment.pressure * environment.oxygen;
    [
        past(lack * 120.0 / 10_000.0, oxygen),
        past(230.0 - environment.temperature, temperature)
            + past(environment.temperature - 320.0, temperature),
        past(environment.radiation * 1.0e5 - 1.0, radiation),
        past((environment.toxicity - 0.5) * 200.0, toxins),
    ]
}

/// What [`Core::condition`](crate::command::Core::condition) gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Condition {
    /// From 0, dead, to 100, rounded up, and at most `ceiling`.
    pub health: u32,
    /// The most that `health` can be now: the needs lower it from 100.
    pub ceiling: u32,
    /// From 0, fed, to 100.
    pub hunger: u32,
    /// From 0 to 100.
    pub thirst: u32,
    /// From 0, rested, to 100.
    pub fatigue: u32,
    /// What a lack of oxygen takes from the player, in points of health per standard hour, as
    /// the last `endured` says it: 0 where there was none, or something protected them. A new
    /// game, a command and a live step write one where that has changed, so a throw shows with the
    /// next live step or accepted command.
    pub oxygen: u32,
    /// The same of heat or cold.
    pub temperature: u32,
    /// The same of radiation.
    pub radiation: u32,
    /// The same of toxins.
    pub toxins: u32,
    /// Whether `health` is 0. Then only a load goes on.
    pub dead: bool,
}

/// What the facts of use, sleep, exposure and hurts leave, from which [`Condition`] follows at any
/// later time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Life {
    /// When the player last ate, drank and slept: the start of the game where they never did.
    ate: GameTime,
    drank: GameTime,
    slept: GameTime,
    /// What the player had left at `since`, in parts of a point, at most the ceiling then.
    health: u64,
    since: GameTime,
    /// What takes from the health from `since` on.
    harm: Harm,
    /// When the health reaches 0, if it does. It follows from the other fields, and is kept so
    /// that no live step has to look for it.
    dies: Option<GameTime>,
}

impl Default for Life {
    fn default() -> Self {
        let start = GameTime::default();
        Self {
            ate: start,
            drank: start,
            slept: start,
            health: u64::from(MOST) * POINT,
            since: start,
            harm: Harm::default(),
            dies: None,
        }
    }
}

impl Life {
    /// The condition at `now`, which is no earlier than `since`.
    pub fn at(&self, now: GameTime) -> Condition {
        let [hunger, thirst, fatigue] = self.needs(now);
        let [oxygen, temperature, radiation, toxins] = self.harm;
        let health = self.health_at(now);
        Condition {
            health: u32::try_from(health.div_ceil(POINT)).expect("at most MOST"),
            ceiling: self.ceiling(now),
            hunger,
            thirst,
            fatigue,
            oxygen,
            temperature,
            radiation,
            toxins,
            dead: health == 0,
        }
    }

    /// Hunger, thirst and fatigue at `now`.
    fn needs(&self, now: GameTime) -> [u32; 3] {
        self.lasts().map(|(last, full)| {
            let points = (now.0 - last.0).min(full.0) * u64::from(MOST) / full.0;
            u32::try_from(points).expect("at most MOST")
        })
    }

    /// Of each need: when it was last met, and how long it then takes to grow to [`MOST`].
    fn lasts(&self) -> [(GameTime, GameTime); 3] {
        [
            (self.ate, HUNGER_FULL),
            (self.drank, THIRST_FULL),
            (self.slept, FATIGUE_FULL),
        ]
    }

    fn ceiling(&self, now: GameTime) -> u32 {
        let needs: u32 = self.needs(now).iter().sum();
        MOST - (MOST - FLOOR) * needs / (3 * MOST)
    }

    /// Each time after `since` at which a need grows by a point, which is when the ceiling can
    /// fall, with the ceiling from then on in parts.
    fn falls(&self) -> impl Iterator<Item = (GameTime, u64)> {
        let grows = |(last, full): (GameTime, GameTime)| {
            (1..=u64::from(MOST)).map(move |point| {
                let after = (point * full.0).div_ceil(u64::from(MOST));
                GameTime(last.0.saturating_add(after))
            })
        };
        let times = self.lasts().into_iter().flat_map(grows);
        let later = times.filter(|at| *at > self.since);
        later.map(|at| (at, u64::from(self.ceiling(at)) * POINT))
    }

    /// The parts of health that the harm takes in each unit of time.
    fn rate(&self) -> u64 {
        self.harm.iter().map(|&harm| u64::from(harm)).sum()
    }

    /// What is left of the health at `now`, in parts. The harm takes from the health, which is
    /// never above the ceiling: so it also takes from what each fall of the ceiling has left.
    pub fn health_at(&self, now: GameTime) -> u64 {
        let rate = self.rate();
        let left = |from: GameTime, health: u64| {
            health.saturating_sub(rate.saturating_mul(now.0 - from.0))
        };
        let health = left(self.since, self.health).min(u64::from(self.ceiling(now)) * POINT);
        if rate == 0 {
            return health;
        }
        let falls = self.falls().filter(|(at, _)| *at <= now);
        falls
            .map(|(at, ceiling)| left(at, ceiling))
            .fold(health, u64::min)
    }

    /// When the health reaches 0 by the closed form of [`Life::health_at`].
    fn death(&self) -> Option<GameTime> {
        // Of a bite, with no harm to take the rest (N6).
        if self.health == 0 {
            return Some(self.since);
        }
        let rate = self.rate();
        if rate == 0 {
            return None;
        }
        let after = |from: GameTime, health: u64| from.0.saturating_add(health.div_ceil(rate));
        let falls = self.falls().map(|(at, ceiling)| after(at, ceiling));
        let death = falls.fold(after(self.since, self.health), u64::min);
        Some(GameTime(death))
    }

    /// When the player dies, unless something protects, mends or hurts them first.
    pub fn dies(&self) -> Option<GameTime> {
        self.dies
    }

    /// Whether the player is dead at `now`.
    pub fn dead(&self, now: GameTime) -> bool {
        self.dies.is_some_and(|dies| dies <= now)
    }

    /// What takes from the health since the last use, sleep or `endured`.
    pub fn harm(&self) -> Harm {
        self.harm
    }

    /// From `since` on the player has `health` left, and `harm` takes from it.
    fn set(&mut self, since: GameTime, health: u64, harm: Harm) {
        self.since = since;
        self.health = health;
        self.harm = harm;
        self.dies = self.death();
    }

    /// What is left of the health at `now`, in parts, after hits that take `points`.
    pub fn health_after(&self, now: GameTime, points: u32) -> u64 {
        let taken = u64::from(points) * POINT;
        self.health_at(now).saturating_sub(taken)
    }

    /// Takes what an `endured` at `now` says, if a game can have it: says whether it can.
    pub fn endured(&mut self, now: GameTime, health: u64, harm: Harm) -> bool {
        let fits = health <= u64::from(self.ceiling(now)) * POINT
            && harm.iter().zip(MOST_HARM).all(|(&harm, most)| harm <= most);
        if fits {
            self.set(now, health, harm);
        }
        fits
    }

    /// Adds `points` to `health`, which is what is left at `now`. What is mended above the
    /// ceiling is lost.
    fn mend(&mut self, now: GameTime, health: u64, points: u32) {
        let mended = health.saturating_add(u64::from(points) * POINT);
        let ceiling = u64::from(self.ceiling(now)) * POINT;
        self.set(now, mended.min(ceiling), self.harm);
    }

    /// What a use at `now` gives.
    pub fn used(&mut self, now: GameTime, feeds: bool, waters: bool, heals: u32) {
        let health = self.health_at(now);
        if feeds {
            self.ate = now;
        }
        if waters {
            self.drank = now;
        }
        self.mend(now, health, heals);
    }

    /// What a sleep that ends at `now` gives.
    pub fn slept(&mut self, now: GameTime) {
        let health = self.health_at(now);
        self.slept = now;
        self.mend(now, health, SLEEP_HEALS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generator can give a body more than a pack can: no harm is more than an `endured` takes.
    #[test]
    fn no_environment_takes_more_than_the_most() {
        let environment = Environment {
            pressure: 0.0,
            oxygen: 0.0,
            temperature: f64::MAX,
            radiation: f64::MAX,
            toxicity: f64::MAX,
        };
        assert_eq!(harm_of(&environment), MOST_HARM);
    }
}
