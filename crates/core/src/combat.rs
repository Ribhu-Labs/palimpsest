//! What an attack hits, the wounds that a fight leaves in the live level, and what kills have left
//! behind, a part of the state (`docs/adr/0022-life-wildlife-and-combat.md`, "Attack and hunting").

use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::TAU,
};

use crate::{
    clock::GameTime,
    determinism::{Rng, child_seed},
    fact::{Position, StoredHerd, StoredResident},
    live::STEP,
    lookup::{dot, length, plane_at, unit, within},
    path_id::{Layer, PathId},
    wildlife::{BITES_WITHIN, Hunter, MOST_IN_A_HERD, regrown},
};

/// What kills have left behind (ADR 0022, C6 and C7). The herds, the numbers and who is dead
/// follow from the `killed` facts; what a dead resident was is in no fact. A save has the herds
/// and the dead as lines too.
#[derive(Clone, Default)]
pub(crate) struct Kills {
    /// The herds that were hunted, each as its last kill left it.
    pub herds: BTreeMap<PathId, StoredHerd>,
    /// By herd, the numbers of the animals that were killed.
    pub numbers: BTreeMap<PathId, BTreeSet<u64>>,
    /// The residents who were killed, each as the kill found them.
    pub dead: BTreeMap<PathId, StoredResident>,
}

impl Kills {
    /// Adds the kill of `target` at `time`, which left its herd with `left` animals, or changes
    /// nothing and says no where no game can have made it after the kills before it (C8). A kill
    /// of a resident takes a copy of `resident`, and of an animal there is nothing to copy.
    pub fn add(
        &mut self,
        target: &PathId,
        left: Option<u64>,
        time: GameTime,
        resident: Option<StoredResident>,
    ) -> bool {
        let (Some((herd, k)), Some(left)) = (herd_of(target), left) else {
            let first = herd_of(target).is_none() && !self.dead.contains_key(target);
            let Some(resident) = resident.filter(|_| first && left.is_none()) else {
                return false;
            };
            self.dead.insert(target.clone(), resident);
            return true;
        };
        if (self.numbers.get(&herd)).is_some_and(|killed| killed.contains(&k)) {
            return false;
        }
        // The count before this kill is at most this, whatever the world.
        let most = match self.herds.get(&herd) {
            None => MOST_IN_A_HERD,
            Some(before) => {
                let since = GameTime(time.0.saturating_sub(before.time.0));
                // In no time nothing grows, and nothing of the season changes.
                if since.0 == 0 && before.count != left.saturating_add(1) {
                    return false;
                }
                regrown(before.count, since, MOST_IN_A_HERD).min(MOST_IN_A_HERD)
            }
        };
        // A herd at zero has nothing to kill.
        if left >= most {
            return false;
        }
        let herd_now = StoredHerd { count: left, time };
        self.herds.insert(herd.clone(), herd_now);
        self.numbers.entry(herd).or_default().insert(k);
        true
    }
}

/// The herd and the number of the animal that `id` is the ID of, if it is the ID of one.
pub(crate) fn herd_of(id: &PathId) -> Option<(PathId, u64)> {
    let (herd, number) = id.path().rsplit_once('/')?;
    let herd = PathId::new(id.layer(), herd).ok()?;
    let k = number.parse::<u64>().ok()?;
    let animal = id.layer() == Layer::Gen && herd.slot().starts_with("herd-");
    // `00` is no number of an animal.
    (animal && k.to_string() == number).then_some((herd, k))
}

/// Goes into the seeds of what is drawn here. No generator has this name.
const COMBAT: &str = "combat";
/// The radius of the cone of a ranged attack grows by this for each metre along the aim.
const SPREAD: f64 = 0.02;

