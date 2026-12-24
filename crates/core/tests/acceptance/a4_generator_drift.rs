//! A4: the generator of buildings gets a new version with other output, and an older save is
//! loaded. What the player touched is as they left it, and everything else is what the new
//! version makes.

use std::{collections::BTreeMap, path::Path};

use palimpsest_core::{
    command::{Command, Core},
    fact::Position,
    generators::{Building, Content, GenerateError, Generator, GeneratorSet, Params},
    lookup::{Entity, EntityKind},
    path_id::{Layer, PathId},
    region::Region,
    save::{Difference, LoadReport},
    setting::Setting,
};
use serde_json::Value;

const SITE: &str = "site";

const SEED: u64 = 7;

/// The least and the most that the new version moves a thing, in metres. It moves it by 1 m on
/// the plane of its site, and the thing is then put on the ground, which is not level.
const MOVED: (f64, f64) = (0.8, 3.0);

/// The version of the standard generator of buildings.
fn standard_version() -> u32 {
    let set = GeneratorSet::standard();
    let versions = set.iter().map(|g| (g.name(), g.version()));
    BTreeMap::from_iter(versions)[SITE]
}

/// The next version of the generator of buildings. Everything is 1 m farther along the first
/// axis, and the first container of each building is gone.
struct NextSite;

impl Generator for NextSite {
    fn name(&self) -> &'static str {
        SITE
    }

    fn version(&self) -> u32 {
        standard_version() + 1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let made = GeneratorSet::standard().generate(world_seed, parent, params)?;
        let Content::Site(mut buildings) = made else {
            panic!("{made:?}");
        };
        for building in &mut buildings {
            building.position[0] += 1.0;
            building.items.iter_mut().for_each(|i| i.position[0] += 1.0);
            let first = building.containers.len().min(1);
            building.containers.drain(..first);
            for container in &mut building.containers {
                container.position[0] += 1.0;
                container
                    .items
                    .iter_mut()
                    .for_each(|i| i.position[0] += 1.0);
            }
        }
        Ok(Content::Site(buildings))
    }
}

fn next_set() -> GeneratorSet {
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(NextSite));
    set
}

fn setting(path: &str) -> Setting {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    Setting::load(&path).unwrap_or_else(|e| panic!("{e}"))
}

fn new_game(setting: &Setting) -> Core {
    Core::new_game(setting.clone(), SEED).unwrap_or_else(|error| panic!("{error}"))
}

fn load_with_next(setting: &Setting, save: &[u8]) -> (Core, LoadReport) {
    let loaded = Core::load_with(setting.clone(), next_set(), save);
    loaded.unwrap_or_else(|error| panic!("{error}"))
}

fn entity(core: &Core, id: &PathId) -> Entity {
    let found = core.entity(id).unwrap();
    found.unwrap_or_else(|| panic!("{id} is not there"))
}

fn teleport(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn distance(a: &Position, b: &Position) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
    (x * x + y * y + z * z).sqrt()
}

/// What a generator made in a site: the ID, the kind and the parent of each thing.
fn things(site: &PathId, buildings: &[Building]) -> Vec<(PathId, EntityKind, PathId)> {
    let mut all = Vec::new();
    for building in buildings {
        let kind = EntityKind::Building(building.kind);
        all.push((building.id.clone(), kind, site.clone()));
        for container in &building.containers {
            let kind = EntityKind::Container;
            all.push((container.id.clone(), kind, building.id.clone()));
        }
        let lying = building.items.iter().map(|item| (item, &building.id));
        let stored = building.containers.iter();
        let stored = stored.flat_map(|c| c.items.iter().map(|item| (item, &c.id)));
        for (item, parent) in lying.chain(stored) {
            let kind = EntityKind::Item(item.kind.clone());
            all.push((item.id.clone(), kind, parent.clone()));
        }
    }
    all
}

