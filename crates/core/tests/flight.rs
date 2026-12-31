//! The flight step of a ship, through the public API. The decisions are in
//! `docs/adr/0020-ships-flight-and-the-drive.md`, and A1 to A5 and A7 are the criteria of #269.
//!
//! What a bound scales with is at its constant, and how its number was found is in D10 of the ADR.

use std::f64::consts::TAU;

use palimpsest_core::flight::{Attractor, Input, Motion, Ship, arrival_radius, step};
use proptest::{array::uniform3, collection::vec, prelude::*};

/// The motion of one live step, in seconds (ADR 0008, D1).
const DT: f64 = 1.0 / 60.0;

const NO_INPUT: Input = Input {
    thrust: [0.0; 3],
    turn: [0.0; 3],
    assistance: true,
};

/// The ship's axes are those of the body.
const LEVEL: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

/// 20 t and 600 kN, the first values of the ADR.
const TYPICAL: Ship = Ship {
    mass: 20_000.0,
    thrust: 600_000.0,
};

// The bodies of the demo, as `packs/demo/records/places.toml` has them.
const PLANET_GM: f64 = 9.7e13;
const PLANET_RADIUS: f64 = 3_900_000.0;
const MOON_GM: f64 = 1.8e12;
const MOON_RADIUS: f64 = 1_100_000.0;

// The bounds. Those in units of `f64::EPSILON` are for rounding, which grows with the numbers
// that are added.

/// A1, the speed at rest, in `EPSILON` times the speed that the weakest thrust gives in a step:
/// the last step before the rest takes away about that much.
const REST: f64 = 8.0;
/// A1, how far a ship at rest gets, in `EPSILON` times its distance from the centre: that is what
/// the last bit of a coordinate is worth.
const HOLD: f64 = 4.0;
/// A2, the change of the velocity, in `EPSILON` times the speed and the change: it is the
/// difference of two velocities.
const PULL: f64 = 4.0;
/// A3 and A7, a distance from the centre, in `EPSILON` times the floor or the ceiling: a ship is
/// put there by one product for each coordinate.
const SHELL: f64 = 4.0;
/// The velocity after a floor or a ceiling, in `EPSILON` times the speed before it: what is taken
/// away is a part of that.
const THROUGH: f64 = 16.0;
/// A4, the change of the radius, in the way that the ship goes in one step. The first step changes
/// the velocity by a whole step of gravity where half of one would keep the circle, so the orbit
/// is an ellipse, and its radius changes by half of that way. The number is from the ruling of the
/// research team on #269, and not by the rule for the others.
const ORBIT: f64 = 1.0;
/// A4, how far from the opposite place half a revolution ends, in the same unit, which is an angle
/// of one step seen from the centre. The ellipse makes two of it, and the half step that an odd
/// number of steps lacks makes a half.
const FAR_SIDE: f64 = 6.0;
/// A5, the length of the attitude, in `EPSILON`: one root and one quotient make it 1.
const UNIT: f64 = 4.0;
/// A5, the angle of a turn, in its cube: the step makes half of it the tangent of the half that
/// the ship turns, which is short of the whole angle by a twelfth of the cube.
const TURN: f64 = 0.2;
/// The change of the velocity by the thrust, in `EPSILON` times what the weakest gives in a step:
/// the largest numbers are a few times that.
const PUSH: f64 = 32.0;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn sum(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| a[k] + b[k])
}

fn off(a: [f64; 3], b: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|k| a[k] - b[k]))
}

