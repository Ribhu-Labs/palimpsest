//! A2: an item that the player drops in a generated building is there after 30 game
//! days, a save and a load, and what the player did not touch there is generated again
//! and not loaded.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::Position,
    generators::{Building, Content, GeneratorSet, Params},
    lookup::{Entity, EntityKind},
    path_id::{Layer, PathId},
    region::Region,
    setting::Setting,
};
use serde_json::Value;

const SEED: u64 = 7;

fn demo() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Setting::load(&root.join("settings/demo/setting.toml")).unwrap_or_else(|e| panic!("{e}"))
}

fn new_game(setting: &Setting) -> Core {
    Core::new_game(setting.clone(), SEED).unwrap_or_else(|error| panic!("{error}"))
}

/// A building that the generators make on `body`, with a container in it, something in the
/// container, and an item outside it that lies more than a metre from the building's
/// centre.
fn generated_building(setting: &Setting, body: &PathId) -> Building {
    let set = GeneratorSet::standard();
    let grid = setting.body(body.as_str()).unwrap().region_grid.get();
    for region in (0..grid).map(|j| Region { face: 0, i: 0, j }) {
        for site in setting.sites(&set, SEED, body, region).unwrap().unwrap() {
            if site.id.layer() != Layer::Gen {
                continue;
            }
            let params = Params::Site {
                kind: site.kind,
                params: setting.generator_params().site.clone(),
            };
            let made = set.generate(SEED, &site.id, &params).unwrap();
            let Content::Site(buildings) = made else {
                panic!("{made:?}");
            };
            let fits = |building: &Building| {
                let off_centre = building.items.iter().any(|item| {
                    let [x, y] = [0, 1].map(|k| item.position[k] - building.position[k]);
                    x * x + y * y > 1.0
                });
                off_centre && building.containers.iter().any(|c| !c.items.is_empty())
            };
            if let Some(building) = buildings.into_iter().find(fits) {
                return building;
            }
        }
    }
    panic!("no region of the row has such a building");
}

/// Everything that the generator put in the building, and the building.
fn made(building: &Building) -> Vec<(&PathId, EntityKind)> {
    let mut all = vec![(&building.id, EntityKind::Building(building.kind))];
    let containers = building.containers.iter();
    all.extend(containers.map(|c| (&c.id, EntityKind::Container)));
    let inside = building.containers.iter().flat_map(|c| &c.items);
    let items = building.items.iter().chain(inside);
    all.extend(items.map(|item| (&item.id, EntityKind::Item(item.kind.clone()))));
    all
}

fn entity(core: &Core, id: &PathId) -> Entity {
    core.entity(id).unwrap().unwrap_or_else(|| panic!("{id}"))
}

fn teleport(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

/// The IDs that the entity lines of a save have.
fn entity_lines(save: &[u8]) -> Vec<PathId> {
    let text = str::from_utf8(save).unwrap();
    let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    let ids = lines.filter_map(|line: Value| Some(line["entity"]["id"].as_str()?.parse().unwrap()));
    ids.collect()
}

#[test]
fn a_dropped_item_stays_for_thirty_days_and_the_rest_is_generated_again() {
    let setting = demo();
    // Here nobody touches anything.
    let untouched = new_game(&setting);
    let mut core = new_game(&setting);
    let building = generated_building(&setting, &core.player().position.body);
    let spot = entity(&untouched, &building.id).position;
    let far = |item: &&_| {
        let Entity { position, .. } = entity(&untouched, item);
        let off = [0, 1, 2].map(|k| position.coordinates[k] - spot.coordinates[k]);
        off.iter().map(|x| x * x).sum::<f64>() > 1.0
    };
    let item = building.items.iter().map(|item| &item.id).find(far);
    let item = item.expect("one is off the centre").clone();
    let before = entity(&untouched, &item);

    teleport(&mut core, &before.position);
    assert!(core.nearby(1.0).unwrap().contains(&before));
    core.command(Command::Take { item: item.clone() }).unwrap();
    assert!(core.player().carried.contains(&item));
    teleport(&mut core, &spot);
    core.command(Command::Drop { item: item.clone() }).unwrap();
    assert!(core.player().carried.is_empty());

    // To the other side of the planet.
    let away = Position {
        body: spot.body.clone(),
        coordinates: spot.coordinates.map(|x| -x),
    };
    teleport(&mut core, &away);
    let month = GameTime(30 * GameTime::DAY.0);
    core.command(Command::Wait { duration: month }).unwrap();
    let save = core.save().unwrap();
    drop(core);
    let (mut core, _) = Core::load(setting.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((core.time(), &core.player().position), (month, &away));
    teleport(&mut core, &spot);

    // The item is where it was dropped, and nowhere else.
    let dropped = entity(&core, &item);
    assert_eq!(dropped.position, spot);
    assert_eq!(
        (&dropped.kind, &dropped.parent),
        (&before.kind, &building.id)
    );
    let near = core.nearby(100.0).unwrap();
    let found: Vec<_> = near.iter().filter(|entity| entity.id == item).collect();
    assert_eq!(found, [&dropped]);

    // Every other entity of the building is what the generators give.
    let made = made(&building);
    assert!(made.len() >= 4, "{made:?}");
    for (id, kind) in made.iter().filter(|(id, _)| **id != item) {
        let found = entity(&core, id);
        assert_eq!(found.kind, *kind, "{id}");
        assert_eq!(found, entity(&untouched, id));
        assert!(near.contains(&found), "{id}");
    }

    // And that does not come from the save: of the building and what the generators put in
    // it, only the item has a line. The player has one too. Macro state, which a month
    // can change, may have others.
    let lines = entity_lines(&save);
    let of_building = |id: &&PathId| made.iter().any(|(made, _)| made == id);
    let of_building: Vec<_> = lines.iter().filter(of_building).collect();
    assert_eq!(of_building, [&item]);
    assert!(lines.contains(&core.player().id), "{lines:?}");
}