/// The site generator of the report, with the version of the save.
fn site_drift(saved: u32) -> Difference {
    Difference::Generator {
        name: SITE.to_owned(),
        saved: Some(saved),
        here: Some(standard_version() + 1),
    }
}

/// Checks the sites within 300 m of `around` in `core`, a game that was loaded with the new
/// version: all that is not `promoted` is what the new version makes, and not what the old one
/// made.
fn assert_untouched_is_new(core: &mut Core, around: &Position, promoted: &[&PathId]) {
    let setting = core.setting().clone();
    let old = new_game(&setting);
    let (new, _) = load_with_next(&setting, &old.save().unwrap());
    teleport(core, around);
    let near = core.nearby(300.0).unwrap();
    let (mut there, mut gone) = (0, 0);
    for site in near.iter().filter(|e| e.id.layer() == Layer::Gen) {
        let EntityKind::Site(kind) = site.kind else {
            continue;
        };
        let params = Params::Site {
            kind,
            params: setting.generator_params().site.clone(),
        };
        let [before, after] = [GeneratorSet::standard(), next_set()].map(|set| {
            let made = set.generate(SEED, &site.id, &params).unwrap();
            let Content::Site(buildings) = made else {
                panic!("{made:?}");
            };
            things(&site.id, &buildings)
        });
        for (id, kind, parent) in &after {
            if promoted.contains(&id) {
                continue;
            }
            let found = entity(core, id);
            assert_eq!((&found.kind, &found.parent), (kind, parent), "{id}");
            assert_eq!(found, entity(&new, id));
            let moved = distance(&found.position, &entity(&old, id).position);
            let (least, most) = MOVED;
            assert!((least..=most).contains(&moved), "{id} moved by {moved} m");
            there += 1;
        }
        for (id, ..) in before.iter().filter(|thing| !after.contains(thing)) {
            if !promoted.contains(&id) {
                assert!(core.entity(id).unwrap().is_none(), "{id}");
                gone += 1;
            }
        }
    }
    assert!(there > 5 && gone > 0, "{there} {gone}");
}

/// A generated container with two items at least, near a place that the player goes to.
fn full_container(core: &mut Core) -> (Entity, Vec<Entity>) {
    let body = core.player().position.body.clone();
    let shape = core.setting().body(body.as_str()).unwrap();
    for j in 0..shape.region_grid.get() {
        let region = Region { face: 0, i: 0, j };
        let direction = region.direction(shape.region_grid, [0.5, 0.5]);
        let to = Position {
            body: body.clone(),
            coordinates: direction.map(|x| x * shape.radius),
        };
        teleport(core, &to);
        let near = core.nearby(4_000.0).unwrap();
        let containers = near.into_iter().filter(|e| e.kind == EntityKind::Container);
        for container in containers {
            let inside = core.contents(&container.id).unwrap();
            if inside.len() >= 2 {
                return (container, inside);
            }
        }
    }
    panic!("no region of the row has such a container");
}

/// One item is dropped in a generated building, and one is still with the player.
#[test]
fn an_older_save_keeps_what_was_touched_and_the_rest_is_new() {
    let demo = setting("../../settings/demo/setting.toml");
    let mut core = new_game(&demo);
    let (container, inside) = full_container(&mut core);
    let [dropped, carried] = [&inside[0].id, &inside[1].id];
    teleport(&mut core, &container.position);
    for item in [dropped, carried] {
        let to = entity(&core, item).position;
        teleport(&mut core, &to);
        core.command(Command::Take { item: item.clone() }).unwrap();
    }
    let building = entity(&core, &container.parent);
    teleport(&mut core, &building.position);
    let drop = Command::Drop {
        item: dropped.clone(),
    };
    core.command(drop).unwrap();
    let promoted = [dropped, carried].map(|item| entity(&core, item));
    assert_eq!(promoted[0].parent, building.id);
    assert_eq!(promoted[0].position, building.position);
    let save = core.save().unwrap();

    let (mut loaded, report) = load_with_next(&demo, &save);
    // Every promoted entity is as it was saved, the player too, and so is every fact.
    for saved in &promoted {
        assert_eq!(entity(&loaded, &saved.id), *saved);
    }
    assert_eq!(loaded.player(), core.player());
    assert_eq!(loaded.facts(), core.facts());
    assert_eq!(loaded.time(), core.time());
    assert_eq!(loaded.state_hash(), core.state_hash());
    assert_eq!(report.differences, [site_drift(standard_version())]);

    assert_untouched_is_new(&mut loaded, &building.position, &[dropped, carried]);
    // Also after that it is where it was dropped, and only there.
    let near = loaded.nearby(100.0).unwrap();
    let found: Vec<_> = near.iter().filter(|e| e.id == *dropped).collect();
    assert_eq!(found, [&promoted[0]]);
}

