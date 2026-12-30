//! B6: the player takes off in the ship and lands at a site, and both are stored (ADR 0020,
//! "Take-off and landing"). The setting is that of the sample save with a ship: two moons with
//! gravity, a ship at a site on one, and a site to land at on the other.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::Position,
    lookup::EntityKind,
    path_id::PathId,
    setting::Setting,
};

const OTHER_MOON: &str = "auth:/rim/lode/pebble-2";
const YARD: &str = "auth:/rim/lode/pebble-2/r0-3-3/yard";

/// A take-off takes 30 game minutes, and a landing too.
const SEQUENCE: u64 = GameTime::HOUR.0 / 2;

/// A live step passes 24 time units.
const STEP: u64 = 24;

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn apart(a: &Position, b: &Position) -> f64 {
    assert_eq!(a.body, b.body);
    let apart = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
    apart.iter().map(|x| x * x).sum::<f64>().sqrt()
}

#[test]
fn the_player_takes_off_lands_on_another_body_and_loads_there() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-ship");
    let setting = Setting::load(&root.join("setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let mut core = Core::new_game(setting.clone(), 7).unwrap_or_else(|e| panic!("{e}"));

    // The player walks up to the ship, as far as that goes for this test, and takes off.
    let ship = core.ship().unwrap().expect("the setting has a ship");
    let to = ship.position.clone();
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    assert!(core.ship().unwrap().unwrap().aboard());
    assert_eq!(core.time(), GameTime(SEQUENCE));

    // Between the two: the ship is at another body, and time passes, in a wait and in steps.
    let above = Position {
        body: id(OTHER_MOON),
        coordinates: [0.0, 2_500.0, 0.0],
    };
    let command = Command::Teleport { to: above.clone() };
    core.command(command).unwrap();
    assert_eq!(core.ship().unwrap().unwrap().position, above);
    let duration = GameTime(3 * GameTime::HOUR.0);
    core.command(Command::Wait { duration }).unwrap();
    for _ in 0..100 {
        assert_eq!(core.step(), Ok(vec![]));
    }

    let site = id(YARD);
    let command = Command::Land { site: site.clone() };
    core.command(command).unwrap();
    let time = GameTime(2 * SEQUENCE + duration.0 + 100 * STEP);
    assert_eq!(core.time(), time);

    let ship = core.ship().unwrap().unwrap();
    assert!(!ship.aboard());
    assert_eq!(ship.site, Some(site.clone()));
    assert_eq!(ship.position, core.player().position);
    // On the ground, 50 m from the centre of the site.
    let ground = core.ground(&ship.position).unwrap().unwrap();
    assert!(apart(&ground, &ship.position) < 1.0e-9);
    let centre = core.entity(&site).unwrap().unwrap().position;
    let far = apart(&centre, &ship.position);
    assert!((45.0..60.0).contains(&far), "{far}");

    let save = core.save().unwrap();
    let (loaded, report) = Core::load(setting, &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, []);
    assert_eq!(loaded.time(), time);
    assert_eq!(loaded.player(), core.player());
    assert_eq!(loaded.ship().unwrap(), Some(ship.clone()));
    let stands = loaded.entity(&ship.id).unwrap().unwrap();
    assert_eq!(stands.kind, EntityKind::Ship);
    assert_eq!((stands.parent, stands.position), (site, ship.position));
}
