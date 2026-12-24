//! Bodies on rails: where an orbit and a rotation have a body at a game time, computed from
//! the time and never by stepping (`docs/adr/0007-frames-and-celestial-motion.md`).

use std::f64::consts::{PI, TAU};

use crate::clock::GameTime;

/// A Kepler orbit around a parent, whose centre is the origin. The axes do not turn: those
/// of the system frame. Lengths are in metres and angles in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub semi_major_axis: f64,
    pub eccentricity: f64,
    /// The angle between the plane of the orbit and that of the first two axes.
    pub inclination: f64,
    /// From the first axis to where the body crosses that plane towards the third axis.
    pub ascending_node: f64,
    /// From there to the point nearest to the parent, in the direction of the motion.
    pub argument_of_periapsis: f64,
    /// The mean anomaly when the game starts.
    pub mean_anomaly_at_epoch: f64,
}

/// Where an orbit has a body at a game time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnOrbit {
    /// From the centre of the parent, in metres.
    pub position: [f64; 3],
    /// How many steps the solver of Kepler's equation took. No time takes more than another.
    pub iterations: u32,
}

impl Orbit {
    /// The time of one revolution in seconds, by Kepler's third law. `gm` is the
    /// gravitational parameter of the parent, in m^3/s^2. `None` if the axis or `gm` is not
    /// a finite number above 0, if the axis divided by `gm` is too large or too small for
    /// one, or if the period is not a normal number above 0.
    pub fn period(&self, gm: f64) -> Option<f64> {
        // In this order, because the cube of a large axis, or a turn times it, can be too
        // large for a number when the period is not.
        let period = self.semi_major_axis * libm::sqrt(self.semi_major_axis / gm) * TAU;
        // A wrong axis or `gm` gives 0, less, an infinity or NaN.
        (f64::MIN_POSITIVE..f64::INFINITY)
            .contains(&period)
            .then_some(period)
    }

    /// Where the body is at `time`. `gm` is that of the parent, as for the period. `None` if
    /// there is no period, if the eccentricity is not at least 0 and below 1, or if an angle
    /// is not finite.
    pub fn position(&self, gm: f64, time: GameTime) -> Option<OnOrbit> {
        let angles = [
            self.inclination,
            self.ascending_node,
            self.argument_of_periapsis,
            self.mean_anomaly_at_epoch,
        ];
        if !(0.0..1.0).contains(&self.eccentricity) || !angles.iter().all(|x| x.is_finite()) {
            return None;
        }
        let turned = turns(time, self.period(gm)?);
        let mean = libm::fmod(
            libm::fmod(self.mean_anomaly_at_epoch, TAU) + TAU * turned,
            TAU,
        );
        let e = self.eccentricity;
        let (anomaly, iterations) = eccentric_anomaly(mean, e);

        // In the plane of the orbit, with the first axis to the point nearest to the parent.
        let along = self.semi_major_axis * (libm::cos(anomaly) - e);
        let narrow = libm::sqrt((1.0 - e) * (1.0 + e));
        let across = self.semi_major_axis * narrow * libm::sin(anomaly);
        let (sin_w, cos_w) = libm::sincos(self.argument_of_periapsis);
        let (sin_i, cos_i) = libm::sincos(self.inclination);
        let (sin_n, cos_n) = libm::sincos(self.ascending_node);
        // From the ascending node, and a quarter turn on from it.
        let node = along * cos_w - across * sin_w;
        let on = along * sin_w + across * cos_w;
        Some(OnOrbit {
            position: [
                node * cos_n - on * cos_i * sin_n,
                node * sin_n + on * cos_i * cos_n,
                on * sin_i,
            ],
            iterations,
        })
    }
}

/// How a body turns about its own axis, towards the east and at an even rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotation {
    /// The time of one turn against the stars, in seconds.
    pub period: f64,
    /// The angle in radians between the pole and the third axis of the system frame. The
    /// pole leans away from the second axis, and stays so.
    pub axial_tilt: f64,
}

impl Rotation {
    /// The three axes that turn with the body, at `time`, as unit vectors of the system
    /// frame. The third one is the pole. The first one is that of the system frame when the
    /// game starts. `None` if the period is not a normal number above 0, or if the tilt is
    /// not finite.
    pub fn axes(&self, time: GameTime) -> Option<[[f64; 3]; 3]> {
        let turns_at_all = (f64::MIN_POSITIVE..f64::INFINITY).contains(&self.period);
        if !turns_at_all || !self.axial_tilt.is_finite() {
            return None;
        }
        let (sin, cos) = libm::sincos(TAU * turns(time, self.period));
        let (sin_t, cos_t) = libm::sincos(self.axial_tilt);
        Some([
            [cos, sin * cos_t, sin * sin_t],
            [-sin, cos * cos_t, cos * sin_t],
            [0.0, -sin_t, cos_t],
        ])
    }
}