/// The same with the sample save of format 1, which no version of the core changes. What is in
/// it is read from its text here.
#[test]
fn the_sample_save_keeps_what_was_touched_and_the_rest_is_new() {
    let sample = setting("tests/fixtures/saves/v1/setting.toml");
    let save = include_str!("../../../../golden/saves/v1.jsonl");
    let lines: Vec<Value> = save
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let id = |value: &Value| -> PathId { value.as_str().unwrap().parse().unwrap() };
    let position = |value: &Value| Position {
        body: id(&value["body"]),
        coordinates: [0, 1, 2].map(|k| value["coordinates"][k].as_f64().unwrap()),
    };
    let of_kind = |kind: &str| {
        let lines = lines.iter().map(|line| &line["entity"]);
        let lines = lines.filter(|line| line["kind"] == *kind);
        lines.cloned().collect::<Vec<_>>()
    };

    let (mut loaded, report) = load_with_next(&sample, save.as_bytes());
    let drift =
        |found: &&Difference| matches!(found, Difference::Generator { name, .. } if name == SITE);
    let saved = lines[0]["generators"][SITE].as_u64().unwrap();
    let saved = site_drift(saved.try_into().unwrap());
    let found: Vec<_> = report.differences.iter().filter(drift).collect();
    assert_eq!(found, [&saved]);

    let [player] = &of_kind("player")[..] else {
        panic!("one player");
    };
    assert_eq!(loaded.player().id, id(&player["id"]));
    let here = position(&player["state"]["position"]);
    assert_eq!(loaded.player().position, here);
    let mut promoted = Vec::new();
    let mut dropped = None;
    for item in of_kind("item") {
        let found = entity(&loaded, &id(&item["id"]));
        let kind = item["state"]["item_kind"].as_str().unwrap();
        assert_eq!(found.kind, EntityKind::Item(kind.to_owned()));
        let place = &item["state"]["place"];
        if *place == *"carried" {
            assert_eq!(found.position, here);
            assert_eq!(found.parent, loaded.player().id);
            assert!(loaded.player().carried.contains(&found.id));
        } else {
            let there = position(&place["in"]["position"]);
            assert_eq!(found.position, there);
            // The building is still there today. If a later version of the generator of sites
            // has none there, the report says what the item is in.
            let moved = report.differences.iter().find_map(|found| match found {
                Difference::ItemParent {
                    item: moved, here, ..
                } if *moved == id(&item["id"]) => here.clone(),
                _ => None,
            });
            assert_eq!(found.parent, moved.unwrap_or(id(&place["in"]["parent"])));
            dropped = Some(there);
        }
        promoted.push(found.id);
    }
    assert_eq!(promoted.len(), 2);
    let facts = lines.iter().filter(|line| line.get("fact").is_some());
    assert_eq!(loaded.facts().len(), facts.count());

    let around = dropped.expect("one item lies somewhere");
    assert_untouched_is_new(&mut loaded, &around, &promoted.iter().collect::<Vec<_>>());
}
