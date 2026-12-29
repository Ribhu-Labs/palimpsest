//! B23: gravity changes walking. On two bodies with different gravity, the same number of live
//! steps of walking covers distances in the ratio that the rule gives (ADR 0008, D5). The rule is
//! worked out here from the fields of each body's record.

use std::path::Path;

use palimpsest_core::{
    command::{Command, Core},
    fact::Position,
    record::RecordType,
    setting::Setting,
};
use toml::Value;

const PLANET: &str = "auth:/corrowan/dassery/tannerow";
const MOON: &str = "auth:/corrowan/dassery/pellerby";

const STEPS: u32 = 600;

fn length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// How many metres a player walks over the ground of a body in [`STEPS`] live steps, seen from
/// above, and the walking speed that the rule gives for the body.
fn walk(setting: &Setting, body: &str) -> (f64, f64) {
    let record = setting.record(RecordType::Body, body).unwrap();
    let float = |field| record.get(field).and_then(Value::as_float).unwrap();
    let radius = float("radius");
    let gravity = float("gm") / (radius * radius);
    let speed = 4.0 * (gravity.min(6.0) / 6.0).sqrt();

    let mut core = Core::new_game(setting.clone(), 7).unwrap_or_else(|e| panic!("{e}"));
    let body = body.parse().unwrap();
    let coordinates = [0.6 * radius, 0.0, 0.8 * radius];
    let above = Position { body, coordinates };
    let start = core.ground(&above).unwrap().unwrap();
    core.command(Command::Teleport { to: start.clone() })
        .unwrap();
    core.set_move_input([0.0, 1.0], 1.0);
    for _ in 0..STEPS {
        assert_eq!(core.step(), Ok(vec![]));
    }

    let [from, to] = [start.coordinates, core.player().position.coordinates];
    let [x, y, z] = [0, 1, 2].map(|k| to[k] / length(to) - from[k] / length(from));
    (length([x, y, z]) * length(from), speed.max(1.5))
}

#[test]
fn walking_covers_distances_in_the_ratio_that_the_gravity_of_the_body_gives() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let [planet, moon] = [PLANET, MOON].map(|body| walk(&setting, body));
    let expected = moon.1 / planet.1;
    assert!(
        expected < 0.9,
        "the two bodies walk about alike: {expected}"
    );
    let ratio = moon.0 / planet.0;
    assert!(
        (ratio / expected - 1.0).abs() < 1e-3,
        "{} m and {} m, a ratio of {ratio} and not {expected}",
        planet.0,
        moon.0
    );
}