/// The eyes of the player are this high above their position, in metres, as the client's
/// camera is.
pub(crate) const EYES: f64 = 1.7;
/// A wound ends when the player is farther than this, in metres, from where they made it.
const LEAVE: f64 = 300.0;
const RESIDENT_HEIGHT: f64 = 1.8;
const RESIDENT_HEALTH: u32 = 100;
/// The health of an animal for each metre of its species' size.
const HEALTH_BY_SIZE: f64 = 50.0;
/// The widest target there is: an animal of the largest size.
pub(crate) const WIDEST: f64 = 100.0;

/// An attack without a weapon.
pub(crate) const UNARMED: Weapon = Weapon {
    damage: 10,
    reach: 2.0,
    ranged: false,
};

/// A weapon, or what the player does without one.
#[derive(Clone, Copy)]
pub(crate) struct Weapon {
    pub damage: u32,
    /// In metres, from the eye to the surface of a target.
    pub reach: f64,
    pub ranged: bool,
}

/// Something that can be hit: a ball.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Target {
    pub id: PathId,
    /// What it stands on.
    pub position: Position,
    pub centre: [f64; 3],
    pub radius: f64,
    pub health: u32,
}

impl Target {
    /// A ball that stands on `position`.
    fn on(id: PathId, position: &Position, across: f64, health: u32) -> Self {
        let radius = across / 2.0;
        Self {
            id,
            position: position.clone(),
            centre: above(position, radius),
            radius,
            health,
        }
    }

    /// An animal of a species of this size, which is 0.01 m or more.
    pub fn animal(id: PathId, position: &Position, size: f64) -> Self {
        let health = (size * HEALTH_BY_SIZE).ceil() as u32;
        Self::on(id, position, size, health)
    }

    pub fn resident(id: PathId, position: &Position) -> Self {
        Self::on(id, position, RESIDENT_HEIGHT, RESIDENT_HEALTH)
    }
}

/// `height` metres farther from the centre of the body than `position`.
fn above(position: &Position, height: f64) -> [f64; 3] {
    let up = unit(position.coordinates);
    [0, 1, 2].map(|k| position.coordinates[k] + height * up[k])
}

/// Where the eyes of a player at `position` are.
pub(crate) fn eyes(position: &Position) -> [f64; 3] {
    above(position, EYES)
}

/// An animal attacks once in this many time units: 2 s of motion (ADR 0022, N2).
const ATTACK_EVERY: u64 = 120 * STEP;
/// The points of health that a hit takes for each metre of the animal's size.
const DAMAGE_BY_SIZE: f64 = 10.0;
/// Goes into the seeds of the attacks of animals.
const ATTACKS: &str = "animal-attack";

/// The points of health that this animal takes in the step from the time `from` to `to` from a
/// player at `at`, if it is in reach, due and hits (ADR 0022, N5).
pub(crate) fn bite(seed: u64, hunter: &Hunter, at: &Position, from: u64, to: u64) -> Option<u32> {
    let reach = hunter.size / 2.0 + BITES_WITHIN;
    if length([0, 1, 2].map(|k| hunter.ground[k] - at.coordinates[k])) > reach {
        return None;
    }
    let seeded = |slot: &str| child_seed(seed, hunter.id.as_str(), ATTACKS, slot);
    let moment = seeded("due") % ATTACK_EVERY;
    let turn = |time: u64| time.saturating_add(moment) / ATTACK_EVERY;
    let hits = turn(from) != turn(to) && Rng::from_seed(seeded(&to.to_string())).below(2) == 0;
    hits.then(|| (hunter.size * DAMAGE_BY_SIZE).ceil() as u32)
}

/// An attack that no step has resolved yet.
pub(crate) struct Attack {
    /// `None` for one without a weapon.
    pub weapon: Option<PathId>,
    /// A unit vector along the axes of the player's body.
    pub aim: [f64; 3],
}

/// What the targets that live have lost. It is part of the live level alone.
#[derive(Default)]
pub(crate) struct Wounds(BTreeMap<PathId, Wound>);

struct Wound {
    taken: u32,
    /// Where the player was who hit it last.
    from: Position,
}

