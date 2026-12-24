//! A8: a fall takes the time that the gravity of the body gives, on two bodies with
//! different gravity. The gravity is worked out here from the fields of the body's record. The
//! ground is where a live step puts a player who was teleported into the body.

use std::path::Path;

use palimpsest_core::{
    command::{Command, Core, Event},
    fact::Position,
    record::RecordType,
    setting::Setting,
};
use toml::Value;

const PLANET: &str = "auth:/corrowan/dassery/tannerow";
const MOON: &str = "auth:/corrowan/dassery/pellerby";

/// How high the falls start, in metres.
const HEIGHT: f64 = 10.0;

/// A second of the player's motion has this many steps.
const STEPS: f64 = 60.0;

/// How many steps a fall may be off.
const OFF: f64 = 2.0;

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|k| a[k] - b[k]);
    (x * x + y * y + z * z).sqrt()
}

/// The gravity of a body, and how many steps a fall from [`HEIGHT`] takes there.
fn fall(setting: &Setting, body: &str) -> (f64, f64) {
    let record = setting.record(RecordType::Body, body).unwrap();
    let float = |field| record.get(field).and_then(Value::as_float).unwrap();
    let radius = float("radius");

    let mut core = Core::new_game(setting.clone(), 7).unwrap_or_else(|e| panic!("{e}"));
    let teleport = |core: &mut Core, coordinates| {
        let body = body.parse().unwrap();
        let to = Position { body, coordinates };
        core.command(Command::Teleport { to }).unwrap();
    };
    // Half-way to the centre, which is below the ground anywhere on both bodies.
    teleport(&mut core, [0.3 * radius, 0.4 * radius, 0.0]);
    assert_eq!(core.step(), Ok(vec![]));
    let ground = core.player().position.coordinates;
    assert!(distance(ground, [0.0; 3]) > 0.9 * radius, "{body}: inside");
    let higher = 1.0 + HEIGHT / distance(ground, [0.0; 3]);
    teleport(&mut core, ground.map(|x| x * higher));

    let above = |core: &Core| distance(core.player().position.coordinates, ground);
    let mut steps = 0.0;
    loop {
        assert!(above(&core) > 0.01, "{body}: on the ground, and no landing");
        steps += 1.0;
        let events = core.step().unwrap();
        if events == [Event::Landed] {
            break;
        }
        assert_eq!(events, []);
        assert!(steps < 10_000.0, "{body}: no landing after {steps} steps");
    }
    assert!(above(&core) < 0.01, "{body}: landed off the ground");
    (float("gm") / (radius * radius), steps)
}

#[test]
fn a_fall_takes_the_time_that_the_gravity_of_the_body_gives() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let [planet, moon] = [PLANET, MOON].map(|body| {
        let (gravity, steps) = fall(&setting, body);
        let expected = (2.0 * HEIGHT / gravity).sqrt() * STEPS;
        let off = (steps - expected).abs();
        assert!(off <= OFF, "{body}: {steps} steps and not {expected}");
        (gravity, steps)
    });
    assert!(planet.0 >= 2.0 * moon.0, "{} {}", planet.0, moon.0);
    // The gravity alone makes the difference.
    let ratio = (moon.0 / planet.0).sqrt();
    let off = (planet.1 - moon.1 * ratio).abs();
    assert!(off <= OFF + OFF * ratio, "{} {}", planet.1, moon.1);
}
