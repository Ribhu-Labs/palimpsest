//! B7: with flight assistance the ship comes to rest, and without it the ship drifts and falls as
//! the gravity of its body gives (ADR 0020, "Flight in live steps"). The setting is that of the
//! sample save with a ship: a ship of 3 t with 30 kN, and two moons with 1 and 2 m/s^2 at their
//! radius.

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

fn steps(core: &mut Core, count: u32) {
    for _ in 0..count {
        assert_eq!(core.step(), Ok(vec![]));
    }
}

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

#[test]
fn a_ship_comes_to_rest_with_assistance_and_drifts_and_falls_without_it() {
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

    let gravities = ["auth:/rim/lode/pebble", "auth:/rim/lode/pebble-2"].map(|body| {
        let body = body.parse().unwrap();
        let coordinates = [1_200.0, -1_600.0, 1_500.0];
        let to = Position { body, coordinates };
        core.command(Command::Teleport { to }).unwrap();
        let gravity = core.gravity().unwrap();

        // With assistance and no input a ship that flew comes to rest, and holds its height.
        core.set_flight_input(AWAY);
        steps(&mut core, 120);
        let speed = length(flight(&core).velocity);
        assert!(speed > 10.0, "{speed}");
        core.set_flight_input(NONE);
        steps(&mut core, 600);
        let speed = length(flight(&core).velocity);
        assert!(speed < 1.0e-9, "{speed}");
        let (held, place) = (height(&core), core.player().position.clone());
        steps(&mut core, 600);
        assert!((height(&core) - held).abs() < 1.0e-6);
        assert!(apart(core.player().position.coordinates, place.coordinates) < 1.0e-6);

        // Without it the ship keeps the speed that it has, and only gravity changes that: it
        // drifts over the ground, and falls.
        core.set_flight_input(AWAY);
        steps(&mut core, 120);
        core.set_flight_input(Input {
            assistance: false,
            ..NONE
        });
        assert!(!flight(&core).assistance);
        let (start, from) = (flight(&core).velocity, core.player().position.coordinates);
        for _ in 0..300 {
            let (before, place) = (flight(&core).velocity, core.player().position.clone());
            let gravity = core.gravity().unwrap();
            steps(&mut core, 1);
            let distance = length(place.coordinates);
            let change = place.coordinates.map(|x| -x / distance * gravity * DT);
            let found = flight(&core).velocity;
            let expected = [0, 1, 2].map(|k| before[k] + change[k]);
            assert!(apart(found, expected) < 1.0e-9, "{found:?} {expected:?}");
            let moved = [0, 1, 2].map(|k| place.coordinates[k] + found[k] * DT);
            assert!(apart(core.player().position.coordinates, moved) < 1.0e-9);
        }
        // 5 s of it: the ship went on by about its speed, and its speed changed by about the
        // gravity.
        let moved = apart(core.player().position.coordinates, from);
        assert!(
            (moved - 5.0 * length(start)).abs() < 5.0 * 5.0 * gravity,
            "{moved}"
        );
        let changed = apart(flight(&core).velocity, start);
        assert!(changed > 0.9 * 5.0 * gravity, "{changed}");

        // From rest it falls straight down.
        core.set_flight_input(NONE);
        steps(&mut core, 900);
        let held = height(&core);
        core.set_flight_input(Input {
            assistance: false,
            ..NONE
        });
        steps(&mut core, 300);
        // Half of the gravity times the square of 5 s, to 2 percent.
        let fallen = held - height(&core);
        let expected = 12.5 * gravity;
        assert!((fallen - expected).abs() < 0.02 * expected, "{fallen}");
        core.set_flight_input(NONE);
        gravity
    });
    assert!(gravities[1] > 1.5 * gravities[0], "{gravities:?}");
}
