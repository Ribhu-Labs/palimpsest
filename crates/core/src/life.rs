//! The condition of the player: what eating, drinking, sleeping and medicine give, and what the
//! time takes (`docs/adr/0022-life-wildlife-and-combat.md`). It follows from the facts and the
//! game time, and is never stored.

use crate::clock::GameTime;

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

/// What [`Core::condition`](crate::command::Core::condition) gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Condition {
    /// From 0 to 100, and at most `ceiling`.
    pub health: u32,
    /// The most that `health` can be now: the needs lower it from 100.
    pub ceiling: u32,
    /// From 0, fed, to 100.
    pub hunger: u32,
    /// From 0 to 100.
    pub thirst: u32,
    /// From 0, rested, to 100.
    pub fatigue: u32,
}

/// What the facts of use and sleep leave, from which [`Condition`] follows at any later time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Life {
    /// When the player last ate, drank and slept: the start of the game where they never did.
    ate: GameTime,
    drank: GameTime,
    slept: GameTime,
    /// As the last use or sleep left it, with what it mended. [`Life::at`] holds it under the
    /// ceiling.
    health: u32,
}

impl Default for Life {
    fn default() -> Self {
        let start = GameTime::default();
        Self {
            ate: start,
            drank: start,
            slept: start,
            health: MOST,
        }
    }
}

impl Life {
    /// The condition at `now`, which is no earlier than the last use or sleep.
    pub fn at(&self, now: GameTime) -> Condition {
        let need = |since: GameTime, full: GameTime| {
            let points = (now.0 - since.0).min(full.0) * u64::from(MOST) / full.0;
            u32::try_from(points).expect("at most MOST")
        };
        let hunger = need(self.ate, HUNGER_FULL);
        let thirst = need(self.drank, THIRST_FULL);
        let fatigue = need(self.slept, FATIGUE_FULL);
        let ceiling = MOST - (MOST - FLOOR) * (hunger + thirst + fatigue) / (3 * MOST);
        // The ceiling only falls between two uses or sleeps, so the lowest that it was since the
        // last one is what it is now.
        let health = self.health.min(ceiling);
        Condition {
            health,
            ceiling,
            hunger,
            thirst,
            fatigue,
        }
    }

    /// What a use at `now` gives.
    pub fn used(&mut self, now: GameTime, feeds: bool, waters: bool, heals: u32) {
        // The health of now: what was mended above the ceiling is lost.
        let health = self.at(now).health;
        if feeds {
            self.ate = now;
        }
        if waters {
            self.drank = now;
        }
        self.health = health.saturating_add(heals);
    }

    /// What a sleep that ends at `now` gives.
    pub fn slept(&mut self, now: GameTime) {
        let health = self.at(now).health;
        self.slept = now;
        self.health = health.saturating_add(SLEEP_HEALS);
    }
}