impl Wounds {
    /// Takes `damage` off a target that the player hits from `from`. True if that kills it.
    pub fn hurt(&mut self, target: &Target, damage: u32, from: &Position) -> bool {
        let before = self.0.remove(&target.id).map_or(0, |wound| wound.taken);
        let taken = before.saturating_add(damage);
        if taken >= target.health {
            return true;
        }
        let from = from.clone();
        self.0.insert(target.id.clone(), Wound { taken, from });
        false
    }

    /// Ends the wounds that the player, now at `at`, has left behind.
    pub fn keep_near(&mut self, at: &Position) {
        self.0.retain(|_, wound| within(&wound.from, at, LEAVE));
    }
}

/// The target that an attack hits from `eye` along the unit vector `aim`, at the game time
/// `time`, if it hits one. Their order does not matter.
pub(crate) fn hit(
    seed: u64,
    time: u64,
    eye: [f64; 3],
    aim: [f64; 3],
    weapon: Weapon,
    targets: Vec<Target>,
) -> Option<Target> {
    let off = |target: &Target| [0, 1, 2].map(|k| target.centre[k] - eye[k]);
    let away = |target: &Target| length(off(target)) - target.radius;
    // How far along the aim the centre is, and the way from the aim to it.
    let from_aim = |target: &Target| {
        let off = off(target);
        let along = dot(off, aim);
        (along, [0, 1, 2].map(|k| off[k] - along * aim[k]))
    };
    // A shot from inside a ball goes through it, wherever the aim is.
    let about = |target: &Target| length(off(target)) <= target.radius;
    let in_cone = |target: &Target| {
        let (along, across) = from_aim(target);
        about(target) || along >= 0.0 && length(across) <= target.radius + SPREAD * along
    };
    let found = targets
        .into_iter()
        .filter(|target| away(target) <= weapon.reach && (!weapon.ranged || in_cone(target)))
        .min_by(|a, b| away(a).total_cmp(&away(b)).then_with(|| a.id.cmp(&b.id)))?;
    if !weapon.ranged || about(&found) {
        return Some(found);
    }
    // Where in the circle of the cone, at the target's distance, the shot goes: every place of
    // it as likely as another.
    let (along, across) = from_aim(&found);
    let seed = child_seed(seed, found.id.as_str(), COMBAT, &time.to_string());
    let mut rng = Rng::from_seed(seed);
    let (sin, cos) = libm::sincos(TAU * rng.unit());
    let far = SPREAD * along * rng.unit().sqrt();
    let [first, second] = plane_at(aim);
    let miss = [0, 1, 2].map(|k| across[k] - far * (cos * first[k] + sin * second[k]));
    (length(miss) <= found.radius).then_some(found)
}

#[cfg(test)]
mod tests {
    use proptest::{array::uniform3, prelude::*};

    use super::*;

    const AHEAD: [f64; 3] = [1.0, 0.0, 0.0];

    fn ball(name: &str, centre: [f64; 3], radius: f64) -> Target {
        let id = format!("gen:/rim/lode/pebble/{name}").parse().unwrap();
        let body = "auth:/rim/lode/pebble".parse().unwrap();
        Target {
            id,
            position: Position {
                body,
                coordinates: centre,
            },
            centre,
            radius,
            health: 1,
        }
    }

    fn close(reach: f64) -> Weapon {
        Weapon {
            damage: 1,
            reach,
            ranged: false,
        }
    }

    fn far(reach: f64) -> Weapon {
        Weapon {
            ranged: true,
            ..close(reach)
        }
    }

    fn name(found: Option<Target>) -> Option<String> {
        found.map(|target| target.id.slot().to_owned())
    }

    /// From the origin, along the first axis, at the time 0.
    fn from_origin(weapon: Weapon, targets: &[Target]) -> Option<String> {
        name(hit(7, 0, [0.0; 3], AHEAD, weapon, targets.to_vec()))
    }

