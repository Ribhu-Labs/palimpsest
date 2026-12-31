//! B7: with flight assistance the ship comes to rest, and without it the ship drifts and falls as
//! the gravity of its body gives (ADR 0020, "Flight in live steps"), on the two moons of the setting
//! of the sample save with a ship.

use std::path::Path;

use palimpsest_core::{
    command::{Command, Core},
    fact::Position,
    flight::Input,
    setting::Setting,
    ship::FlightState,
};

/// The motion of one live step, in seconds (ADR 0008, D1).
const DT: f64 = 1.0 / 60.0;

/// The two moons, with the `gm` that the pack gives each.
const MOONS: [(&str, f64); 2] = [
    ("auth:/rim/lode/pebble", 2.25e6),
    ("auth:/rim/lode/pebble-2", 4.5e6),
];

/// Full thrust to the right and forwards, and a turn, with assistance.
const AWAY: Input = Input {
    thrust: [0.6, 0.8, 0.0],
    turn: [0.0, 0.3, 0.5],
    assistance: true,
};

const NONE: Input = Input {
    thrust: [0.0; 3],
    turn: [0.0; 3],
    assistance: true,
};

const OFF: Input = Input {
    assistance: false,
    ..NONE
};

fn length(a: [f64; 3]) -> f64 {
    a.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|k| a[k] - b[k]))
}

fn flight(core: &Core) -> FlightState {
    core.flight().unwrap().expect("the player is aboard")
}

fn height(core: &Core) -> f64 {
    flight(core).height.expect("the moon has a ground")
}

/// Steps that are not refused. What they report is no part of B7.
fn steps(core: &mut Core, count: u32) {
    for _ in 0..count {
        core.step().unwrap();
    }
}

/// A game in which the ship has taken off and is 2,500 m from the centre of `body`. No flight
/// input has been given.
fn flying(body: &str) -> Core {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-ship");
    let setting = Setting::load(&root.join("setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let mut core = Core::new_game(setting, 7).unwrap_or_else(|e| panic!("{e}"));
    let to = core
        .ship()
        .unwrap()
        .expect("the setting has a ship")
        .position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    let to = Position {
        body: body.parse().unwrap(),
        coordinates: [1_200.0, -1_600.0, 1_500.0],
    };
    core.command(Command::Teleport { to }).unwrap();
    assert_eq!(flight(&core).body.as_str(), body);
    core
}

/// The ship has assistance on and is at rest, and 10 s of steps later it is as high as it was,
/// where it was, and turned as it was.
fn assert_at_rest_and_holds(core: &mut Core, when: &str) {
    assert!(flight(core).assistance, "{when}");
    let speed = length(flight(core).velocity);
    assert!(speed < 1.0e-9, "{when}: {speed}");
    let (held, place) = (height(core), core.player().position.coordinates);
    let attitude = flight(core).attitude;
    steps(core, 600);
    let now = height(core);
    assert!((now - held).abs() < 1.0e-6, "{when}: {held} {now}");
    let moved = apart(core.player().position.coordinates, place);
    assert!(moved < 1.0e-9, "{when}: {moved}");
    let turned = flight(core).attitude;
    assert!(
        (0..4).all(|k| (turned[k] - attitude[k]).abs() < 1.0e-12),
        "{when}: {attitude:?} {turned:?}"
    );
}

#[test]
fn with_assistance_a_ship_without_input_comes_to_rest_and_holds_its_height() {
    for (body, _) in MOONS {
        let mut core = flying(body);
        assert_at_rest_and_holds(&mut core, "no input given");

        core.set_flight_input(AWAY);
        steps(&mut core, 120);
        let speed = length(flight(&core).velocity);
        assert!(speed > 10.0, "{speed}");
        core.set_flight_input(NONE);
        steps(&mut core, 600);
        assert_at_rest_and_holds(&mut core, "input taken back");
    }
}

#[test]
fn without_assistance_a_ship_drifts_and_falls_as_the_gravity_of_its_body_gives() {
    for (body, gm) in MOONS {
        let mut core = flying(body);
        core.set_flight_input(AWAY);
        steps(&mut core, 120);
        core.set_flight_input(OFF);
        assert!(!flight(&core).assistance);
        let speed = length(flight(&core).velocity);
        assert!(speed > 10.0, "{speed}");

        // It goes on by the speed that it has, and only the gravity at its height changes that.
        for _ in 0..300 {
            let before = flight(&core).velocity;
            let place = core.player().position.coordinates;
            steps(&mut core, 1);
            let distance = length(place);
            let change = place.map(|x| -x / distance * gm / (distance * distance) * DT);
            let found = flight(&core).velocity;
            let expected = [0, 1, 2].map(|k| before[k] + change[k]);
            assert!(apart(found, expected) < 1.0e-9, "{found:?} {expected:?}");
            let moved = [0, 1, 2].map(|k| place[k] + found[k] * DT);
            let at = core.player().position.coordinates;
            assert!(apart(at, moved) < 1.0e-9, "{at:?} {moved:?}");
        }
    }
}

#[test]
fn without_assistance_a_ship_at_rest_falls_farther_where_the_gravity_is_greater() {
    let falls = MOONS.map(|(body, gm)| {
        let mut core = flying(body);
        let distance = length(core.player().position.coordinates);
        let held = height(&core);
        core.set_flight_input(OFF);
        steps(&mut core, 300);
        // Half of the gravity times the square of 5 s.
        (held - height(&core), 12.5 * gm / (distance * distance))
    });
    assert!(falls[1].0 > 1.5 * falls[0].0, "{falls:?}");
    for (fallen, expected) in falls {
        assert!((fallen - expected).abs() < 0.02 * expected, "{falls:?}");
    }
}
