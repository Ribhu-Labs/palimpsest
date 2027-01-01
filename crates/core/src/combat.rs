//! What an attack hits, and the wounds that a fight leaves in the live level
//! (`docs/adr/0022-life-wildlife-and-combat.md`, "Attack and hunting").

use std::f64::consts::TAU;

use crate::{
    determinism::{Rng, child_seed},
    lookup::{dot, length, plane_at, unit},
    path_id::PathId,
};

/// Goes into the seeds of what is drawn here. No generator has this name.
const COMBAT: &str = "combat";
/// The radius of the cone of a ranged attack grows by this for each metre along the aim.
const SPREAD: f64 = 0.02;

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
    pub centre: [f64; 3],
    pub radius: f64,
    pub health: u32,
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
    let in_cone = |target: &Target| {
        let (along, across) = from_aim(target);
        along >= 0.0 && length(across) <= target.radius + SPREAD * along
    };
    let found = targets
        .into_iter()
        .filter(|target| away(target) <= weapon.reach && (!weapon.ranged || in_cone(target)))
        .min_by(|a, b| away(a).total_cmp(&away(b)).then_with(|| a.id.cmp(&b.id)))?;
    if !weapon.ranged {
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
        Target {
            id,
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
        // Up to 50 m the cone is no wider than the ball.
        assert_eq!(shots(0.0, 50.0), 1_000);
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