    /// C4 of ADR 0022: the 300 m count from where the player was at the last hit.
    #[test]
    fn a_wound_is_left_behind_by_the_distance_from_the_last_hit() {
        let target = Target {
            health: 500,
            ..ball("a", [-250.0, 0.0, 0.0], 0.6)
        };
        let at = |x| Position {
            body: target.position.body.clone(),
            coordinates: [x, 0.0, 0.0],
        };
        // At 250 the first hit and the target are over 300 m away, and the last hit is not. At
        // -320 it is the other way about.
        for (end, kept) in [
            (250.0, true),
            (-320.0, false),
            (300.0, true),
            (300.01, false),
        ] {
            let mut wounds = Wounds::default();
            for from in [-100.0, 0.0] {
                assert!(!wounds.hurt(&target, 1, &at(from)));
            }
            wounds.keep_near(&at(end));
            assert_eq!(wounds.0.contains_key(&target.id), kept, "{end}");
        }
    }

    /// ADR 0022: the numbers of the targets, of the eyes of the player and of a blow
    /// without a weapon.
    #[test]
    fn the_numbers_of_the_targets_the_eyes_and_a_bare_blow() {
        let stood = ball("a", [10.0, 0.0, 0.0], 0.0);
        let target = Target::resident(stood.id, &stood.position);
        let found = (target.radius, target.centre, target.health);
        assert_eq!(found, (0.9, [10.9, 0.0, 0.0], 100));
        assert_eq!(eyes(&stood.position), [11.7, 0.0, 0.0]);
        // 50 of health for each metre of an animal's size.
        let stood = ball("a", [10.0, 0.0, 0.0], 0.0);
        let animal = Target::animal(stood.id, &stood.position, 100.0);
        assert_eq!((animal.radius, animal.health), (50.0, 5_000));
        // A blow without a weapon reaches 2 m.
        let blow = |surface: f64| {
            let one = vec![ball("a", [1.0 + surface, 0.0, 0.0], 1.0)];
            hit(7, 0, [0.0; 3], AHEAD, UNARMED, one).is_some()
        };
        assert!(blow(2.0) && !blow(2.001));
    }

    #[test]
    fn close_up_the_nearest_surface_in_reach_is_hit_wherever_the_aim_is() {
        // The second has its centre farther and its surface nearer.
        let two = [
            ball("a", [0.0, 1.5, 0.0], 0.1),
            ball("b", [-2.0, 0.0, 0.0], 1.0),
        ];
        assert_eq!(from_origin(close(2.0), &two), Some("b".into()));
    }

    #[test]
    fn reach_is_from_the_eye_to_the_surface() {
        let one = [ball("a", [0.0, 3.0, 4.0], 0.5)];
        for weapon in [close(4.5), far(4.5)] {
            let aim = [0.0, 0.6, 0.8];
            let found = hit(7, 0, [0.0; 3], aim, weapon, one.to_vec());
            assert_eq!(name(found), Some("a".into()));
            let short = Weapon {
                reach: 4.5f64.next_down(),
                ..weapon
            };
            assert_eq!(hit(7, 0, [0.0; 3], aim, short, one.to_vec()), None);
        }
    }

    #[test]
    fn a_target_about_the_eye_is_hit_by_both_kinds() {
        let one = [ball("a", [0.0; 3], 0.5)];
        assert_eq!(from_origin(close(1.0), &one), Some("a".into()));
        assert_eq!(from_origin(far(1.0), &one), Some("a".into()));
        // A shot from inside a ball goes through it, also one aimed away from its centre.
        let behind = vec![ball("a", [-0.5, 0.0, -0.7], 0.9)];
        for time in 0..100 {
            let found = hit(7, time, [0.0; 3], AHEAD, far(1.0), behind.clone());
            assert_eq!(name(found), Some("a".into()), "{time}");
        }
    }

