//! B4: an item dropped in a building on a generated planet is still there after the player
//! leaves the system, waits 30 days, saves, loads and returns. Visiting 100 systems without
//! touching anything does not grow the save.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::Position,
    lookup::EntityKind,
    path_id::{Layer, PathId},
    setting::Setting,
    system::Body,
};

const SYSTEM: &str = "gen:/rim/s0-1";

fn setting() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let setting = Setting::load(&root.join("tests/fixtures/saves/v1-generated/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn go(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

/// Above the middle of a region of the first face of a body.
fn above(body: &Body, i: u32) -> Position {
    let radius = body.radius.unwrap();
    let grid = f64::from(body.region_grid.unwrap().get());
    let along = (f64::from(i) + 0.5) / grid * 2.0 - 1.0;
    let length = (1.0 + along * along).sqrt();
    Position {
        body: body.id.clone(),
        coordinates: [radius / length, radius * along / length, 0.0],
    }
}

/// Stands in the first building that a walk along the equator of a planet of the system comes by,
/// and gives its ID. A planet goes round the star.
fn enter_a_building(core: &mut Core) -> PathId {
    let star: PathId = format!("{SYSTEM}/star").parse().unwrap();
    let bodies = core.system(&SYSTEM.parse().unwrap());
    let planets = bodies
        .into_iter()
        .filter(|body| body.parent.as_ref() == Some(&star));
    for planet in planets {
        for i in 0..planet.region_grid.unwrap().get() {
            go(core, &above(&planet, i));
            let near = core.nearby(2_000.0).unwrap();
            let building = near
                .into_iter()
                .find(|found| matches!(found.kind, EntityKind::Building(_)));
            if let Some(building) = building {
                go(core, &building.position);
                return building.id;
            }
        }
    }
    panic!("no building on a generated planet");
}

/// Takes the lamp of the authored camp where the player starts to know, and drops it in a
/// building on the generated planet.
fn drop_the_lamp(core: &mut Core) -> (PathId, PathId) {
    let lamp: PathId = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp".parse().unwrap();
    let at = core.entity(&lamp).unwrap().unwrap().position;
    go(core, &at);
    core.command(Command::Take { item: lamp.clone() }).unwrap();
    let building = enter_a_building(core);
    assert_eq!(building.layer(), Layer::Gen);
    core.command(Command::Drop { item: lamp.clone() }).unwrap();
    (lamp, building)
}

#[test]
fn an_item_in_a_building_on_a_generated_planet_is_there_after_thirty_days_away() {
    let start = Core::new_game(setting(), 7)
        .unwrap()
        .player()
        .position
        .clone();
    let mut core = Core::new_game(setting(), 7).unwrap();
    let (lamp, building) = drop_the_lamp(&mut core);
    let dropped = core.entity(&lamp).unwrap().unwrap();
    assert_eq!(dropped.parent, building);
    let back = dropped.position.clone();

    // Out of the system, for 30 days.
    go(&mut core, &start);
    let duration = GameTime(30 * GameTime::DAY.0);
    core.command(Command::Wait { duration }).unwrap();
    let save = core.save().unwrap();
    let (mut core, report) = Core::load(setting(), &save).unwrap();
    assert_eq!(report.differences, []);

    go(&mut core, &back);
    assert_eq!(core.entity(&lamp).unwrap(), Some(dropped.clone()));
    assert!(core.nearby(100.0).unwrap().contains(&dropped));
    assert!(core.contents(&building).unwrap().contains(&dropped));
}

/// The save of a game with a lamp on the planet in which the player then went to the first
/// `systems` generated systems, the last visit always to the same one, looked round and left.
fn after_visits(systems: usize) -> Vec<u8> {
    let mut core = Core::new_game(setting(), 7).unwrap();
    drop_the_lamp(&mut core);
    let cells = (0..16).flat_map(|i| (0..16).map(move |j| (i, j)));
    let bodies: Vec<Body> = cells
        .filter_map(|(i, j)| {
            let system = format!("gen:/rim/s{i}-{j}").parse().unwrap();
            let bodies = core.system(&system);
            bodies.into_iter().find(|body| body.region_grid.is_some())
        })
        .take(systems)
        .collect();
    assert_eq!(bodies.len(), systems);
    let mut seen = 0;
    for body in bodies.iter().rev() {
        go(&mut core, &above(body, 0));
        let near = core.nearby(2_000.0).unwrap();
        seen += near.len();
        if let Some(first) = near.first() {
            assert_eq!(core.entity(&first.id).unwrap().as_ref(), Some(first));
        }
        assert!(!core.sky().unwrap().is_empty());
    }
    // Not only empty land.
    assert!(systems < 100 || seen > 100, "{seen}");
    core.save().unwrap()
}

#[test]
fn visiting_a_hundred_systems_does_not_grow_the_save() {
    assert_eq!(after_visits(100), after_visits(1));
}