/// The part of a turn made since the last whole one, from 0 to 1. `period` is in seconds.
fn turns(time: GameTime, period: f64) -> f64 {
    let units = period * GameTime::SECOND.0 as f64;
    libm::fmod(time.0 as f64, units) / units
}

/// Enough for every eccentricity below 1. For 0.9, seven give a place within 1e-9 of the axis
/// (measured: ADR 0007).
const ITERATIONS: u32 = 40;

/// The solution `E` of Kepler's equation, `E - e sin E = mean`, for a `mean` from -2 pi to
/// 2 pi,
/// and the number of steps taken.
fn eccentric_anomaly(mean: f64, e: f64) -> (f64, u32) {
    let (target, mut iterations) = (mean.abs(), 0);
    // The left side curves upward to pi and downward from there. This start is above a
    // solution below pi and below one above it, so each step of Newton's method comes nearer
    // from the same side, and none leaps away.
    let mut anomaly = if target + e > PI { PI } else { target + e };
    while iterations < ITERATIONS {
        let (sin, cos) = libm::sincos(anomaly);
        anomaly -= (anomaly - e * sin - target) / (1.0 - e * cos);
        iterations += 1;
    }
    (anomaly.copysign(mean), iterations)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::f64::consts::FRAC_PI_2;

    use proptest::{prop_assert, proptest};

    fn circle(semi_major_axis: f64) -> Orbit {
        Orbit {
            semi_major_axis,
            eccentricity: 0.0,
            inclination: 0.0,
            ascending_node: 0.0,
            argument_of_periapsis: 0.0,
            mean_anomaly_at_epoch: 0.0,
        }
    }

    #[test]
    fn the_period_is_that_of_keplers_third_law() {
        // Worked out by hand: a^3 / gm = 4, so the period is 2 turns of 2 pi seconds.
        let period = circle(200.0).period(2_000_000.0).unwrap();
        assert!((period - 2.0 * TAU).abs() < 1e-14, "{period}");
    }

    /// What makes the period of an orbit with this axis `seconds`.
    fn gm_for(axis: f64, seconds: f64) -> f64 {
        TAU * TAU * axis * axis * axis / (seconds * seconds)
    }

    fn seconds(seconds: u64) -> GameTime {
        GameTime(seconds * GameTime::SECOND.0)
    }

    #[track_caller]
    fn assert_near(found: [f64; 3], expected: [f64; 3], within: f64) {
        let off = [0, 1, 2].map(|k| (found[k] - expected[k]).abs());
        assert!(
            off.iter().all(|x| *x <= within),
            "{found:?} is not {expected:?}"
        );
    }

    #[test]
    fn a_body_on_a_circle_goes_round_in_equal_times() {
        let orbit = circle(1_000.0);
        let gm = gm_for(1_000.0, 240.0);
        for (time, expected) in [
            (0, [1_000.0, 0.0, 0.0]),
            (60, [0.0, 1_000.0, 0.0]),
            (120, [-1_000.0, 0.0, 0.0]),
            (180, [0.0, -1_000.0, 0.0]),
            (240, [1_000.0, 0.0, 0.0]),
        ] {
            let found = orbit.position(gm, seconds(time)).unwrap().position;
            assert_near(found, expected, 1e-6);
        }
    }

    #[test]
    fn each_angle_of_an_orbit_turns_it_as_it_says() {
        const Q: f64 = FRAC_PI_2;
        // Inclination, ascending node and argument of periapsis; then the direction of the
        // point nearest to the parent, and that a quarter turn on from it.
        for ([i, node, periapsis], nearest, quarter) in [
            ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([Q, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, Q, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
            ([Q, Q, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([Q, 0.0, Q], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
        ] {
            let mut orbit = Orbit {
                inclination: i,
                ascending_node: node,
                argument_of_periapsis: periapsis,
                ..circle(1_000.0)
            };
            let gm = gm_for(1_000.0, 240.0);
            let found = orbit.position(gm, seconds(60)).unwrap().position;
            assert_near(found, quarter.map(|x: f64| x * 1_000.0), 1e-6);

            orbit.eccentricity = 0.25;
            let found = orbit.position(gm, seconds(0)).unwrap().position;
            assert_near(found, nearest.map(|x: f64| x * 750.0), 1e-6);
            let found = orbit.position(gm, seconds(120)).unwrap().position;
            assert_near(found, nearest.map(|x: f64| x * -1_250.0), 1e-6);
        }
    }

    /// The root between 0 and 2 pi by halving, which needs no good start.
    fn by_halving(mean: f64, eccentricity: f64) -> f64 {
        let (mut low, mut high) = (0.0, TAU);
        for _ in 0..200 {
            let middle = (low + high) / 2.0;
            if middle - eccentricity * middle.sin() < mean {
                low = middle;
            } else {
                high = middle;
            }
        }
        high
    }

    /// Every eccentricity that an orbit can have, up to the last number below 1.
    #[test]
    fn keplers_equation_is_solved_for_every_eccentricity() {
        let even = (0..=400).map(|k| PI * f64::from(k) / 400.0);
        let small = (1..160).map(|k| 10f64.powf(-f64::from(k) / 10.0));
        let means: Vec<f64> = even
            .chain(small.clone())
            .chain(small.map(|x| PI - x))
            .collect();
        for eccentricity in [0.0, 0.1, 0.5, 0.9, 0.99, 0.999_999, 1.0f64.next_down()] {
            let place = |anomaly: f64| {
                let narrow = ((1.0 - eccentricity) * (1.0 + eccentricity)).sqrt();
                [anomaly.cos() - eccentricity, narrow * anomaly.sin(), 0.0]
            };
            // Next to 2 pi, and with an eccentricity next to 1, the last bit of the mean
            // anomaly moves the place by more than 1e-12.
            let second = means.iter().map(|x| (TAU - x, 1e-9));
            for (mean, within) in means.iter().map(|x| (*x, 1e-12)).chain(second) {
                let expected = by_halving(mean, eccentricity);
                let (found, _) = eccentric_anomaly(mean, eccentricity);
                assert_near(place(found), place(expected), within);
                assert_eq!(eccentric_anomaly(-mean, eccentricity).0, -found);
            }
        }
    }

    #[test]
    fn a_body_is_in_the_same_place_after_ten_thousand_years_of_periods() {
        // Of about 4.6 days, and a whole number of time units, so that no time is rounded.
        let period = 23_999_999;
        let orbit = Orbit {
            eccentricity: 0.3,
            mean_anomaly_at_epoch: 1.0,
            ..circle(2e8)
        };
        let gm = gm_for(2e8, period as f64 / 60.0);
        let years = 10_000 * 366 * GameTime::DAY.0;
        for after in [0, 1, 7_000_000, period - 1] {
            let at = |time| orbit.position(gm, GameTime(time)).unwrap().position;
            for revolutions in [1, 1_000, years / period + 1] {
                assert_near(at(revolutions * period + after), at(after), 1e-9 * 2e8);
            }
        }
    }

    #[test]
    fn a_whole_turn_of_the_mean_anomaly_changes_nothing() {
        let gm = gm_for(1.0, 1_000.0);
        for eccentricity in [0.0, 0.9, 0.999_999] {
            let at = |mean_anomaly_at_epoch, time| {
                let orbit = Orbit {
                    eccentricity,
                    mean_anomaly_at_epoch,
                    ..circle(1.0)
                };
                orbit.position(gm, seconds(time)).unwrap().position
            };
            for time in 0..1_000 {
                assert_near(at(6.0, time), at(6.0 - TAU, time), 1e-9);
            }
        }
    }

    #[test]
    fn a_body_with_a_huge_mean_anomaly_still_moves() {
        let orbit = Orbit {
            mean_anomaly_at_epoch: 1e300,
            ..circle(1.0)
        };
        let gm = gm_for(1.0, 240.0);
        let at = |time| orbit.position(gm, seconds(time)).unwrap().position;
        assert_near(at(120), at(0).map(|x| -x), 1e-9);
    }

    #[test]
    fn the_work_does_not_depend_on_the_time_or_on_an_earlier_call() {
        let orbit = Orbit {
            eccentricity: 0.6,
            ..circle(1e9)
        };
        let at = |time| orbit.position(1e15, GameTime(time)).unwrap();
        let first = at(0);
        assert!(first.iterations > 0);
        // Over more than one revolution, which takes about 73 days.
        let days = (1..100).map(|day| day * GameTime::DAY.0);
        for time in days.chain([1, u64::MAX]) {
            assert_eq!(at(time).iterations, first.iterations);
        }
        assert_eq!(at(0), first);
    }

    const NOT_FINITE: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

    #[test]
    fn an_axis_or_a_gm_that_gives_no_period_has_none() {
        let [nan, inf, less] = NOT_FINITE;
        for (axis, gm) in [
            (0.0, 1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
            (nan, 1.0),
            (inf, 1.0),
            (less, 1.0),
            (1.0, 0.0),
            (1.0, -0.0),
            (1.0, -1.0),
            (1.0, nan),
            (1.0, inf),
            (1.0, less),
            (0.0, 0.0),
            (inf, inf),
            // Too long and too short for a number.
            (1e300, 1.0),
            (1e-200, 1e200),
        ] {
            assert_eq!(circle(axis).period(gm), None, "{axis} {gm}");
            let found = circle(axis).position(gm, GameTime(60));
            assert_eq!(found, None, "{axis} {gm}");
        }
    }

    #[test]
    fn an_eccentricity_outside_its_range_has_no_position() {
        for eccentricity in [-0.1, 1.0, 1.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let orbit = Orbit {
                eccentricity,
                ..circle(1e9)
            };
            let found = orbit.position(1e15, GameTime(60));
            assert_eq!(found, None, "{eccentricity}");
        }
    }

    #[test]
    fn an_angle_that_is_not_finite_has_no_position() {
        for angle in NOT_FINITE {
            for orbit in [
                Orbit {
                    inclination: angle,
                    ..circle(1e9)
                },
                Orbit {
                    ascending_node: angle,
                    ..circle(1e9)
                },
                Orbit {
                    argument_of_periapsis: angle,
                    ..circle(1e9)
                },
                Orbit {
                    mean_anomaly_at_epoch: angle,
                    ..circle(1e9)
                },
            ] {
                let found = orbit.position(1e15, GameTime(60));
                assert_eq!(found, None, "{orbit:?}");
            }
        }
    }

    #[test]
    fn the_farthest_values_that_an_orbit_takes_give_a_place_on_it() {
        for (axis, gm) in [
            (1e-90, 1e-60),
            (1.0, 1e-300),
            (1e200, 1.0),
            (5e307, 1.7e308),
        ] {
            for eccentricity in [-0.0, 0.5, 1.0f64.next_down()] {
                for angle in [0.0, -1e300, f64::MAX] {
                    let orbit = Orbit {
                        semi_major_axis: axis,
                        eccentricity,
                        inclination: angle,
                        ascending_node: angle,
                        argument_of_periapsis: angle,
                        mean_anomaly_at_epoch: angle,
                    };
                    for time in [0, 1, u64::MAX] {
                        let found = orbit.position(gm, GameTime(time)).unwrap();
                        // Divided first: the square of the axis can be too large.
                        let [x, y, z] = found.position.map(|x| x / axis);
                        let from_parent = (x * x + y * y + z * z).sqrt();
                        let (near, far) = (1.0 - eccentricity, 1.0 + eccentricity);
                        let within = near - 1e-9..=far + 1e-9;
                        assert!(within.contains(&from_parent), "{orbit:?} {time}: {found:?}");
                    }
                }
            }
        }
    }

    /// `vector` turned by `angle` about an axis, the way that the next axis turns to the one
    /// after it.
    fn turned(vector: [f64; 3], axis: usize, angle: f64) -> [f64; 3] {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut turned = vector;
        turned[a] = vector[a] * angle.cos() - vector[b] * angle.sin();
        turned[b] = vector[a] * angle.sin() + vector[b] * angle.cos();
        turned
    }

    proptest! {
        /// From the place to the time Kepler's equation needs no solver, so this picks the place.
        #[test]
        fn a_position_is_the_closed_form_of_its_eccentric_anomaly(
            eccentricity in 0.0..1.0,
            anomaly in -PI..PI,
            angles in [-10.0..10.0, -10.0..10.0, -10.0..10.0],
        ) {
            let [inclination, ascending_node, argument_of_periapsis] = angles;
            let orbit = Orbit {
                semi_major_axis: 1e11,
                eccentricity,
                inclination,
                ascending_node,
                argument_of_periapsis,
                mean_anomaly_at_epoch: anomaly - eccentricity * anomaly.sin(),
            };
            let short = (1.0 - eccentricity * eccentricity).sqrt();
            let flat = [anomaly.cos() - eccentricity, short * anomaly.sin(), 0.0];
            let expected = turned(flat, 2, argument_of_periapsis);
            let expected = turned(turned(expected, 0, inclination), 2, ascending_node);
            let found = orbit.position(1e20, GameTime(0)).unwrap().position;
            assert_near(found.map(|x| x / 1e11), expected, 1e-9);
        }

        #[test]
        fn the_square_of_the_period_goes_with_the_cube_of_the_axis(
            axis in 1e6..1e13,
            gm in 1e10..1e21,
        ) {
            let period = circle(axis).period(gm).unwrap();
            let ratio = period * period * gm / (TAU * TAU * axis * axis * axis);
            prop_assert!((ratio - 1.0).abs() < 1e-14, "{ratio}");
        }
    }
}