    /// A ball of radius 1 at 100 m: the cone is 2 m wide there, so the two meet up to 3 m off
    /// the aim.
    #[test]
    fn at_range_the_cone_widens_with_the_distance() {
        let shots = |across: f64, along: f64| {
            let one = vec![ball("a", [along, across, 0.0], 1.0)];
            let hits = (0..1_000)
                .filter(|&time| hit(7, time, [0.0; 3], AHEAD, far(200.0), one.clone()).is_some());
            hits.count()
        };
        // Up to 50 m the cone is no wider than the ball, and beyond that it is.
        assert_eq!(shots(0.0, 50.0), 1_000);
        assert!(shots(0.0, 50.1) < 1_000);
        // One shot in four goes through a circle of half the radius of the cone.
        assert!(
            (200..300).contains(&shots(0.0, 100.0)),
            "{}",
            shots(0.0, 100.0)
        );
        assert!(
            (1..100).contains(&shots(2.5, 100.0)),
            "{}",
            shots(2.5, 100.0)
        );
        assert_eq!(shots(3.001, 100.0), 0);
        assert_eq!(shots(0.0, -10.0), 0);
    }

    #[test]
    fn the_shot_is_drawn_from_the_seed_the_target_and_the_time() {
        let shots = |seed, slot: &str| -> Vec<bool> {
            let one = vec![ball(slot, [100.0, 0.0, 0.0], 1.0)];
            (0..64)
                .map(|time| hit(seed, time, [0.0; 3], AHEAD, far(200.0), one.clone()).is_some())
                .collect()
        };
        assert_eq!(shots(7, "a"), shots(7, "a"));
        assert_ne!(shots(7, "a"), shots(8, "a"));
        assert_ne!(shots(7, "a"), shots(7, "b"));
    }

    /// The nearer one, off the aim, is the one aimed at. A shot that misses it does not go on to
    /// the farther one.
    #[test]
    fn at_range_the_nearest_in_the_cone_is_aimed_at() {
        let two = vec![
            ball("far", [40.0, 0.0, 0.0], 1.0),
            ball("near", [20.0, 1.3, 0.0], 1.0),
        ];
        let found: Vec<_> = (0..200)
            .map(|time| name(hit(7, time, [0.0; 3], AHEAD, far(200.0), two.clone())))
            .collect();
        assert!(found.contains(&None));
        assert!(found.contains(&Some("near".into())));
        assert!(!found.contains(&Some("far".into())));
    }

    #[test]
    fn of_targets_as_near_the_one_whose_id_comes_first_is_hit() {
        let a = ball("a", [0.0, 2.0, 0.0], 1.0);
        let b = ball("b", [0.0, -2.0, 0.0], 1.0);
        for two in [[a.clone(), b.clone()], [b, a]] {
            assert_eq!(from_origin(close(5.0), &two), Some("a".into()));
        }
    }

    fn places() -> impl Strategy<Value = [f64; 3]> {
        uniform3(-50.0..50.0)
    }

    proptest! {
        /// Whatever is where, their order says nothing, and what is hit is one of them and in
        /// reach.
        #[test]
        fn the_order_of_the_targets_does_not_matter(
            eye in places(),
            to in places(),
            balls in prop::collection::vec((places(), 0.005..50.0), 0..6),
            reach in 0.1..300.0,
            ranged in any::<bool>(),
            time in any::<u64>(),
        ) {
            let aim = unit(to);
            prop_assume!(aim.iter().all(|x| x.is_finite()));
            let names = ["a", "b", "c", "d", "e", "f"];
            let mut targets: Vec<_> = (balls.iter().zip(names))
                .map(|(&(centre, radius), slot)| ball(slot, centre, radius))
                .collect();
            let weapon = Weapon { ranged, ..close(reach) };
            let found = hit(7, time, eye, aim, weapon, targets.clone());
            targets.reverse();
            prop_assert_eq!(&found, &hit(7, time, eye, aim, weapon, targets.clone()));
            if let Some(found) = found {
                let off = [0, 1, 2].map(|k| found.centre[k] - eye[k]);
                prop_assert!(length(off) - found.radius <= reach);
                prop_assert!(targets.contains(&found));
            }
        }
    }
}
