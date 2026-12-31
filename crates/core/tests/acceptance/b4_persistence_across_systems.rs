//! B4: an item dropped in a building on a generated planet is still there after the player
//! leaves the system, waits 30 days, saves, loads and returns. Visiting 100 systems without
//! touching anything does not grow the save.

use std::{collections::BTreeSet, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::Position,
    lookup::{Entity, EntityKind},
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

/// Stands in the first building with an item in it that a walk along the equator of a planet of
/// the system comes by, and gives the building's ID and the item. A planet goes round the star.
fn enter_a_building(core: &mut Core) -> (PathId, Entity) {
    let star: PathId = format!("{SYSTEM}/star").parse().unwrap();
    let bodies = core.system(&SYSTEM.parse().unwrap());
    let planets = bodies
        .into_iter()
        .filter(|body| body.parent.as_ref() == Some(&star));
    for planet in planets {
        for i in 0..planet.region_grid.unwrap().get() {
            go(core, &above(&planet, i));
            for found in core.nearby(2_000.0).unwrap() {
                if !matches!(found.kind, EntityKind::Building(_)) {
                    continue;
                }
                let inside = core.contents(&found.id).unwrap().into_iter();
                let item = inside
                    .into_iter()
                    .find(|inside| matches!(inside.kind, EntityKind::Item(_)));
                if let Some(item) = item {
                    go(core, &found.position);
                    return (found.id, item);
                }
            }
        }
    }
    panic!("no building with an item on a generated planet");
}

/// Takes the lamp of the authored camp where the player starts to know, takes an item of a
/// building on the generated planet and drops the lamp there. Gives the lamp, the building and
/// the item that was taken.
fn change_a_building(core: &mut Core) -> (PathId, PathId, PathId) {
    let lamp: PathId = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp".parse().unwrap();
    let at = core.entity(&lamp).unwrap().unwrap().position;
    go(core, &at);
    core.command(Command::Take { item: lamp.clone() }).unwrap();
    let (building, item) = enter_a_building(core);
    assert_eq!(building.layer(), Layer::Gen);
    let centre = core.player().position.clone();
    go(core, &item.position);
    core.command(Command::Take {
        item: item.id.clone(),
    })
    .unwrap();
    go(core, &centre);
    core.command(Command::Drop { item: lamp.clone() }).unwrap();
    (lamp, building, item.id)
}

#[test]
fn an_item_in_a_building_on_a_generated_planet_is_there_after_thirty_days_away() {
    let start = Core::new_game(setting(), 7)
        .unwrap()
        .player()
        .position
        .clone();
    let mut core = Core::new_game(setting(), 7).unwrap();
    let (lamp, building, taken) = change_a_building(&mut core);
    let dropped = core.entity(&lamp).unwrap().unwrap();
    assert_eq!(dropped.parent, building);
    let kind = core.entity(&building).unwrap().unwrap().kind;
    assert!(matches!(kind, EntityKind::Building(_)), "{kind:?}");
    // On a generated planet.
    let planet = core.body(&dropped.position.body).unwrap();
    assert_eq!(planet.id.layer(), Layer::Gen);
    assert_eq!(
        planet.parent,
        Some(format!("{SYSTEM}/star").parse().unwrap())
    );
    let back = dropped.position.clone();

    // Out of the system, for 30 days.
    go(&mut core, &start);
    assert_eq!(core.player().position, start);
    let before = core.time();
    let duration = GameTime(30 * GameTime::DAY.0);
    core.command(Command::Wait { duration }).unwrap();
    assert_eq!(core.time().0 - before.0, 30 * GameTime::DAY.0);
    let left = core.time();
    let save = core.save().unwrap();
    let (mut core, report) = Core::load(setting(), &save).unwrap();
    assert_eq!(report.differences, []);
    assert_eq!((core.time(), &core.player().position), (left, &start));

    go(&mut core, &back);
    assert_eq!(core.player().position, back);
    assert_eq!(core.entity(&lamp).unwrap(), Some(dropped.clone()));
    assert!(core.nearby(100.0).unwrap().contains(&dropped));
    assert!(core.contents(&building).unwrap().contains(&dropped));
    // What was taken is with the player, and not in the building again.
    let held = core.entity(&taken).unwrap().unwrap();
    assert_eq!(held.parent.as_str(), "auth:/rim/player");
    let inside = core.contents(&building).unwrap();
    assert!(inside.iter().all(|found| found.id != taken), "{inside:?}");
}

/// The save of a game with a lamp on the planet in which the player then went to the first
/// `systems` generated systems, the last visit always to the same one, looked round and left.
fn after_visits(systems: usize) -> Vec<u8> {
    let mut core = Core::new_game(setting(), 7).unwrap();
    change_a_building(&mut core);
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
    let mut visited = BTreeSet::new();
    for body in bodies.iter().rev() {
        go(&mut core, &above(body, 0));
        let here = core.player().position.body.as_str();
        visited.insert(here.rsplit_once('/').unwrap().0.to_owned());
        let near = core.nearby(2_000.0).unwrap();
        seen += near.len();
        if let Some(first) = near.first() {
            assert_eq!(core.entity(&first.id).unwrap().as_ref(), Some(first));
        }
        assert!(!core.sky().unwrap().is_empty());
    }
    assert_eq!(visited.len(), systems);
    // Not only empty land.
    assert!(systems < 100 || seen > 100, "{seen}");
    core.save().unwrap()
}

#[test]
fn visiting_a_hundred_systems_does_not_grow_the_save() {
    assert_eq!(after_visits(100), after_visits(1));
}
