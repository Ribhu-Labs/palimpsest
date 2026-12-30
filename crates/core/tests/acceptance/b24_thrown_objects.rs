//! B24: gravity changes thrown objects. The same throw on two bodies with different gravity
//! lands as far, and after as many steps, as the gravity of each body gives (ADR 0022). The
//! rule is worked out here from the fields of each body's record, and from how much higher or
//! lower than the start the ground is where the item came down.

use std::{f64::consts::FRAC_PI_4, path::Path};

use palimpsest_core::{
    command::{Command, Core, Event},
    fact::Position,
    lookup::EntityKind,
    path_id::PathId,
    record::RecordType,
    setting::Setting,
};
use toml::Value;

const PLANET: &str = "auth:/corrowan/dassery/tannerow";
const MOON: &str = "auth:/corrowan/dassery/pellerby";

/// The speed of a throw at its start, in metres per second.
const SPEED: f64 = 10.0;

/// A second of the player's motion has this many steps.
const STEPS: f64 = 60.0;

/// How many steps a flight may be off.
const OFF: f64 = 2.0;

fn length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn teleport(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn place(core: &Core, item: &PathId) -> Position {
    core.entity(item).unwrap().unwrap().position
}

/// Throws the item from `start`, up at 45 degrees. Gives how many metres it went over the
/// ground, seen from above, and the range that the rule gives for the body.
fn throw(setting: &Setting, core: &mut Core, item: &PathId, start: &Position) -> (f64, f64) {
    let record = setting.record(RecordType::Body, start.body.as_str());
    let float = |field| record.unwrap().get(field).and_then(Value::as_float);
    let radius = float("radius").unwrap();
    let gravity = float("gm").unwrap() / (radius * radius);

    teleport(core, start);
    core.throw(item.clone(), 1.0, FRAC_PI_4).unwrap();
    let mut steps = 0.0;
    loop {
        steps += 1.0;
        let events = core.step().unwrap();
        if events == [Event::ItemLanded { item: item.clone() }] {
            break;
        }
        assert_eq!(events, []);
        assert!(steps < 10_000.0, "no landing after {steps} steps");
    }

    let landed = place(core, item);
    let ground = core.ground(&landed).unwrap().unwrap().coordinates;
    let off_ground = [0, 1, 2].map(|k| landed.coordinates[k] - ground[k]);
    assert!(length(off_ground) < 0.01, "landed off the ground");

    let [from, to] = [start.coordinates, landed.coordinates];
    let rise = length(to) - length(from);
    let [up, level] = [FRAC_PI_4.sin(), FRAC_PI_4.cos()].map(|part| SPEED * part);
    let time = (up + (up * up - 2.0 * gravity * rise).sqrt()) / gravity;
    assert!(
        (steps - time * STEPS).abs() <= OFF,
        "{}: {steps} steps and not {}",
        start.body,
        time * STEPS
    );
    let [x, y, z] = [0, 1, 2].map(|k| to[k] / length(to) - from[k] / length(from));
    let range = length([x, y, z]) * length(from);
    let expected = level * time;
    assert!(
        (range - expected).abs() <= OFF * level / STEPS,
        "{}: {range} m and not {expected} m",
        start.body
    );
    (range, expected)
}

#[test]
fn a_throw_lands_as_far_as_the_gravity_of_the_body_lets_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let mut core = Core::new_game(setting.clone(), 7).unwrap_or_else(|e| panic!("{e}"));
    let start = core.player().position.clone();

    let near = core.nearby(100.0).unwrap().into_iter();
    let item = near.filter(|e| matches!(e.kind, EntityKind::Item(_)));
    let item = item.map(|e| e.id).next().expect("an item near the start");
    let fetch = |core: &mut Core| {
        teleport(core, &place(core, &item));
        core.command(Command::Take { item: item.clone() }).unwrap();
    };

    fetch(&mut core);
    let planet = throw(&setting, &mut core, &item, &start);

    fetch(&mut core);
    let body: PathId = MOON.parse().unwrap();
    let radius = setting.body(MOON).unwrap().radius;
    let coordinates = [0.6 * radius, 0.0, 0.8 * radius];
    let above = Position { body, coordinates };
    let on_moon = core.ground(&above).unwrap().unwrap();
    assert_eq!(start.body.as_str(), PLANET);
    let moon = throw(&setting, &mut core, &item, &on_moon);

    // The gravity alone makes the difference.
    assert!(moon.1 > 2.0 * planet.1, "{planet:?} {moon:?}");
    assert!(moon.0 > 2.0 * planet.0, "{planet:?} {moon:?}");
}