fn times(a: [f64; 3], by: f64) -> [f64; 3] {
    a.map(|x| x * by)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `way`, along the ship's axes, along those of the body: v + 2 w (u x v) + 2 u x (u x v).
fn out_of_ship([x, y, z, w]: [f64; 4], way: [f64; 3]) -> [f64; 3] {
    let twice = times(cross([x, y, z], way), 2.0);
    sum(sum(way, times(twice, w)), cross([x, y, z], twice))
}

fn floor(body: Attractor) -> f64 {
    body.ground + body.radius * 0.02
}

fn ceiling(body: Attractor) -> f64 {
    let arrival = (body.radius * 1.1).max((body.gm / 5.0).sqrt());
    arrival.max(body.radius * 10.0)
}

/// The pull at `place`, as a change of the velocity in one step.
fn pull(body: Attractor, place: [f64; 3]) -> [f64; 3] {
    let r = length(place);
    times(place, -body.gm / (r * r) / r * DT)
}

/// From `low` to `high`, each power of ten as likely as the next.
fn scale(low: f64, high: f64) -> impl Strategy<Value = f64> {
    (low.log10()..high.log10()).prop_map(|x| 10_f64.powf(x))
}

fn direction() -> impl Strategy<Value = [f64; 3]> {
    let any = uniform3(-1.0..1.0).prop_filter("too short", |a| length(*a) > 0.1);
    any.prop_map(|a| times(a, 1.0 / length(a)))
}

fn attitude() -> impl Strategy<Value = [f64; 4]> {
    let size = |q: &[f64; 4]| q.iter().map(|x| x * x).sum::<f64>().sqrt();
    let any = proptest::array::uniform4(-1.0..1.0).prop_filter("too short", move |q| size(q) > 0.1);
    any.prop_map(move |q| q.map(|x| x / size(&q)))
}

/// A velocity of at most `most`.
fn velocity(most: f64) -> impl Strategy<Value = [f64; 3]> {
    (direction(), 0.0..most).prop_map(|(way, speed)| times(way, speed))
}

/// Any numbers at all, also those that are not finite, and as often some that a device could give.
fn triple() -> impl Strategy<Value = [f64; 3]> {
    prop_oneof![uniform3(proptest::num::f64::ANY), uniform3(-1.0..1.0)]
}

/// The ship whose weakest thrust over mass is the first number, in m/s^2.
fn ship(weakest: f64, mass: f64) -> Ship {
    Ship {
        mass,
        thrust: weakest * 2.0 * mass,
    }
}

/// The ground from 0.9 to 1.5 radii: a pack can ask for hills as high as that.
fn grounds() -> impl Strategy<Value = f64> {
    0.9..1.5
}

/// One revolution at 1.1 radii of a body of `radius` whose circular orbit there takes `steps`
/// steps. `up` is the way to the start, and the orbit is in its plane with `other`.
fn orbit(gm: f64, radius: f64, up: [f64; 3], other: [f64; 3]) -> Result<(), TestCaseError> {
    let r = radius * 1.1;
    let rate = (gm / r / r / r).sqrt();
    let body = Attractor {
        gm,
        radius,
        ground: radius,
    };
    let along = cross(up, other);
    let along = times(along, r * rate / length(along));
    let start = times(up, r);
    let mut ship = Motion {
        place: start,
        velocity: along,
        attitude: LEVEL,
    };
    let coast = Input {
        assistance: false,
        ..NO_INPUT
    };
    let steps = (TAU / rate / DT).ceil() as usize;
    for n in 1..=steps {
        ship = step(ship, TYPICAL, body, coast, DT);
        let change = (length(ship.place) - r).abs() / (r * rate * DT);
        prop_assert!(change <= ORBIT, "step {n} of {steps}: {change}");
        if n == steps / 2 {
            let short = off(ship.place, times(start, -1.0)) / (r * rate * DT);
            prop_assert!(short <= FAR_SIDE, "half of {steps}: {short}");
        }
    }
    Ok(())
}

proptest! {
    /// A1. The weakest thrust over mass carries twice the weight at the floor, so at most half of
    /// it is gone and the rest brakes: the speed falls by at least that in each second.
    #[test]
    fn with_assistance_and_no_input_a_ship_comes_to_rest_and_stays(
        radius in scale(1.0e4, 1.0e8),
        ground in grounds(),
        weakest in scale(5.0, 50.0),
        weight in 0.01..=0.5,
        mass in scale(1.0e3, 1.0e6),
        (up, height) in (direction(), 0.0..=1.0),
        velocity in velocity(1_000.0),
        attitude in attitude(),
    ) {
        let mut body = Attractor { gm: 1.0, radius, ground: ground * radius };
        let lowest = floor(body);
        body.gm = weakest * weight * lowest * lowest;
        let from = lowest + height * (ceiling(body) - lowest);
        let mut flight = Motion { place: times(up, from), velocity, attitude };
        let brakes = weakest / 2.0 * DT;
        let steps = (length(velocity) / brakes).ceil() as usize + 1;
        for _ in 0..steps {
            flight = step(flight, ship(weakest, mass), body, NO_INPUT, DT);
        }
        let speed = length(flight.velocity) / (f64::EPSILON * weakest * DT);
        prop_assert!(speed <= REST, "{speed} after {steps} steps");
        let rest = flight.place;
        for n in 0..600 {
            flight = step(flight, ship(weakest, mass), body, NO_INPUT, DT);
            let moved = off(flight.place, rest) / (f64::EPSILON * length(rest));
            prop_assert!(moved <= HOLD, "{moved} after {n} more steps");
        }
    }

    /// A2.
    #[test]
    fn without_assistance_and_input_a_ship_falls_by_the_gravity_at_its_height(
        radius in scale(1.0e4, 1.0e9),
        ground in grounds(),
        surface in scale(0.01, 2_000.0),
        (up, height) in (direction(), 0.0..=1.0),
        velocity in velocity(10_000.0),
        attitude in attitude(),
        (weakest, mass) in (scale(5.0, 50.0), scale(1.0e3, 1.0e6)),
    ) {
        let body = Attractor { gm: surface * radius * radius, radius, ground: ground * radius };
        let from = floor(body) + height * (ceiling(body) - floor(body));
        let place = times(up, from);
        let change = pull(body, place);
        let end = sum(place, times(sum(velocity, change), DT));
        // One that ends outside is A3's.
        prop_assume!((floor(body)..ceiling(body)).contains(&length(end)));

        let coast = Input { assistance: false, ..NO_INPUT };
        let to = step(Motion { place, velocity, attitude }, ship(weakest, mass), body, coast, DT);
        let found = [0, 1, 2].map(|k| to.velocity[k] - velocity[k]);
        let wrong = off(found, change) / (f64::EPSILON * (length(velocity) + length(change)));
        prop_assert!(wrong <= PULL, "{wrong}: {found:?} for {change:?}");
    }

    /// A3. The ground is another one in each step, and the start can be outside.
    #[test]
    fn no_step_ends_below_the_floor_or_above_the_ceiling(
        radius in scale(1.0e4, 1.0e9),
        // Above 500 the ceiling is the arrival radius, not ten radii.
        surface in scale(0.01, 5_000.0),
        (up, from) in (direction(), scale(0.5, 50.0)),
        velocity in velocity(100_000.0),
        attitude in attitude(),
        (weakest, mass) in (scale(5.0, 50.0), scale(1.0e3, 1.0e6)),
        steps in vec((grounds(), triple(), triple(), any::<bool>()), 1..60),
    ) {
        let place = times(up, from * radius);
        let mut flight = Motion { place, velocity, attitude };
        for (ground, thrust, turn, assistance) in steps {
            let body = Attractor { gm: surface * radius * radius, radius, ground: ground * radius };
            let input = Input { thrust, turn, assistance };
            flight = step(flight, ship(weakest, mass), body, input, DT);
            let height = length(flight.place);
            let below = (1.0 - height / floor(body)) / f64::EPSILON;
            let above = (height / ceiling(body) - 1.0) / f64::EPSILON;
            prop_assert!(below <= SHELL, "{below} below");
            prop_assert!(above <= SHELL, "{above} above");
        }
    }

    /// The other half of the decision on the bounds, for a start well outside: what goes through
    /// the bound is gone, and nothing else is.
    #[test]
    fn a_bound_takes_the_speed_that_goes_through_it(
        radius in scale(1.0e4, 1.0e9),
        surface in scale(0.01, 5_000.0),
        ground in grounds(),
        (up, part, above) in (direction(), 0.5..0.9, any::<bool>()),
        velocity in velocity(10_000.0),
        attitude in attitude(),
        (weakest, mass) in (scale(5.0, 50.0), scale(1.0e3, 1.0e6)),
    ) {
        let body = Attractor { gm: surface * radius * radius, radius, ground: ground * radius };
        let from = if above { ceiling(body) / part } else { floor(body) * part };
        let place = times(up, from);
        let coast = Input { assistance: false, ..NO_INPUT };
        let to = step(Motion { place, velocity, attitude }, ship(weakest, mass), body, coast, DT);

        let free = sum(velocity, pull(body, place));
        let end = sum(place, times(free, DT));
        let up = times(end, 1.0 / length(end));
        let climb = dot(free, up);
        let expected = if (climb > 0.0) == above {
            sum(free, times(up, -climb))
        } else {
            free
        };
        let wrong = off(to.velocity, expected) / (f64::EPSILON * length(free));
        prop_assert!(wrong <= THROUGH, "{wrong}");
    }

    /// A4. How long a revolution is in steps is all that the shape of the error depends on, and
    /// the fewer they are, the larger it is. So these bodies are far denser than a real one.
    #[test]
    fn a_circular_orbit_keeps_its_radius(
        radius in scale(1.0e4, 1.0e8),
        steps in 500.0..5_000.0,
        (up, other) in (direction(), direction()),
    ) {
        prop_assume!(length(cross(up, other)) > 0.1);
        let rate = TAU / (steps * DT);
        let r = radius * 1.1;
        orbit(rate * rate * r * r * r, radius, up, other)?;
    }

    /// A5, with the way that the ship turns: about its own axes, by the right-hand rule. The
    /// turn that a step should make is worked out with the sine and the cosine.
    #[test]
    fn the_attitude_stays_a_unit_quaternion_and_turns_at_the_turn_rate(
        attitude in attitude(),
        turns in vec((direction(), 0.1..2.0), 1..60),
    ) {
        let body = Attractor { gm: PLANET_GM, radius: PLANET_RADIUS, ground: PLANET_RADIUS };
        let place = [2.0 * PLANET_RADIUS, 0.0, 0.0];
        let mut flight = Motion { place, velocity: [0.0; 3], attitude };
        for (axis, part) in turns {
            let [x, y, z, w] = flight.attitude;
            let input = Input { turn: times(axis, part), ..NO_INPUT };
            flight = step(flight, TYPICAL, body, input, DT);

            let found = flight.attitude;
            let size = found.iter().map(|x| x * x).sum::<f64>().sqrt();
            let wrong = (size - 1.0).abs() / f64::EPSILON;
            prop_assert!(wrong <= UNIT, "{wrong}");

            let angle = part.min(1.0) * DT;
            let (sin, cos) = (angle / 2.0).sin_cos();
            // The product of the attitude and the turn, in that order.
            let turn = times(axis, sin);
            let vector = sum(times([x, y, z], cos), times(turn, w));
            let vector = sum(vector, cross([x, y, z], turn));
            let expected = [vector[0], vector[1], vector[2], w * cos - dot([x, y, z], turn)];
            let apart = [0, 1, 2, 3].map(|k| found[k] - expected[k]);
            // Half the angle between the two.
            let apart = 2.0 * apart.iter().map(|x| x * x).sum::<f64>().sqrt();
            let wrong = apart / (angle * angle * angle);
            prop_assert!(wrong <= TURN, "{wrong}");
        }
    }

    /// A7. All axes together give at most sqrt(1 + 1/4 + 1/4) of `thrust / mass`, so what is
    /// left of gravity pulls the ship down.
    #[test]
    fn a_ship_that_cannot_carry_its_weight_ends_on_the_floor(
        radius in scale(1.0e5, 1.0e9),
        ground in grounds(),
        weakest in scale(5.0, 50.0),
        weight in 1.501..20.0,
        mass in scale(1.0e3, 1.0e6),
        (up, height) in (direction(), 0.0..1_000.0),
        attitude in attitude(),
    ) {
        let mut body = Attractor { gm: 1.0, radius, ground: ground * radius };
        let from = floor(body) + height;
        let most = weakest * 2.0;
        body.gm = weight * most * from * from;
        let mut flight = Motion { place: times(up, from), velocity: [0.0; 3], attitude };
        // Twice the time of a fall from there by what is left of gravity.
        let left = (weight - 1.5_f64.sqrt()) * most;
        let fall = f64::sqrt(2.0 * height / left);
        let steps = (2.0 * fall / DT).ceil() as usize + 1;
        for n in 0..steps + 600 {
            flight = step(flight, ship(weakest, mass), body, NO_INPUT, DT);
            if n >= steps {
                let above = (length(flight.place) / floor(body) - 1.0).abs() / f64::EPSILON;
                prop_assert!(above <= SHELL, "{above} after {n} steps");
            }
        }
    }

    /// Without assistance each axis of the ship gives its part of its own limit.
    #[test]
    fn thrust_is_along_the_axes_of_the_ship_and_strongest_forwards(
        attitude in attitude(),
        (way, part) in (direction(), 0.0..=1.0),
        (weakest, mass) in (scale(5.0, 50.0), scale(1.0e3, 1.0e6)),
    ) {
        let body = Attractor { gm: PLANET_GM, radius: PLANET_RADIUS, ground: PLANET_RADIUS };
        let place = [0.0, 2.0 * PLANET_RADIUS, 0.0];
        let thrust = times(way, part);
        let input = Input { thrust, assistance: false, ..NO_INPUT };
        let from = Motion { place, velocity: [0.0; 3], attitude };
        let to = step(from, ship(weakest, mass), body, input, DT);
        let [right, forward, up] = times(thrust, weakest);
        let forward = if forward > 0.0 { 2.0 * forward } else { forward };
        let push = times(out_of_ship(attitude, [right, forward, up]), DT);
        let wrong = off(to.velocity, sum(push, pull(body, place)));
        let wrong = wrong / (f64::EPSILON * weakest * DT);
        prop_assert!(wrong <= PUSH, "{wrong}");
    }
}

/// A4 at real sizes.
#[test]
fn a_circular_orbit_of_the_planet_of_the_demo_keeps_its_radius() {
    orbit(PLANET_GM, PLANET_RADIUS, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
}

/// A4 at real sizes.
#[test]
fn a_circular_orbit_of_the_moon_of_the_demo_keeps_its_radius() {
    orbit(MOON_GM, MOON_RADIUS, [0.0, 0.6, 0.8], [1.0, 0.0, 0.0]).unwrap();
}

/// A level ship over the demo's planet, whose up is the up of the place.
fn over_the_planet(input: Input, steps: usize) -> Motion {
    let body = Attractor {
        gm: PLANET_GM,
        radius: PLANET_RADIUS,
        ground: PLANET_RADIUS,
    };
    let mut flight = Motion {
        place: [0.0, 0.0, PLANET_RADIUS * 1.1],
        velocity: [0.0; 3],
        attitude: LEVEL,
    };
    for _ in 0..steps {
        flight = step(flight, TYPICAL, body, input, DT);
    }
    flight
}

/// The limit is on each axis on its own, so full thrust forwards takes no lift away. With a
/// limit on the whole vector the ship would sink.
#[test]
fn with_assistance_a_ship_reaches_the_top_speed_and_does_not_sink_on_the_way() {
    let input = Input {
        thrust: [0.0, 1.0, 0.0],
        ..NO_INPUT
    };
    // 30 m/s^2 forwards: 10 m/s after 20 steps, and 1,000 m/s after 2,000.
    let [_, forward, up] = over_the_planet(input, 20).velocity;
    assert!((forward - 10.0).abs() < 0.01, "{forward}");
    assert!(up.abs() < 1.0e-9, "{up}");
    for steps in [2_010, 3_000] {
        let speed = length(over_the_planet(input, steps).velocity);
        assert!((speed - 1_000.0).abs() < 1.0e-6, "{speed}");
    }
}

/// The signs of `turn` (D4 of the ADR): the nose up, the top to the right,
/// the nose to the left.
#[test]
fn a_ship_turns_by_the_right_hand_rule() {
    let [right, forward, up] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for (turn, axis, towards) in [
        (right, forward, up),
        (forward, up, right),
        (up, forward, times(right, -1.0)),
    ] {
        let turned = over_the_planet(Input { turn, ..NO_INPUT }, 60).attitude;
        let found = out_of_ship(turned, axis);
        let expected = sum(times(axis, 1.0_f64.cos()), times(towards, 1.0_f64.sin()));
        assert!(off(found, expected) < 1.0e-4, "{found:?} {expected:?}");
    }
}

/// The body of `over_the_planet`.
const PLANET: Attractor = Attractor {
    gm: PLANET_GM,
    radius: PLANET_RADIUS,
    ground: PLANET_RADIUS,
};

/// The order within a step (D3 of the ADR). With assistance the ship starts with a speed along
/// its nose, a part of which the turn puts across it, so the axes that measure it count too.
#[test]
fn a_step_turns_the_ship_and_then_thrusts() {
    let from = Motion {
        velocity: [0.0, 10.0, 0.0],
        ..over_the_planet(NO_INPUT, 0)
    };
    for assistance in [true, false] {
        let input = Input {
            thrust: [0.0, 1.0, 0.0],
            turn: [0.0, 0.0, 1.0],
            assistance,
        };
        let to = step(from, TYPICAL, PLANET, input, DT);
        let right = out_of_ship(to.attitude, [1.0, 0.0, 0.0]);
        let nose = out_of_ship(to.attitude, [0.0, 1.0, 0.0]);
        // With assistance the speed across the nose goes, and the weight is carried.
        let other = if assistance {
            times(right, -dot(from.velocity, right))
        } else {
            pull(PLANET, from.place)
        };
        // 30 m/s^2 forwards.
        let expected = sum(sum(from.velocity, times(nose, 30.0 * DT)), other);
        let found = to.velocity;
        assert!(off(found, expected) < 1.0e-9, "{found:?} {expected:?}");
    }
}

/// Assistance carries the weight along the axes that the turn leaves too (D3). A pitch moves the
/// line of gravity within the ship, so along the axes that the step starts with a part of the weight
/// would be left, about 1.5e-3 m/s after the one step.
#[test]
fn assistance_carries_the_weight_along_the_axes_after_the_turn() {
    let pitch = Input {
        turn: [1.0, 0.0, 0.0],
        ..NO_INPUT
    };
    let to = step(over_the_planet(NO_INPUT, 0), TYPICAL, PLANET, pitch, DT);
    assert!(length(to.velocity) < 1.0e-9, "{:?}", to.velocity);
}

/// The length of a step is the argument (D2 of the ADR): here ten times that of a live one.
#[test]
fn a_step_uses_the_length_that_it_is_given() {
    let long = 10.0 * DT;
    let from = over_the_planet(NO_INPUT, 0);
    let coast = Input {
        turn: [0.0, 0.0, 1.0],
        assistance: false,
        ..NO_INPUT
    };
    let to = step(from, TYPICAL, PLANET, coast, long);
    let fallen = times(pull(PLANET, from.place), 10.0);
    assert!(off(to.velocity, fallen) < 1.0e-9, "{:?}", to.velocity);
    let moved = sum(from.place, times(to.velocity, long));
    assert!(off(to.place, moved) < 1.0e-6, "{:?}", to.place);
    // 1 rad/s to the left. A step turns a little less than that (D3), here by 4e-4.
    let nose = out_of_ship(to.attitude, [0.0, 1.0, 0.0]);
    assert!(
        off(nose, [-long.sin(), long.cos(), 0.0]) < 1.0e-3,
        "{nose:?}"
    );

    let moving = Motion {
        velocity: [0.0, 1.0, 0.0],
        ..from
    };
    let rest = step(moving, TYPICAL, PLANET, NO_INPUT, long).velocity;
    assert!(length(rest) < 1.0e-9, "{rest:?}");
}

#[test]
fn a_long_input_is_one_of_length_1_and_one_that_is_no_number_is_none() {
    for assistance in [true, false] {
        let fly = |thrust, turn| {
            let input = Input {
                thrust,
                turn,
                assistance,
            };
            over_the_planet(input, 30)
        };
        let none = [0.0; 3];
        let along = [0.0, 1.0, 0.0];
        let long = [0.0, f64::MAX, 0.0];
        assert_eq!(fly(long, long), fly(along, along));
        let (all, even) = ([f64::MAX; 3], [(1.0_f64 / 3.0).sqrt(); 3]);
        let (found, expected) = (fly(all, all), fly(even, even));
        assert!(off(found.velocity, expected.velocity) < 1.0e-9);
        assert_ne!(fly(along, along), fly(none, none));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            // One triple does not take the other one with it.
            assert_eq!(fly([0.5, bad, 0.0], along), fly(none, along));
            assert_eq!(fly(along, [0.5, bad, 0.0]), fly(along, none));
        }
    }
}

#[test]
fn a_ship_arrives_at_5_m_s2_or_a_tenth_of_a_radius_up() {
    let planet = arrival_radius(PLANET_GM, PLANET_RADIUS);
    assert!((PLANET_GM / planet / planet - 5.0).abs() < 1.0e-9);
    assert_eq!(arrival_radius(MOON_GM, MOON_RADIUS), MOON_RADIUS * 1.1);
}
