//! Taking and dropping items, and saves, through the core's public API. The rules are in
//! `docs/adr/0006-save-format.md`.

use std::{cell::Cell, collections::BTreeSet, fs, path::Path, process, rc::Rc, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, ReplayError},
    fact::{Cause, ChangedMarket, Fact, FactKind, MacroFact, PlayerFact, Position},
    flight::Input,
    galaxy_map::MapError,
    generators::{Building, Content, GenerateError, Generator, GeneratorSet, Params},
    jump::IN_SYSTEM,
    life::LEAST_SLEEP,
    lookup::{Entity, EntityKind, LookupError},
    narrator::{FakeProvider, ShiftDemand},
    path_id::PathId,
    save::{Difference, LoadError, MOST_BYTES, MOST_LINE, SaveError},
    setting::Setting,
    ship::FlightState,
    sky::{SkyError, sky},
    trip::TripError,
};
use proptest::{collection::vec, prelude::*};

/// The sample save of format 1.
const GOLDEN: &str = include_str!("../../../golden/saves/v1.jsonl");

/// The sample save of format 1 with a market.
const MARKET_GOLDEN: &str = include_str!("../../../golden/saves/v1-market.jsonl");

/// The sample save of format 1 with two consults of the narrator, and what the fake says in the
/// session that made it.
const NARRATOR_GOLDEN: &str = include_str!("../../../golden/saves/v1-narrator.jsonl");
const TRANSCRIPT: &str = include_str!("fixtures/narrator/session.json");

/// The sample save of format 1 with items that are used up, and a sleep.
const USE_GOLDEN: &str = include_str!("../../../golden/saves/v1-use.jsonl");

/// The sample save of format 1 with an item that was thrown.
const THROW_GOLDEN: &str = include_str!("../../../golden/saves/v1-throw.jsonl");

/// The sample save of format 1 with jumps of the ship, one of them to a star.
const JUMP_GOLDEN: &str = include_str!("../../../golden/saves/v1-jump.jsonl");

/// The sample save of format 1 with what harms the player.
const ENDURED_GOLDEN: &str = include_str!("../../../golden/saves/v1-endured.jsonl");

/// The sample save of format 1 with a line that the rule `transport` suspends, lets run again and
/// suspends again.
const LINES_GOLDEN: &str = include_str!("../../../golden/saves/v1-lines.jsonl");

/// The files of the one pack of the setting that the sample save was made with.
const MANIFEST: &str = include_str!("fixtures/saves/v1/pack/pack.toml");
const PACK: &str = include_str!("fixtures/saves/v1/pack/records/world.toml");

const MOON: &str = "auth:/rim/lode/pebble";
const OTHER_MOON: &str = "auth:/rim/lode/pebble-2";
const PLAYER: &str = "auth:/rim/player";
const CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1";
const HUT: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut";
const COIL: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/coil";
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";
const HOUR: u64 = GameTime::HOUR.0;

/// The pack that the setting of the sample save with a market has besides.
const MARKET_MANIFEST: &str = include_str!("fixtures/saves/v1-market/pack/pack.toml");
const MARKET_PACK: &str = include_str!("fixtures/saves/v1-market/pack/records/market.toml");

/// The setting of the sample save with these files in its pack.
fn setting_of(name: &str, manifest: &str, records: &[(&str, &str)]) -> Setting {
    setting_of_packs(name, &[(manifest, records)])
}

/// The setting of the sample save with these packs, each a manifest and record files. `name`
/// is the name of a directory for it, one for each test. Runs of this binary can overlap, so
/// the name also holds the process ID. The directory is removed once the setting is loaded.
fn setting_of_packs(name: &str, packs: &[(&str, &[(&str, &str)])]) -> Setting {
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("saves-{name}-{}", process::id()));
    // A process that was killed can have left one, and its ID can come back.
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    let names: Vec<_> = (0..packs.len()).map(|k| format!("pack-{k}")).collect();
    for (name, (manifest, records)) in names.iter().zip(packs) {
        let pack = dir.join(name);
        fs::create_dir_all(pack.join("records")).unwrap();
        fs::write(pack.join("pack.toml"), manifest).unwrap();
        for (file, text) in *records {
            fs::write(pack.join("records").join(file), text).unwrap();
        }
    }
    let text = format!("id = 'sample'\npacks = {names:?}");
    fs::write(dir.join("setting.toml"), text).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

static SAMPLE: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    Setting::load(&fixtures.join("saves/v1/setting.toml")).unwrap_or_else(|e| panic!("{e}"))
});

/// [`SAMPLE`] with a market.
static WITH_MARKET: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-market/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// [`SAMPLE`] with a market and the texts for the narrator.
static WITH_NARRATOR: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-narrator/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// [`SAMPLE`] with things to use.
static WITH_USE: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-use/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// [`SAMPLE`] with a gravity on its moon, so that things can be thrown there.
static WITH_THROW: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-throw/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// [`SAMPLE`] with a line that a market supplies.
static WITH_LINES: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-lines/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn new_game(seed: u64) -> Core {
    Core::new_game(SAMPLE.clone(), seed).unwrap_or_else(|error| panic!("{error}"))
}

fn load(save: &[u8]) -> Result<Core, LoadError> {
    Core::load(SAMPLE.clone(), save).map(|(core, _)| core)
}

/// The game of a save that loads.
fn loaded(save: &[u8]) -> Core {
    load(save).unwrap_or_else(|error| panic!("{error}"))
}

fn save(core: &Core) -> Vec<u8> {
    core.save().unwrap()
}

fn text(core: &Core) -> String {
    String::from_utf8(save(core)).unwrap()
}

fn entity(core: &Core, id: &PathId) -> Entity {
    let found = core.entity(id).unwrap();
    found.unwrap_or_else(|| panic!("{id} is not there"))
}

fn go(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn take(core: &mut Core, item: &PathId) -> Result<Vec<Event>, CommandError> {
    core.command(Command::Take { item: item.clone() })
}

fn put(core: &mut Core, item: &PathId) -> Result<Vec<Event>, CommandError> {
    core.command(Command::Drop { item: item.clone() })
}

/// Goes to an item and takes it.
fn fetch(core: &mut Core, item: &PathId) {
    let place = entity(core, item).position;
    go(core, &place);
    let taken = Event::ItemTaken { item: item.clone() };
    assert_eq!(take(core, item), Ok(vec![taken]));
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// The position `by` metres farther along each axis.
fn moved_by(position: &Position, by: [f64; 3]) -> Position {
    Position {
        body: position.body.clone(),
        coordinates: [0, 1, 2].map(|k| position.coordinates[k] + by[k]),
    }
}

fn higher(position: &Position, times: f64) -> Position {
    Position {
        body: position.body.clone(),
        coordinates: position.coordinates.map(|x| x * times),
    }
}

fn is_item(entity: &Entity) -> bool {
    matches!(entity.kind, EntityKind::Item(_))
}

fn ids(entities: &[Entity]) -> Vec<&PathId> {
    entities.iter().map(|entity| &entity.id).collect()
}

/// Every entity of the moon in the game of seed 7, before anybody touched one.
static UNTOUCHED: LazyLock<Vec<Entity>> = LazyLock::new(|| new_game(7).nearby(10_000.0).unwrap());

/// The generated containers with two items at least, each with these.
fn full_lockers() -> impl Iterator<Item = (&'static Entity, Vec<&'static Entity>)> {
    let lockers = UNTOUCHED.iter().filter(|e| e.kind == EntityKind::Container);
    let with_items = lockers.map(|locker| {
        let inside = UNTOUCHED.iter().filter(|e| e.parent == locker.id);
        (locker, inside.collect::<Vec<_>>())
    });
    with_items.filter(|(_, items)| items.len() >= 2)
}

// -- taking and dropping ---------------------------------------------------------

#[test]
fn a_taken_item_is_with_the_player_and_nowhere_else() {
    let mut core = new_game(7);
    let (locker, inside) = full_lockers().next().unwrap();
    let item = inside[0];
    go(&mut core, &item.position);
    assert_eq!(core.contents(&locker.id).unwrap().len(), inside.len());
    assert!(core.nearby(1.0).unwrap().contains(item));

    let events = take(&mut core, &item.id);
    let taken = Event::ItemTaken {
        item: item.id.clone(),
    };
    assert_eq!(events, Ok(vec![taken]));
    assert_eq!(core.player().carried, BTreeSet::from([item.id.clone()]));
    let rest = core.contents(&locker.id).unwrap();
    assert_eq!(rest.iter().collect::<Vec<_>>(), inside[1..]);
    let near = core.nearby(1.0).unwrap();
    assert!(near.contains(locker) && !ids(&near).contains(&&item.id));

    // It is where the player is, wherever they go.
    go(&mut core, &higher(&item.position, 1.5));
    let mut carried = item.clone();
    carried.position = core.player().position.clone();
    carried.parent = id(PLAYER);
    assert_eq!(entity(&core, &item.id), carried);
    assert_eq!(core.contents(&id(PLAYER)).unwrap(), [carried]);

    let took = &core.facts()[1];
    let kind = PlayerFact::Took {
        item: item.id.clone(),
    };
    assert_eq!(took.cause(), &Cause::Player);
    assert_eq!(*took.kind(), FactKind::Player(kind));
}

#[test]
fn a_dropped_item_is_where_the_player_was() {
    let mut core = new_game(7);
    let item = &full_lockers().next().unwrap().1[0].id;
    let camp = entity(&core, &id(CAMP)).position;
    let beside_an_item = |locker: &&Entity| {
        let mut items = UNTOUCHED.iter().filter(|e| is_item(e));
        locker.kind == EntityKind::Container && items.any(|item| item.parent == locker.parent)
    };
    let house = &UNTOUCHED.iter().find(beside_an_item).unwrap().parent;
    // On the ground of a generated building with a container and an item of its own, on that
    // of the hut, in the camp outside it, in the air over a region, and in that region of
    // another moon.
    let spots = [
        (entity(&core, house).position, house.to_string()),
        (entity(&core, &id(HUT)).position, HUT.to_owned()),
        (camp.clone(), CAMP.to_owned()),
        (
            Position {
                body: id(MOON),
                coordinates: [0.0, 0.0, -9_000.0],
            },
            format!("gen:/{}/r5-2-2", id(MOON).path()),
        ),
        (
            Position {
                body: id(OTHER_MOON),
                coordinates: [0.0, 0.0, -9_000.0],
            },
            format!("gen:/{}/r5-2-2", id(OTHER_MOON).path()),
        ),
    ];
    fetch(&mut core, item);
    for (spot, parent) in &spots {
        go(&mut core, spot);
        let dropped = Event::ItemDropped { item: item.clone() };
        assert_eq!(put(&mut core, item), Ok(vec![dropped]));
        assert_eq!(core.player().carried, BTreeSet::new());
        let last = core.facts().last().unwrap();
        let kind = PlayerFact::Dropped {
            item: item.clone(),
            parent: id(parent),
            position: spot.clone(),
        };
        assert_eq!(*last.kind(), FactKind::Player(kind));

        go(&mut core, &higher(spot, 1.0001));
        let found = entity(&core, item);
        assert_eq!((&found.position, found.parent.as_str()), (spot, &**parent));
        let near = core.nearby(5.0).unwrap();
        assert_eq!(near.iter().filter(|e| e.id == *item).count(), 1);
        let inside = core.contents(&id(parent)).unwrap();
        assert!(inside.contains(&found));
        assert!(inside.is_sorted_by_key(|e| &e.id), "{:?}", ids(&inside));
        let elsewhere = spots.iter().filter(|(_, other)| other != parent);
        for (_, other) in elsewhere {
            assert!(!ids(&core.contents(&id(other)).unwrap()).contains(&item));
        }
        // Not near from the same place on the other moon, nor from far away.
        let body = if spot.body == id(MOON) {
            OTHER_MOON
        } else {
            MOON
        };
        let body = id(body);
        for place in [
            Position {
                body,
                ..spot.clone()
            },
            higher(spot, 1.1),
        ] {
            go(&mut core, &place);
            assert!(!ids(&core.nearby(5.0).unwrap()).contains(&item));
        }
        fetch(&mut core, item);
    }
    // One item was touched, however often.
    let touched = text(&core).matches(r#""kind":"item""#).count();
    assert_eq!(touched, 1);
}

/// VISION.md, Touch and promotion: the item is promoted, and nothing else.
#[test]
fn a_take_changes_no_other_entity() {
    let mut core = new_game(7);
    let (_, inside) = full_lockers().next().unwrap();
    fetch(&mut core, &inside[0].id);
    let far = Position {
        body: id(MOON),
        coordinates: core.player().position.coordinates.map(|x| -x),
    };
    go(&mut core, &far);
    put(&mut core, &inside[0].id).unwrap();
    let all = core.nearby(10_000.0).unwrap();
    assert_eq!(all.len(), UNTOUCHED.len());
    assert!(all.is_sorted_by_key(|e| &e.id));
    let changed: Vec<_> = all.iter().filter(|e| !UNTOUCHED.contains(e)).collect();
    assert_eq!(changed, [&entity(&core, &inside[0].id)]);
}

#[test]
fn an_item_is_taken_from_three_metres_and_no_farther() {
    let mut core = new_game(7);
    let lamp = entity(&core, &id(LAMP));
    for (by, reached) in [
        ([3.0, 0.0, 0.0], true),
        ([0.0, -2.9, 0.0], true),
        ([3.1, 0.0, 0.0], false),
        ([2.0, 2.0, 2.0], false),
        ([1.7, 1.7, 1.7], true),
    ] {
        let to = moved_by(&lamp.position, by);
        // The sum of a coordinate and 3 is not always 3 more.
        let off = [0, 1, 2].map(|k| to.coordinates[k] - lamp.position.coordinates[k]);
        assert!(
            !reached || off.iter().map(|x| x * x).sum::<f64>() <= 9.0,
            "{off:?}"
        );
        go(&mut core, &to);
        let before = save(&core);
        let taken = take(&mut core, &lamp.id);
        if reached {
            assert!(taken.is_ok(), "{by:?}: {taken:?}");
            put(&mut core, &lamp.id).unwrap();
            // Back to where it lay.
            core = new_game(7);
        } else {
            assert_eq!(taken, Err(CommandError::OutOfReach(lamp.id.clone())));
            assert_eq!(save(&core), before);
        }
    }
}

#[test]
fn a_take_or_a_drop_that_fails_changes_nothing() {
    let mut core = new_game(7);
    fetch(&mut core, &id(COIL));
    let far = &full_lockers().next().unwrap().1[0].id;
    let (item, gone) = (id(COIL), id("gen:/rim/lode/pebble/r0-0-0/site-9/item-1"));
    let before = (save(&core), core.state_hash());
    let hut = entity(&core, &id(HUT)).position;
    for (command, error) in [
        (
            Command::Take { item: item.clone() },
            CommandError::AlreadyCarried(item.clone()),
        ),
        // Within reach, and no items.
        (
            Command::Take { item: id(HUT) },
            CommandError::NoSuchItem(id(HUT)),
        ),
        (
            Command::Take { item: id(PLAYER) },
            CommandError::NoSuchItem(id(PLAYER)),
        ),
        (
            Command::Take { item: gone.clone() },
            CommandError::NoSuchItem(gone.clone()),
        ),
        (
            Command::Take { item: far.clone() },
            CommandError::OutOfReach(far.clone()),
        ),
        // Never touched, and nowhere.
        (
            Command::Drop { item: id(LAMP) },
            CommandError::NotCarried(id(LAMP)),
        ),
        (
            Command::Drop { item: gone.clone() },
            CommandError::NotCarried(gone),
        ),
    ] {
        assert_eq!(core.command(command.clone()), Err(error), "{command:?}");
        assert_eq!((save(&core), core.state_hash()), before, "{command:?}");
    }

    // Touched, and dropped again.
    put(&mut core, &item).unwrap();
    let before = save(&core);
    assert_eq!(
        put(&mut core, &item),
        Err(CommandError::NotCarried(item.clone()))
    );
    assert_eq!(save(&core), before);

    // At the same coordinates on the other moon.
    let there = Position {
        body: id(OTHER_MOON),
        ..entity(&core, &item).position
    };
    go(&mut core, &there);
    assert_eq!(
        take(&mut core, &item),
        Err(CommandError::OutOfReach(item.clone()))
    );
    go(&mut core, &hut);
    assert!(take(&mut core, &item).is_ok());
}

/// A generator puts each thing in its parent, so dropping it there finds the same parent.
/// That of an item in a container is the building that the container is in.
#[test]
fn a_drop_finds_the_building_or_site_around_the_player() {
    let mut core = new_game(7);
    fetch(&mut core, &id(COIL));
    let place_of = |core: &mut Core, position: &Position| {
        go(core, position);
        put(core, &id(COIL)).unwrap();
        let parent = entity(core, &id(COIL)).parent;
        take(core, &id(COIL)).unwrap();
        parent
    };
    let parent = |id: &PathId| UNTOUCHED.iter().find(|e| e.id == *id).unwrap();
    let mut kinds = [0; 4];
    // Every 23rd: there are thousands. How high the player is does not matter.
    for (k, found) in UNTOUCHED.iter().step_by(23).enumerate() {
        let (kind, around) = match found.kind {
            EntityKind::Site(_) | EntityKind::Building(_) => (0, found),
            EntityKind::Container => (1, parent(&found.parent)),
            _ => match parent(&found.parent) {
                locker if locker.kind == EntityKind::Container => (2, parent(&locker.parent)),
                building => (3, building),
            },
        };
        kinds[kind] += 1;
        let spot = higher(&found.position, [1.0, 0.5, 40.0][k % 3]);
        let actual = place_of(&mut core, &spot);
        if matches!(found.kind, EntityKind::Site(_)) {
            // A building can stand on the centre of its site.
            assert!(actual.as_str().starts_with(found.id.as_str()), "{actual}");
        } else {
            assert_eq!(actual, around.id, "{}", found.id);
        }
    }
    assert!(kinds.iter().all(|count| *count > 10), "{kinds:?}");
}

#[test]
fn a_drop_measures_the_footprint_and_the_reach_of_a_site() {
    let mut core = new_game(7);
    fetch(&mut core, &id(COIL));
    let camp = entity(&core, &id(CAMP)).position.coordinates;
    let hut = entity(&core, &id(HUT)).position.coordinates;
    let lamp = entity(&core, &id(LAMP)).position.coordinates;
    // Of the plane of the camp, from two places on it: the hut is at (3, -2) and the lamp
    // at (1, 1). Straight up is left out, because height does not matter.
    let length = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let up = camp.map(|x| x / length(camp));
    let on_plane = |v: [f64; 3]| {
        let along: f64 = (0..3).map(|k| v[k] * up[k]).sum();
        [0, 1, 2].map(|k| v[k] * 1_500.0 / along - up[k] * 1_500.0)
    };
    let (hut, lamp) = (on_plane(hut), on_plane(lamp));
    // hut = 3a - 2b and lamp = a + b, so 5a = hut + 2 lamp and 5b = 3 lamp - hut.
    let a = [0, 1, 2].map(|k| (hut[k] + 2.0 * lamp[k]) / 5.0);
    let b = [0, 1, 2].map(|k| (3.0 * lamp[k] - hut[k]) / 5.0);
    let region = format!("gen:/{}/r0-3-3", id(MOON).path());
    for ([x, y], parent) in [
        // 6 by 4 around (3, -2).
        ([0.01, -2.0], HUT),
        ([-0.01, -2.0], CAMP),
        ([5.99, -3.99], HUT),
        ([6.01, -3.99], CAMP),
        ([5.99, -4.01], CAMP),
        ([3.0, -0.01], HUT),
        ([3.0, 0.01], CAMP),
        // 60 m around the centre.
        ([-59.9, 0.0], CAMP),
        ([-60.1, 0.0], &region),
        ([42.0, 42.0], CAMP),
        ([43.0, 43.0], &region),
    ] {
        let coordinates = [0, 1, 2].map(|k| up[k] * 1_500.0 + x * a[k] + y * b[k]);
        let spot = Position {
            body: id(MOON),
            coordinates,
        };
        go(&mut core, &spot);
        put(&mut core, &id(COIL)).unwrap();
        assert_eq!(entity(&core, &id(COIL)).parent.as_str(), parent, "{x} {y}");
        take(&mut core, &id(COIL)).unwrap();
    }
}

/// Two authored buildings share a strip 1 m wide. Two authored sites are about 70 m apart, so
/// each one reaches the middle, and not the centre of the other.
#[test]
fn a_drop_where_buildings_or_sites_overlap_is_in_the_one_whose_id_comes_first() {
    let camp_2 = CAMP.replace("site-1", "site-2");
    let hut_2 = format!("{HUT}-2");
    let more = format!(
        "{PACK}
[[building]]
id = '{hut_2}'
kind = 'ruin'
position = [8.0, -2.0]
footprint = [6.0, 4.0]

[[site]]
id = '{camp_2}'
name = 'Second camp'
kind = 'ruin'
position = [0.65, 0.5]
"
    );
    let setting = setting_of("overlap", MANIFEST, &[("world.toml", &more)]);
    let mut core = Core::new_game(setting, 7).unwrap();
    fetch(&mut core, &id(COIL));
    for (first, second) in [(HUT, &*hut_2), (CAMP, &*camp_2)] {
        let [a, b] = [first, second].map(|place| entity(&core, &id(place)).position);
        let middle = [0, 1, 2].map(|k| (b.coordinates[k] - a.coordinates[k]) / 2.0);
        for (spot, parent) in [(moved_by(&a, middle), first), (b, second)] {
            go(&mut core, &spot);
            put(&mut core, &id(COIL)).unwrap();
            assert_eq!(entity(&core, &id(COIL)).parent.as_str(), parent);
            take(&mut core, &id(COIL)).unwrap();
        }
    }
}

/// A line from there through the centre of the body meets the building.
#[test]
fn a_drop_opposite_a_building_is_not_in_it() {
    let mut core = new_game(7);
    fetch(&mut core, &id(COIL));
    let opposite = higher(&entity(&core, &id(HUT)).position, -1.0);
    go(&mut core, &opposite);
    put(&mut core, &id(COIL)).unwrap();
    let parent = entity(&core, &id(COIL)).parent;
    assert_eq!(Some(parent), core.region(&opposite));
}

/// Where the 60 m of a site can touch more than 1,000 regions, a drop is refused.
#[test]
fn a_drop_where_no_place_can_be_told_is_an_error() {
    let fine = PACK
        .replace("region_grid = 5", "region_grid = 100_000")
        .replace("/r0-3-3/", "/r0-60000-60000/");
    let setting = setting_of("fine", MANIFEST, &[("world.toml", &fine)]);
    let mut core = Core::new_game(setting, 7).unwrap();
    let coil = id(&COIL.replace("/r0-3-3/", "/r0-60000-60000/"));
    fetch(&mut core, &coil);
    let before = save(&core);
    let error = CommandError::Lookup(LookupError::TooWide);
    assert_eq!(put(&mut core, &coil), Err(error));
    assert_eq!(save(&core), before);

    // What is not carried is dropped nowhere, so the place does not matter.
    let lamp = id(&LAMP.replace("/r0-3-3/", "/r0-60000-60000/"));
    let error = CommandError::NotCarried(lamp.clone());
    assert_eq!(put(&mut core, &lamp), Err(error));
    assert_eq!(save(&core), before);
}

#[test]
fn a_command_error_says_what_is_wrong() {
    let error = "".parse::<PathId>().unwrap_err();
    let shown = [
        CommandError::NoSuchItem(id(COIL)).to_string(),
        CommandError::OutOfReach(id(COIL)).to_string(),
        CommandError::AlreadyCarried(id(COIL)).to_string(),
        CommandError::NotCarried(id(COIL)).to_string(),
        CommandError::Lookup(LookupError::Generate(GenerateError::from(error))).to_string(),
    ];
    let expected = [
        &format!("no item has the ID {COIL}"),
        &format!("{COIL} is more than 3 m away"),
        &format!("the player already carries {COIL}"),
        &format!("the player does not carry {COIL}"),
        "\"\" is not a path ID",
    ];
    assert_eq!(shown, expected);
}

#[test]
fn a_refit_error_says_what_is_wrong() {
    // A name that no pack has can be any text, so it is shown bounded and escaped.
    let odd = "a\nb".to_owned();
    let shown = [
        CommandError::NotAtSettlement,
        CommandError::NoSuchBay(7),
        CommandError::NoSuchModuleKind(odd),
        CommandError::AlreadyFitted("tank".to_owned()),
        CommandError::NoJoint {
            front: "engine".to_owned(),
            rear: "tank".to_owned(),
        },
        CommandError::CannotPayFor("drive".to_owned()),
        CommandError::TooMuchMoney,
    ]
    .map(|error| error.to_string());
    let expected = [
        "the ship is at no settlement",
        "the ship has no bay 7 to change",
        "no module kind has the ID a\\nb",
        "the bay has the module tank already",
        "the module tank does not join behind the module engine",
        "the player cannot pay for the module drive",
        "the player cannot hold that much money",
    ];
    assert_eq!(shown, expected);
}

#[test]
fn a_log_with_a_take_or_a_drop_that_did_not_happen_is_not_replayed() {
    let mut core = new_game(7);
    fetch(&mut core, &id(COIL));
    let hut = entity(&core, &id(HUT)).position;
    go(&mut core, &hut);
    put(&mut core, &id(COIL)).unwrap();
    let good = core.facts().to_vec();
    let again = Core::replay(SAMPLE.clone(), 7, &good).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(save(&again), save(&core));

    let spot = core.player().position.clone();
    let fact = |seq, kind| Fact::by_player(seq, GameTime(0), kind);
    let dropped = |parent: &str, position: &Position| PlayerFact::Dropped {
        item: id(COIL),
        parent: id(parent),
        position: position.clone(),
    };
    assert_eq!(good[3], fact(3, dropped(HUT, &spot)));
    let gone = id(&format!("{HUT}/gone"));
    let log = |k: usize, kind| [&good[..k], &[fact(k as u64, kind)]].concat();
    for (facts, seq) in [
        (log(3, dropped(CAMP, &spot)), 3),
        (log(3, dropped(HUT, &higher(&spot, 1.1))), 3),
        // Out of reach, not in the world, no item, and already carried.
        (log(0, PlayerFact::Took { item: id(COIL) }), 0),
        (log(1, PlayerFact::Took { item: gone }), 1),
        (log(1, PlayerFact::Took { item: id(HUT) }), 1),
        (log(2, PlayerFact::Took { item: id(COIL) }), 2),
        (log(1, dropped(HUT, &good_place(&good))), 1),
    ] {
        let error = Core::replay(SAMPLE.clone(), 7, &facts).err();
        assert_eq!(error, Some(ReplayError::Fact { seq }), "{facts:?}");
    }
}

/// Where the first move of a log went.
fn good_place(facts: &[Fact]) -> Position {
    match facts[0].kind() {
        FactKind::Player(PlayerFact::Moved { to }) => to.clone(),
        other => panic!("{other:?}"),
    }
}

// -- the sample save ---------------------------------------------------------------

/// A save up to the entries of the generators in its header, these entries, and all after them.
fn around_generators(save: &str) -> (&str, &str, &str) {
    let (before, rest) = save.split_once(r#""generators":{"#).unwrap();
    let (entries, after) = rest.split_once('}').unwrap();
    (before, entries, after)
}

/// The generators of the standard set that the header of this sample file does not name, by name,
/// each with its version. It reads the text of the file, so that no load decides what a load is
/// expected to report (ADR 0006, D15).
fn added_generators(sample: &str) -> Vec<(&'static str, u32)> {
    let (_, entries, _) = around_generators(sample);
    let set = GeneratorSet::standard();
    let all = set.iter().map(|g| (g.name(), g.version()));
    all.filter(|(name, _)| !entries.contains(&format!("\"{name}\":")))
        .collect()
}

/// The report of a load of this sample file, or of an edited copy of it: `lines`, and one for each
/// added generator, by name among the generators in `lines`.
fn with_added(sample: &str, mut lines: Vec<Difference>) -> Vec<Difference> {
    for (name, version) in added_generators(sample) {
        let before = |line: &&Difference| match line {
            Difference::Generator { name: other, .. } => **other < *name,
            _ => false,
        };
        let at = lines.iter().take_while(before).count();
        let line = Difference::Generator {
            name: name.to_owned(),
            saved: None,
            here: Some(version),
        };
        lines.insert(at, line);
    }
    lines
}

/// This sample file as its session writes it now: the same bytes, and in the header an entry for
/// each added generator.
fn written_now(sample: &str) -> String {
    let (before, entries, after) = around_generators(sample);
    let added = added_generators(sample).into_iter();
    let added = added.map(|(name, version)| format!("\"{name}\":{version}"));
    let mut entries: Vec<_> = entries.split(',').map(str::to_owned).chain(added).collect();
    entries.sort();
    let entries = entries.join(",");
    format!("{before}\"generators\":{{{entries}}}{after}")
}

const BUILDING: &str = "gen:/rim/lode/pebble/r5-0-2/site-1/house-4";

/// Where the player is at the end of the session.
fn elsewhere() -> Position {
    Position {
        body: id(OTHER_MOON),
        coordinates: [1_000.5, -250.25, 1_100.125],
    }
}

/// The session that made `golden/saves/v1.jsonl`: a new game, a teleport into a generated
/// building, two items taken from a container there, a teleport within the building, one
/// item dropped, a wait of 30 days, and a teleport to another body. So the player and the
/// item are in different places, and the facts have different times.
fn sample_session() -> Core {
    let mut core = new_game(7);
    let spot = entity(&core, &id(BUILDING)).position;
    go(&mut core, &spot);
    let [first, second] = in_locker();
    for item in [&first, &second] {
        take(&mut core, item).unwrap();
    }
    go(&mut core, &moved_by(&spot, [-1.0, 0.0, 0.5]));
    put(&mut core, &first).unwrap();
    wait(&mut core, 30 * GameTime::DAY.0);
    go(&mut core, &elsewhere());
    core
}

fn in_locker() -> [PathId; 2] {
    ["item-1", "item-2"].map(|item| id(&format!("{BUILDING}/locker-2/{item}")))
}

/// AGENTS.md, rule 7.
#[test]
fn the_sample_save_loads_and_holds_the_session() {
    let (mut core, report) = Core::load(SAMPLE.clone(), GOLDEN.as_bytes()).unwrap();
    // With one changed byte in a file of its pack this has another line (ADR 0006, D15).
    assert_eq!(report.differences, with_added(GOLDEN, vec![]));
    let month = GameTime(155_520_000);
    assert_eq!(core.time(), month);

    let on_moon = |coordinates| Position {
        body: id(MOON),
        coordinates,
    };
    let centre = on_moon([-729.9983421514362, -52.26656261702015, -1390.2158595276856]);
    let aside = on_moon([-730.9983421514362, -52.26656261702015, -1389.7158595276856]);
    let [first, second] = in_locker();
    let player = core.player();
    let here = (PLAYER, &elsewhere());
    assert_eq!((player.id.as_str(), &player.position), here);
    assert_eq!(player.carried, BTreeSet::from([second.clone()]));
    let wire = entity(&core, &first);
    assert_eq!(wire.kind, EntityKind::Item("wire".to_owned()));
    assert_eq!((wire.parent.as_str(), &wire.position), (BUILDING, &aside));
    let lamp = entity(&core, &second);
    assert_eq!(lamp.kind, EntityKind::Item("hand-lamp".to_owned()));
    assert_eq!((lamp.parent.as_str(), &lamp.position), here);

    let start = GameTime(0);
    let kinds = [
        (start, PlayerFact::Moved { to: centre }),
        (
            start,
            PlayerFact::Took {
                item: first.clone(),
            },
        ),
        (start, PlayerFact::Took { item: second }),
        (start, PlayerFact::Moved { to: aside.clone() }),
        (
            start,
            PlayerFact::Dropped {
                item: first.clone(),
                parent: id(BUILDING),
                position: aside.clone(),
            },
        ),
        (start, PlayerFact::Waited { duration: month }),
        (month, PlayerFact::Moved { to: elsewhere() }),
    ];
    let facts: Vec<_> = (0..)
        .zip(kinds)
        .map(|(seq, (time, kind))| Fact::by_player(seq, time, kind))
        .collect();
    assert_eq!(core.facts(), facts);

    // And the game goes on.
    go(&mut core, &aside);
    take(&mut core, &first).unwrap();
    assert_eq!(core.player().carried.len(), 2);
}

/// Unlike the test above, this one goes when the core writes a later format or a generator
/// has a new version: then nobody can make this save any more. An added generator does not make it
/// go.
#[test]
fn the_session_makes_the_sample_save() {
    assert_eq!(text(&sample_session()), written_now(GOLDEN));
}

/// The session that made `golden/saves/v1-market.jsonl`: a new game, a wait, two live steps at
/// rest over a whole hour, an item taken, and a wait of two hours. So the market has changed in
/// a step and in a wait, and once a move is between the wait and the fact of the rule.
fn market_session() -> Core {
    let mut core = Core::new_game(WITH_MARKET.clone(), 7).unwrap();
    wait(&mut core, HOUR - 38);
    for _ in 0..2 {
        core.step().unwrap();
    }
    fetch(&mut core, &id(LAMP));
    wait(&mut core, 2 * HOUR);
    core
}

/// The stock and the price of the market of the sample.
fn market(core: &Core) -> Option<(u32, u32)> {
    core.market(&id(MARKET)).map(|m| (m.stock, m.price))
}

/// The fact of the rule in the tick of an hour, with these numbers for the market.
fn ticked(seq: u64, hour: u64, (stock, price): (u32, u32)) -> Fact {
    let id = id(MARKET);
    let changed = vec![ChangedMarket { id, stock, price }];
    let kind = MacroFact::Markets(changed);
    Fact::by_rule(seq, GameTime(hour * HOUR), "market", kind)
}

/// AGENTS.md, rule 7, for what a macro tick leaves.
#[test]
fn the_sample_save_with_a_market_loads_and_holds_the_session() {
    let load = Core::load(WITH_MARKET.clone(), MARKET_GOLDEN.as_bytes());
    let (mut core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(MARKET_GOLDEN, vec![]));
    let end = HOUR + 10;
    assert_eq!(core.time(), GameTime(end + 2 * HOUR));
    // 250 * 9000 / 2048 is 1098.6.
    assert_eq!(market(&core), Some((2_048, 1_098)));
    // A load runs no tick.
    assert_eq!((core.macro_ticks(), core.market_visits()), (0, 0));

    let start = new_game(7).player().position.clone();
    let lamp = entity(&new_game(7), &id(LAMP)).position;
    let by_player = |seq, time, kind| Fact::by_player(seq, GameTime(time), kind);
    let waited = |units| PlayerFact::Waited {
        duration: GameTime(units),
    };
    let facts = [
        by_player(0, 0, waited(end)),
        by_player(1, end, PlayerFact::Moved { to: start }),
        ticked(2, 1, (2_016, 1_116)),
        by_player(3, end, PlayerFact::Moved { to: lamp }),
        by_player(4, end, PlayerFact::Took { item: id(LAMP) }),
        by_player(5, end, waited(2 * HOUR)),
        ticked(6, 2, (2_032, 1_107)),
        ticked(7, 3, (2_048, 1_098)),
    ];
    assert_eq!(core.facts(), facts);

    // And the game goes on: 250 * 9000 / 2064 is 1090.1.
    wait(&mut core, HOUR);
    assert_eq!(market(&core), Some((2_064, 1_090)));
    assert_eq!(core.facts().last(), Some(&ticked(9, 4, (2_064, 1_090))));
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_market() {
    assert_eq!(text(&market_session()), written_now(MARKET_GOLDEN));
}

/// The session that made `golden/saves/v1-narrator.jsonl`: the player asks for news at the market
/// and the narrator has a good answer after a step. After the first hour they ask again, nobody
/// answers, and the second hour passes.
fn narrator_session() -> Core {
    let mut core = Core::new_game(WITH_NARRATOR.clone(), 7).unwrap();
    let fake = FakeProvider::from_transcript(TRANSCRIPT).unwrap();
    core.set_provider(Some(Box::new(fake)));
    let to = entity(&core, &id(LAMP)).position;
    go(&mut core, &to);
    let consult = Command::ConsultNarrator { market: id(MARKET) };
    core.command(consult.clone()).unwrap();
    core.step().unwrap();
    core.pump();
    let to_the_hour = HOUR - core.time().0;
    wait(&mut core, to_the_hour);
    core.command(consult).unwrap();
    core.pump();
    wait(&mut core, HOUR);
    core
}

/// AGENTS.md, rule 7, for what a consult leaves.
#[test]
fn the_sample_save_with_a_narrator_loads_and_holds_the_session() {
    let load = Core::load(WITH_NARRATOR.clone(), NARRATOR_GOLDEN.as_bytes());
    let (mut core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(NARRATOR_GOLDEN, vec![]));
    assert_eq!(core.time(), GameTime(2 * HOUR));
    assert_eq!(market(&core), Some((5_070, 443)));

    let lamp = entity(&new_game(7), &id(LAMP)).position;
    let by_player = |seq, time, kind| Fact::by_player(seq, GameTime(time), kind);
    let waited = |units| PlayerFact::Waited {
        duration: GameTime(units),
    };
    let moved = PlayerFact::Moved { to: lamp };
    let consulted = PlayerFact::Consulted { market: id(MARKET) };
    let shift = |text: &str, percent| ShiftDemand {
        market: id(MARKET),
        percent,
        text: text.to_owned(),
    };
    let FactKind::Macro(MacroFact::NarratorShift(accepted)) = core.facts()[4].kind() else {
        panic!("{:?}", core.facts()[4]);
    };
    let of_the_narrator = shift("A crew came in, and every roof needs wire.", 20);
    assert_eq!(*accepted.shift(), of_the_narrator);
    let fallback = shift("They say wire goes faster now, by 10 percent.", 10);
    let fallback = MacroFact::FallbackShift(fallback);
    let ends = GameTime(HOUR + 36_000);
    let facts = [
        by_player(0, 0, moved.clone()),
        by_player(1, 0, consulted.clone()),
        by_player(2, 0, waited(24)),
        by_player(3, 24, moved),
        Fact::by_narrator(4, GameTime(24), accepted.clone()),
        by_player(5, 24, waited(HOUR - 24)),
        // Of the 150 made in an hour 120 are used.
        ticked(6, 1, (5_030, 447)),
        by_player(7, HOUR, consulted),
        by_player(8, HOUR, waited(HOUR)),
        Fact::by_rule(9, ends, "narrator-fallback", fallback),
        ticked(10, 2, (5_070, 443)),
    ];
    assert_eq!(core.facts(), facts);

    // And the last shift goes on: 110 are used.
    wait(&mut core, HOUR);
    assert_eq!(market(&core), Some((5_110, 440)));
}

/// As `the_session_makes_the_sample_save`. The lines were worked out from the decided rules, and
/// not taken from the core.
#[test]
fn the_session_makes_the_sample_save_with_a_narrator() {
    let core = narrator_session();
    assert_eq!(text(&core), written_now(NARRATOR_GOLDEN));
    let replayed = Core::replay(WITH_NARRATOR.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(NARRATOR_GOLDEN));
}

// -- the sample save with a suspended line (ADR 0021) ---------------------------

const DEPOT: &str = "auth:/rim/lode/slate/r0-0-0/depot";
const DEPOT_MARKET: &str = "auth:/rim/lode/slate/r0-0-0/depot/market";
const MINE: &str = "auth:/rim/lode/slate/r0-0-0/mine";
const SHUTTLE: &str = "auth:/rim/lode/slate/shuttle";
const ROUND: &str = "auth:/rim/lode/slate/round";

/// The news of the session: 20 percent less use, and then 20 percent more.
fn lines_news() -> FakeProvider {
    let part = |percent: i32| {
        format!(
            r#"{{"reply": {{"answer": "{{\"market\": \"{DEPOT_MARKET}\", \"percent\": {percent}, \"text\": \"News.\"}}"}}}}"#
        )
    };
    let parts = format!("[{},{}]", part(-20), part(20));
    FakeProvider::from_transcript(&parts).unwrap()
}

/// The session that made `golden/saves/v1-lines.jsonl`: the player buys a ticket for the shuttle,
/// whose market runs dry at the third hour, and one for the round line in its place. News of the
/// market brings the shuttle back at the fourth hour, and news on the next day takes it again.
fn lines_session() -> Core {
    let mut core = Core::new_game(WITH_LINES.clone(), 7).unwrap();
    core.set_provider(Some(Box::new(lines_news())));
    let depot = entity(&core, &id(DEPOT)).position;
    go(&mut core, &depot);
    let ticket = |line: &str| Command::BuyTicket {
        line: id(line),
        to: id(MINE),
    };
    let consult = Command::ConsultNarrator {
        market: id(DEPOT_MARKET),
    };
    core.command(ticket(SHUTTLE)).unwrap();
    wait(&mut core, 3 * HOUR);
    core.command(ticket(ROUND)).unwrap();
    core.command(consult.clone()).unwrap();
    core.pump();
    wait(&mut core, 21 * HOUR);
    core.command(consult).unwrap();
    core.pump();
    wait(&mut core, 2 * HOUR);
    core
}

/// AGENTS.md, rule 7, for what the rule `transport` leaves: at the third hour both rules of the
/// tick have a fact.
#[test]
fn the_sample_save_with_lines_loads_and_holds_the_session() {
    let load = Core::load(WITH_LINES.clone(), LINES_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(LINES_GOLDEN, vec![]));
    assert_eq!(core.time(), GameTime(26 * HOUR));
    assert_eq!(text(&core), written_now(LINES_GOLDEN));
    let rules: Vec<_> = core
        .facts()
        .iter()
        .filter_map(|fact| match (fact.cause(), fact.kind()) {
            (Cause::Rule(rule), FactKind::Macro(kind)) => {
                let lines = matches!(kind, MacroFact::Lines(_));
                Some((fact.time().0 / HOUR, rule.as_str(), lines))
            }
            _ => None,
        })
        .filter(|(hour, ..)| [3, 4, 26].contains(hour))
        .collect();
    let both = |hour| [(hour, "market", false), (hour, "transport", true)];
    assert_eq!(rules, [both(3), both(4), both(26)].concat());
    // The shuttle is suspended at the end, and the round line is not.
    let refused = |line| {
        let departures = core.departures(&id(DEPOT), 100);
        departures
            .iter()
            .all(|departure| departure.line != id(line))
    };
    assert_eq!((refused(SHUTTLE), refused(ROUND)), (true, false));
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_lines() {
    let core = lines_session();
    assert_eq!(text(&core), written_now(LINES_GOLDEN));
    let replayed = Core::replay(WITH_LINES.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(LINES_GOLDEN));
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// The number of the line of [`LINES_GOLDEN`] whose fact has this number.
fn lines_fact(seq: u64) -> usize {
    let from = format!(r#"{{"fact":{{"seq":{seq},"#);
    let found = LINES_GOLDEN
        .lines()
        .position(|line| line.starts_with(&from));
    found.unwrap() + 1
}

/// [`LINES_GOLDEN`] with the first `from` in the line of the fact `seq` replaced by `to`.
fn lines_changed(seq: u64, from: &str, to: &str) -> String {
    let at = lines_fact(seq);
    let line = LINES_GOLDEN.lines().nth(at - 1).unwrap();
    assert!(line.contains(from), "{from} is not in {line}");
    with_line(LINES_GOLDEN, at, &[&line.replacen(from, to, 1)])
}

/// Why a load into [`WITH_LINES`] refuses this save: its line and what is said of it.
fn refused_lines(save: &str) -> (usize, String) {
    match Core::load(WITH_LINES.clone(), save.as_bytes()).map(|_| ()) {
        Err(LoadError::Line { line, message }) => (line, message),
        other => panic!("{other:?}"),
    }
}

/// What a load refuses of a fact of the rule `transport` (ADR 0021).
#[test]
fn a_fact_of_the_rule_transport_that_cannot_be_there_is_named() {
    let follow = "the fact cannot follow those before it";
    let line = |seq| LINES_GOLDEN.lines().nth(lines_fact(seq) - 1).unwrap();
    let refused_at = |save: &str, seq: u64| {
        assert_eq!(refused_lines(save), (lines_fact(seq), follow.to_owned()));
    };

    // Before the fact of the market of its hour: the market then cannot come.
    let first = line(6).replace(r#""seq":6"#, r#""seq":5"#);
    let second = line(5).replace(r#""seq":5"#, r#""seq":6"#);
    let at = lines_fact(5);
    let swapped = with_line(LINES_GOLDEN, at, &[&first, &second]);
    let swapped = with_line(&swapped, at + 2, &[]);
    assert_eq!(refused_lines(&swapped), (at + 1, follow.to_owned()));

    // A second fact of the rule at one hour, which would let the line run again.
    let again = line(6)
        .replace(r#""seq":6"#, r#""seq":7"#)
        .replace("true", "false");
    let twice = with_line(LINES_GOLDEN, lines_fact(7), &[&again]);
    refused_at(&twice, 7);

    // No change: a line that runs is let run again, or one that is suspended is suspended.
    refused_at(&lines_changed(6, "true", "false"), 6);
    refused_at(&lines_changed(12, "false", "true"), 12);
    // No whole hour, before the wait, after it, and before the clock of the log.
    let times = [
        (6, 648_001),
        (6, 0),
        (6, 864_000),
        (12, 648_000),
        (12, 864_001),
    ];
    for (seq, time) in times {
        let from = if seq == 6 { 648_000 } else { 864_000 };
        let from = format!(r#""time":{from}"#);
        refused_at(
            &lines_changed(seq, &from, &format!(r#""time":{time}"#)),
            seq,
        );
    }
    // The cause is the rule of the kind.
    refused_at(&lines_changed(6, "transport", "market"), 6);

    // A list that is empty, in another order, or with a line twice.
    let one = |name: &str| format!(r#"{{"id":"auth:/rim/lode/slate/{name}","suspended":true}}"#);
    let (start, _) = line(6).split_once('[').unwrap();
    for list in [
        vec![],
        vec![one("shuttle"), one("round")],
        vec![one("shuttle"), one("shuttle")],
    ] {
        let by = format!("{start}[{}]}}}}}}", list.join(","));
        let save = with_line(LINES_GOLDEN, lines_fact(6), &[&by]);
        refused_at(&save, 6);
    }
}

#[test]
fn a_ticket_or_a_ride_of_a_suspended_line_is_refused() {
    let suspended = format!("the line {SHUTTLE} is suspended");
    // Behind the fact that suspends the shuttle, which the player holds a ticket for: a ticket
    // of it in place of that of the round line.
    let bought = lines_changed(7, ROUND, SHUTTLE);
    assert_eq!(refused_lines(&bought), (lines_fact(7), suspended.clone()));
    // And a ride with the ticket that is held.
    let ride = format!(
        r#"{{"fact":{{"seq":7,"time":648000,"cause":"player","kind":{{"boarded":{{"line":"{SHUTTLE}","vehicle":0,"to":"{MINE}","arrival":900000,"place":{{"body":"auth:/rim/lode/slate","coordinates":[1000000.0,0.0,0.0]}}}}}}}}}}"#
    );
    let ride = with_line(LINES_GOLDEN, lines_fact(7), &[&ride]);
    assert_eq!(refused_lines(&ride), (lines_fact(7), suspended));
    // The ticket of a line that runs is still in the way of another.
    let more = line_of_bought(24, 26 * HOUR, ROUND, 7, 481);
    let more = format!("{LINES_GOLDEN}{more}\n");
    let held = CommandError::TicketHeld(id(ROUND)).to_string();
    assert_eq!(
        refused_lines(&more),
        (LINES_GOLDEN.lines().count() + 1, held)
    );
}

fn line_of_bought(seq: u64, time: u64, line: &str, price: u32, balance: u64) -> String {
    format!(
        r#"{{"fact":{{"seq":{seq},"time":{time},"cause":"player","kind":{{"bought":{{"line":"{line}","to":"{MINE}","price":{price},"balance":{balance}}}}}}}}}"#
    )
}

#[test]
fn the_entity_of_a_suspended_line_has_to_be_what_the_facts_made() {
    let entity = LINES_GOLDEN.lines().nth(3).unwrap();
    assert!(entity.contains(r#""kind":"line""#), "{entity}");
    let later = entity.replace("5616000", "5400000");
    for lines in [&[][..], &[later.as_str()]] {
        let save = with_line(LINES_GOLDEN, 4, lines);
        let refused = Core::load(WITH_LINES.clone(), save.as_bytes()).map(|_| ());
        let what = "suspended lines";
        assert_eq!(refused, Err(LoadError::Facts { what }));
    }
}

const LINES_MANIFEST: &str = include_str!("fixtures/saves/v1-lines/pack/pack.toml");
const LINES_PACK: &str = include_str!("fixtures/saves/v1-lines/pack/records/lines.toml");

/// [`WITH_LINES`] with `from` in the records of its own pack replaced by `to`.
fn lines_with(name: &str, from: &str, to: &str) -> Setting {
    assert!(LINES_PACK.contains(from), "{from}");
    let records = LINES_PACK.replacen(from, to, 1);
    setting_of_packs(
        name,
        &[
            (MANIFEST, &[("world.toml", PACK)]),
            (LINES_MANIFEST, &[("lines.toml", &records)]),
        ],
    )
}

/// A market that never had stock: the tick of the first hour has no fact of the rule `market`,
/// and one of the rule `transport`.
#[test]
fn a_fact_of_the_rule_transport_can_be_the_only_one_of_its_tick() {
    let from = "stock = 3\ntarget_stock = 10\ncapacity = 6\nproduction_per_tick = 9";
    let to = "stock = 0\ntarget_stock = 10\ncapacity = 6\nproduction_per_tick = 9";
    let setting = lines_with("no-stock", from, to);
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    wait(&mut core, 2 * HOUR);
    let causes: Vec<_> = core.facts().iter().map(Fact::cause).collect();
    let transport = Cause::Rule("transport".to_owned());
    assert_eq!(causes, [&Cause::Player, &transport]);
    let (loaded, _) = Core::load(setting, &save(&core)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&loaded), text(&core));
}

/// Both lines of the setting, supplied by one market: one fact stops both, and one brings both
/// back, in the game, in a load and in a replay.
#[test]
fn two_lines_of_one_market_stop_and_run_again_in_one_fact() {
    let supplied = format!("fare = 7\nsupplied_by = \"{DEPOT_MARKET}\"");
    let setting = lines_with("both", "fare = 7", &supplied);
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    core.set_provider(Some(Box::new(lines_news())));
    let depot = entity(&core, &id(DEPOT)).position;
    go(&mut core, &depot);
    let changed = |core: &Core, suspended: bool| {
        let FactKind::Macro(kind) = core.facts().last().unwrap().kind() else {
            panic!("{:?}", core.facts().last());
        };
        let line = |it: &str| format!(r#"{{"id":"{it}","suspended":{suspended}}}"#);
        let both = format!(r#"{{"lines":[{},{}]}}"#, line(ROUND), line(SHUTTLE));
        assert_eq!(serde_json::to_string(kind).unwrap(), both);
    };
    let same = |core: &Core| {
        let (loaded, _) =
            Core::load(setting.clone(), &save(core)).unwrap_or_else(|e| panic!("{e}"));
        let replayed = Core::replay(setting.clone(), 7, core.facts()).unwrap();
        for again in [loaded, replayed] {
            assert_eq!(text(&again), text(core));
            assert_eq!(again.state_hash(), core.state_hash());
            let departures = again.departures(&id(DEPOT), 100);
            assert_eq!(departures, core.departures(&id(DEPOT), 100));
        }
    };

    wait(&mut core, 3 * HOUR);
    changed(&core, true);
    assert_eq!(core.departures(&id(DEPOT), 100), []);
    for line in [ROUND, SHUTTLE] {
        let (line, to) = (id(line), id(MINE));
        let refused = core.command(Command::BuyTicket {
            line: line.clone(),
            to,
        });
        assert_eq!(refused, Err(CommandError::LineSuspended(line)));
    }
    same(&core);

    let market = id(DEPOT_MARKET);
    core.command(Command::ConsultNarrator { market }).unwrap();
    core.pump();
    wait(&mut core, HOUR);
    changed(&core, false);
    let departures = core.departures(&id(DEPOT), 100);
    for line in [ROUND, SHUTTLE] {
        assert!(departures.iter().any(|it| it.line == id(line)), "{line}");
    }
    same(&core);
}

proptest! {
    /// As a save with a ticket, for the one with a suspended line.
    #[test]
    fn a_broken_save_with_lines_is_an_error_or_a_game(
        edits in vec((any::<prop::sample::Index>(), 0..4u8, any::<u8>()), 1..=3),
    ) {
        let load = |save: &[u8]| Core::load(WITH_LINES.clone(), save).map(|(core, _)| core);
        let mut bytes = LINES_GOLDEN.as_bytes().to_vec();
        for (at, edit, by) in edits {
            let at = at.index(bytes.len());
            let digit = b'0' + by % 10;
            match edit {
                0 => bytes[at] = by,
                1 => bytes[at] = digit,
                2 => _ = bytes.remove(at),
                _ => bytes.insert(at, digit),
            }
        }
        if let Ok(mut core) = load(&bytes) {
            let before = save(&core);
            let again = load(&before).unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(save(&again), before);
            let (line, to) = (id(SHUTTLE), id(MINE));
            _ = core.command(Command::BuyTicket { line, to });
            _ = core.command(Command::Wait { duration: GameTime(2 * HOUR) });
            let again = load(&save(&core)).unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(again.state_hash(), core.state_hash());
        }
    }
}

/// Nor can it follow the deadline of an open consult whose outcome is not in the log.
#[test]
fn a_fact_of_the_rule_transport_behind_a_passed_deadline_is_refused() {
    let from = "stock = 3\ntarget_stock = 10\ncapacity = 6\nproduction_per_tick = 9";
    let to = "stock = 0\ntarget_stock = 10\ncapacity = 6\nproduction_per_tick = 9";
    let setting = lines_with("deadline", from, to);
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let never = r#"[{"reply": "never"}]"#;
    let fake = FakeProvider::from_transcript(never).unwrap();
    core.set_provider(Some(Box::new(fake)));
    let depot = entity(&core, &id(DEPOT)).position;
    go(&mut core, &depot);
    let market = id(DEPOT_MARKET);
    core.command(Command::ConsultNarrator { market }).unwrap();
    wait(&mut core, HOUR);
    let save = text(&core);
    let lines: Vec<_> = save.lines().collect();
    let found = |what: &str| lines.iter().position(|line| line.contains(what)).unwrap();
    let (fallback, suspends) = (found("fallback_shift\":"), found("\"lines\":"));
    assert!(fallback < suspends);
    // Without the fallback, and with the numbers of the facts behind it one lower.
    let number = |line: &str| {
        line.split_once("\"seq\":")
            .unwrap()
            .1
            .split_once(',')
            .unwrap()
            .0
            .to_owned()
    };
    let seq: u64 = number(lines[suspends]).parse().unwrap();
    let lower = lines[suspends].replacen(
        &format!("\"seq\":{seq},"),
        &format!("\"seq\":{},", seq - 1),
        1,
    );
    let mut kept = lines.clone();
    kept[suspends] = &lower;
    kept.remove(fallback);
    let cut = kept.join("\n") + "\n";
    let refused = Core::load(setting, cut.as_bytes()).map(|_| ());
    // The number of that line, from 1, is its index from before the fallback went.
    let line = suspends;
    let message = "the fact cannot follow those before it".to_owned();
    assert_eq!(refused, Err(LoadError::Line { line, message }));
}

/// The state of a suspended line is the game's, and what supplies it the pack's.
#[test]
fn a_line_that_no_market_supplies_any_more_runs_again_at_the_next_tick() {
    let supplied = format!("fare = 5\nsupplied_by = \"{DEPOT_MARKET}\"");
    let setting = lines_with("unsupplied", &supplied, "fare = 5");
    let load = Core::load(setting, LINES_GOLDEN.as_bytes());
    let (mut core, _) = load.unwrap_or_else(|e| panic!("{e}"));
    wait(&mut core, HOUR);
    let FactKind::Macro(kind) = core.facts().last().unwrap().kind() else {
        panic!("{:?}", core.facts().last());
    };
    let changed = format!(r#"{{"lines":[{{"id":"{SHUTTLE}","suspended":false}}]}}"#);
    assert_eq!(serde_json::to_string(kind).unwrap(), changed);

    // Where no pack has the line, it stays as the save has it, as a market does.
    let slot = format!("id = \"{SHUTTLE}\"");
    let other = "id = \"auth:/rim/lode/slate/other\"";
    let setting = lines_with("renamed", &slot, other);
    let load = Core::load(setting, LINES_GOLDEN.as_bytes());
    let (mut core, _) = load.unwrap_or_else(|e| panic!("{e}"));
    let facts = core.facts().len();
    wait(&mut core, HOUR);
    // The record under the other ID is a line of its own, which the rule suspends: nothing is
    // said of the one that is gone.
    let made = &core.facts()[facts..];
    assert_eq!(made.len(), 2, "{made:?}");
    assert!(!format!("{:?}", made[1]).contains(SHUTTLE), "{made:?}");
    let saved = format!(r#"{{"entity":{{"id":"{SHUTTLE}","kind":"line""#);
    assert!(text(&core).contains(&saved));
}

/// A thing to use in the camp of [`WITH_USE`].
fn thing(name: &str) -> PathId {
    id(&format!("{CAMP}/{name}"))
}

/// The session that made `golden/saves/v1-use.jsonl`: a new game, two rations, a flask and a kit
/// taken, a wait of 30 days, a ration and the kit used, a sleep, and the flask used. One ration is
/// still carried.
fn use_session() -> Core {
    let mut core = Core::new_game(WITH_USE.clone(), 7).unwrap();
    let to = entity(&core, &id(LAMP)).position;
    go(&mut core, &to);
    for name in ["ration-1", "ration-2", "flask-1", "kit-1"] {
        take(&mut core, &thing(name)).unwrap();
    }
    wait(&mut core, 30 * GameTime::DAY.0);
    for name in ["ration-1", "kit-1"] {
        core.command(Command::Use { item: thing(name) }).unwrap();
    }
    let duration = GameTime(6 * HOUR);
    core.command(Command::Sleep { duration }).unwrap();
    let item = thing("flask-1");
    core.command(Command::Use { item }).unwrap();
    core
}

/// AGENTS.md, rule 7, for what a use and a sleep leave.
#[test]
fn the_sample_save_with_a_use_loads_and_holds_the_session() {
    let load = Core::load(WITH_USE.clone(), USE_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(USE_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(USE_GOLDEN));
    let (month, night) = (30 * GameTime::DAY.0, 6 * HOUR);
    assert_eq!(core.time(), GameTime(month + night));
    let c = core.condition();
    // Weakened by the month to 25, fed, healed, rested, and no longer thirsty.
    let condition = [c.health, c.ceiling, c.hunger, c.thirst, c.fatigue];
    assert_eq!(condition, [73, 98, 8, 0, 0]);
    assert_eq!(core.player().carried, BTreeSet::from([thing("ration-2")]));
    for name in ["ration-1", "flask-1", "kit-1"] {
        assert_eq!(core.entity(&thing(name)).unwrap(), None);
    }

    let lamp = entity(&new_game(7), &id(LAMP)).position;
    let by_player = |seq, time, kind| Fact::by_player(seq, GameTime(time), kind);
    let took = |name| PlayerFact::Took { item: thing(name) };
    let waited = |units| PlayerFact::Waited {
        duration: GameTime(units),
    };
    let used = |name, feeds, waters, heals| PlayerFact::Used {
        item: thing(name),
        feeds,
        waters,
        heals,
    };
    let facts = [
        by_player(0, 0, PlayerFact::Moved { to: lamp }),
        by_player(1, 0, took("ration-1")),
        by_player(2, 0, took("ration-2")),
        by_player(3, 0, took("flask-1")),
        by_player(4, 0, took("kit-1")),
        by_player(5, 0, waited(month)),
        by_player(6, month, used("ration-1", true, false, 0)),
        by_player(7, month, used("kit-1", false, false, 30)),
        by_player(8, month, waited(night)),
        by_player(9, month + night, PlayerFact::Slept),
        by_player(10, month + night, used("flask-1", false, true, 0)),
    ];
    assert_eq!(core.facts(), facts);
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_use() {
    let core = use_session();
    assert_eq!(text(&core), written_now(USE_GOLDEN));
    let replayed = Core::replay(WITH_USE.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(USE_GOLDEN));
}

// -- a throw -----------------------------------------------------------------

/// Takes steps until the item lands.
fn fly(core: &mut Core, item: &PathId) {
    let landed = Event::ItemLanded { item: item.clone() };
    for _ in 0..1_000 {
        if core.step().unwrap() == [landed.clone()] {
            return;
        }
    }
    panic!("no landing");
}

/// The game in which the player has the lamp and the coil, and stands where the lamp was.
fn with_lamp_and_coil() -> Core {
    let mut core = Core::new_game(WITH_THROW.clone(), 7).unwrap();
    let lamp = entity(&core, &id(LAMP)).position;
    fetch(&mut core, &id(LAMP));
    fetch(&mut core, &id(COIL));
    go(&mut core, &lamp);
    core
}

/// The session that made `golden/saves/v1-throw.jsonl`: a new game, the lamp and the coil
/// taken, the lamp thrown at heading 1 and 45 degrees from where it was, and the coil dropped
/// there.
fn throw_session() -> Core {
    let mut core = with_lamp_and_coil();
    core.throw(id(LAMP), 1.0, std::f64::consts::FRAC_PI_4)
        .unwrap();
    fly(&mut core, &id(LAMP));
    put(&mut core, &id(COIL)).unwrap();
    core
}

fn load_throw(save: &str) -> Result<Core, LoadError> {
    Core::load(WITH_THROW.clone(), save.as_bytes()).map(|(core, _)| core)
}

/// The number and the text of the line of [`THROW_GOLDEN`] that has this.
fn throw_line(part: &str) -> (usize, &'static str) {
    let mut lines = (1..).zip(THROW_GOLDEN.lines());
    let found = lines.find(|(_, line)| line.contains(part));
    found.unwrap_or_else(|| panic!("no line has {part}"))
}

/// AGENTS.md, rule 7, for the fact of a throw.
#[test]
fn the_sample_save_with_a_throw_loads_and_holds_the_session() {
    let load = Core::load(WITH_THROW.clone(), THROW_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(THROW_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(THROW_GOLDEN));
    assert_eq!(core.player().carried, BTreeSet::new());

    let start = entity(&new_game(7), &id(LAMP)).position;
    assert_eq!(core.player().position, start);
    assert_eq!(entity(&core, &id(COIL)).position, start);
    let lamp = entity(&core, &id(LAMP));
    let apart = [0, 1, 2].map(|k| lamp.position.coordinates[k] - start.coordinates[k]);
    let apart = apart.iter().map(|x| x * x).sum::<f64>().sqrt();
    // 10 m/s at 45 degrees under 4.4 m/s^2 is 22.5 m on flat ground.
    assert!((15.0..30.0).contains(&apart), "{apart}");

    let [.., waited, moved, threw, dropped] = core.facts() else {
        panic!("{:?}", core.facts());
    };
    let FactKind::Player(PlayerFact::Waited { duration }) = waited.kind() else {
        panic!("{waited:?}");
    };
    assert_eq!(core.time(), *duration);
    let to = start.clone();
    assert_eq!(*moved.kind(), FactKind::Player(PlayerFact::Moved { to }));
    let landing = PlayerFact::Threw {
        item: id(LAMP),
        parent: lamp.parent,
        position: lamp.position,
    };
    assert_eq!(*threw, Fact::by_player(threw.seq(), *duration, landing));
    let FactKind::Player(PlayerFact::Dropped { item, .. }) = dropped.kind() else {
        panic!("{dropped:?}");
    };
    assert_eq!(*item, id(COIL));
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_throw() {
    let core = throw_session();
    assert_eq!(text(&core), written_now(THROW_GOLDEN));
    let replayed = Core::replay(WITH_THROW.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(THROW_GOLDEN));
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// How an item flies is in no save: until it lands, it is carried.
#[test]
fn a_save_made_while_an_item_is_in_the_air_has_it_carried() {
    let mut core = with_lamp_and_coil();
    core.throw(id(LAMP), 1.0, 1.0).unwrap();
    for _ in 0..30 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    let saved = text(&core);
    assert!(!saved.contains("threw"), "{saved}");
    let again = load_throw(&saved).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&again), saved);
    assert_eq!(again.state_hash(), core.state_hash());
    let both = BTreeSet::from([id(COIL), id(LAMP)]);
    assert_eq!(again.player().carried, both);
    assert_eq!(core.player().carried, BTreeSet::from([id(COIL)]));
}

/// R3 of Issue 281: a load takes the place from the fact, and refuses a throw of what the log
/// does not have the player carrying, or to the centre of a body.
#[test]
fn a_load_refuses_a_throw_that_cannot_follow() {
    let (number, line) = throw_line(r#""threw""#);
    let changed = |from: &str, to: &str| {
        assert!(line.contains(from), "{line}");
        THROW_GOLDEN.replace(line, &line.replace(from, to))
    };
    let other = format!("{CAMP}/rope");
    let message = CommandError::NotCarried(id(&other)).to_string();
    let save = changed(LAMP, &other);
    let error = LoadError::Line {
        line: number,
        message,
    };
    assert_eq!(load_throw(&save).map(drop), Err(error));

    let (_, position) = line.split_once(r#""coordinates":"#).unwrap();
    let (position, _) = position.split_once(']').unwrap();
    let save = changed(&format!("{position}]"), "[0.0,0.0,0.0]");
    let error = LoadError::Line {
        line: number,
        message: CommandError::NoSuchPlace.to_string(),
    };
    assert_eq!(load_throw(&save).map(drop), Err(error));

    // The same throw once more, of the lamp that lies where it landed.
    let again = line.replace(r#""seq":6,"#, r#""seq":8,"#);
    assert_ne!(again, line);
    let save = format!("{THROW_GOLDEN}{again}\n");
    let error = LoadError::Line {
        line: THROW_GOLDEN.lines().count() + 1,
        message: CommandError::NotCarried(id(LAMP)).to_string(),
    };
    assert_eq!(load_throw(&save).map(drop), Err(error));
}

/// Where the item landed is where it lies, for a take: it is out of reach of the player.
#[test]
fn a_take_of_a_thrown_item_that_is_out_of_reach_is_named() {
    let last = THROW_GOLDEN.lines().count();
    let (_, dropped) = throw_line(r#""dropped""#);
    let (_, rest) = dropped.split_once(r#""seq":"#).unwrap();
    let (seq, rest) = rest.split_once(',').unwrap();
    let (time, _) = rest.split_once(r#","cause""#).unwrap();
    let seq: u64 = seq.parse().unwrap();
    let take = format!(
        r#"{{"fact":{{"seq":{},{time},"cause":"player","kind":{{"took":{{"item":"{LAMP}"}}}}}}}}"#,
        seq + 1
    );
    let save = format!("{THROW_GOLDEN}{take}\n");
    let error = LoadError::Line {
        line: last + 1,
        message: CommandError::OutOfReach(id(LAMP)).to_string(),
    };
    assert_eq!(load_throw(&save).map(drop), Err(error));
}

/// As `a_drop_where_no_place_can_be_told_is_an_error`: else the step in which it lands would
/// be refused, and with it every step after.
#[test]
fn a_throw_is_refused_where_a_drop_is() {
    let fine = PACK
        .replace("region_grid = 5", "region_grid = 100_000")
        .replace("radius = 1_500.0", "radius = 1_500.0\ngm = 1.0e7")
        .replace("/r0-3-3/", "/r0-60000-60000/");
    let setting = setting_of("fine-throw", MANIFEST, &[("world.toml", &fine)]);
    let mut core = Core::new_game(setting, 7).unwrap();
    let coil = id(&COIL.replace("/r0-3-3/", "/r0-60000-60000/"));
    fetch(&mut core, &coil);
    let before = save(&core);
    let error = CommandError::Lookup(LookupError::TooWide);
    assert_eq!(core.throw(coil.clone(), 0.0, 1.0), Err(error));
    assert_eq!(save(&core), before);
    assert_eq!(core.player().carried, BTreeSet::from([coil]));
}

// -- what loads though no new game writes it --------------------------------------------

/// The sample, but `item-1` was dropped in the hut, which is not where that place is, and
/// was taken again.
fn with_a_wrong_parent() -> String {
    let parent = |id: &str| format!(r#""parent":"{id}""#);
    let carried = sample_line(4).replace("item-2", "item-1");
    let dropped = sample_line(9).replace(&parent(BUILDING), &parent(HUT));
    assert_ne!(dropped, sample_line(9));
    let later = |line, from, to| sample_line(line).replace(from, to);
    let mut lines: Vec<_> = (1..=8).map(|k| sample_line(k).to_owned()).collect();
    lines[2] = carried.replace("hand-lamp", "wire");
    lines.push(dropped);
    lines.push(later(6, r#""seq":1"#, r#""seq":5"#));
    lines.push(later(10, r#""seq":5"#, r#""seq":6"#));
    lines.push(later(11, r#""seq":6"#, r#""seq":7"#));
    lines.join("\n") + "\n"
}

/// A new game, but the player starts in the building of the sample.
fn with_another_start() -> String {
    let place = |position: &Position| format!("{:?}", position.coordinates).replace(", ", ",");
    let core = new_game(7);
    let start = place(&core.player().position);
    let there = place(&entity(&core, &id(BUILDING)).position);
    let save = text(&core);
    assert!(save.contains(&start), "{start}");
    save.replace(&start, &there)
}

/// ADR 0006, D13: a load does not check the parent of a drop, or the game could not be saved
/// once it has the right one for the same place.
#[test]
fn a_game_with_a_wrong_parent_can_be_played_on() {
    let item = &in_locker()[0];
    let place = entity(&sample_session(), item).position;
    let mut core = loaded(with_a_wrong_parent().as_bytes());
    go(&mut core, &place);
    put(&mut core, item).unwrap();
    assert_eq!(entity(&core, item).parent, id(BUILDING));
    let again = loaded(&save(&core));
    assert_eq!(again.state_hash(), core.state_hash());
    let error = Core::replay(SAMPLE.clone(), 7, core.facts()).err();
    assert_eq!(error, Some(ReplayError::Fact { seq: 4 }));
}

// -- what does not load -------------------------------------------------------------

/// The sample with `from` replaced by `to`, wherever it is.
fn sample_with(from: &str, to: &str) -> String {
    assert!(GOLDEN.contains(from), "{from}");
    GOLDEN.replace(from, to)
}

/// The sample with line `line`, counted from 1, replaced by these lines.
fn sample_with_line(line: usize, by: &[&str]) -> String {
    with_line(GOLDEN, line, by)
}

fn with_line(save: &str, line: usize, by: &[&str]) -> String {
    let mut lines: Vec<_> = save.lines().collect();
    lines.splice(line - 1..line, by.iter().copied());
    lines.join("\n") + "\n"
}

fn sample_line(line: usize) -> &'static str {
    GOLDEN.lines().nth(line - 1).unwrap()
}

/// The sample with the first `from` in line `line` replaced by `to`.
fn sample_changed(line: usize, from: &str, to: &str) -> String {
    let old = sample_line(line);
    assert!(old.contains(from), "{from} is not in line {line}");
    sample_with_line(line, &[&old.replacen(from, to, 1)])
}

/// Checks that the save does not load because of this line, and that the message has this.
fn assert_wrong(save: impl AsRef<[u8]>, line: usize, message: &str) {
    match load(save.as_ref()).err() {
        Some(LoadError::Line {
            line: at,
            message: found,
        }) => {
            let fits = at == line && found.contains(message);
            assert!(fits, "not {line}: {message}, but {at}: {found}");
        }
        other => panic!("{other:?}, and not {line}: {message}"),
    }
}

#[test]
fn a_part_of_a_save_does_not_load() {
    for length in 0..GOLDEN.len() {
        let error = load(&GOLDEN.as_bytes()[..length]).err();
        let error = error.unwrap_or_else(|| panic!("the first {length} bytes load"));
        if !GOLDEN[..length].ends_with('\n') {
            assert_eq!(error, LoadError::Cut);
        }
    }
    for line in 1..=GOLDEN.lines().count() {
        let save = sample_with_line(line, &[]);
        assert!(load(save.as_bytes()).is_err(), "{line}");
    }
    let header = format!("{}\n", sample_line(1));
    assert_eq!(load(header.as_bytes()).err(), Some(LoadError::NoPlayer));
}

#[test]
fn a_save_of_another_format_does_not_load() {
    for format in ["0", "2", "4294967295"] {
        // Whatever else that format has in its lines.
        let save = format!("{{\"format\":{format},\"more\":[]}}\nmore\n");
        let error = LoadError::Format(format.parse().unwrap());
        assert_eq!(load(save.as_bytes()).err(), Some(error));
    }
}

#[test]
fn a_save_of_another_setting_does_not_load() {
    let save = sample_with(r#""setting":"sample""#, r#""setting":"other""#);
    let error = LoadError::Differs {
        saved: r#""other""#.to_owned(),
        here: r#""sample""#.to_owned(),
    };
    assert_eq!(load(save.as_bytes()).err(), Some(error));
}

/// The hash of a pack is that of the bytes of its files, comments included.
#[test]
fn a_changed_file_of_a_pack_is_another_content_hash() {
    let hash = |setting: &Setting| setting.content_hash("pack").unwrap().to_owned();
    let files = [("world.toml", PACK)];
    let same = setting_of("same", MANIFEST, &files);
    assert_eq!(hash(&same), hash(&SAMPLE));
    assert_eq!(SAMPLE.content_hash("gone"), None);

    // One letter of a comment.
    let comment = PACK.replacen("The world", "the world", 1);
    let manifest = format!("{MANIFEST}# A comment.\n");
    for (manifest, files) in [
        (MANIFEST, &[("world.toml", &*comment)][..]),
        (&manifest, &files),
        (MANIFEST, &[("worlds.toml", PACK)]),
        (MANIFEST, &[("world.toml", PACK), ("more.toml", "")]),
    ] {
        let setting = setting_of("changed", manifest, files);
        assert_ne!(hash(&setting), hash(&SAMPLE));
        let (_, report) = Core::load(setting, GOLDEN.as_bytes()).unwrap();
        let expected = with_added(GOLDEN, vec![content("pack")]);
        assert_eq!(report.differences, expected);
    }
    let (_, report) = Core::load(same, GOLDEN.as_bytes()).unwrap();
    assert_eq!(report.differences, with_added(GOLDEN, vec![]));
}

/// An editor checks a text before it writes it, and gets the hash that the pack will have.
#[test]
fn the_content_hash_of_a_text_in_place_of_a_file_is_that_of_the_text() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1/setting.toml");
    let hash = |text| {
        let setting = Setting::load_with_text(&path, "pack", "records/world.toml", text).unwrap();
        setting.content_hash("pack").unwrap().to_owned()
    };
    let changed = format!("{PACK}# A comment.\n");
    let written = setting_of("new-text", MANIFEST, &[("world.toml", &changed)]);
    assert_eq!(Some(&*hash(&changed)), written.content_hash("pack"));
    assert_eq!(Some(&*hash(PACK)), SAMPLE.content_hash("pack"));
}

/// The save names the packs of the game as they were loaded.
#[test]
fn a_save_reads_no_file() {
    // `setting_of` has removed the files.
    let setting = setting_of("removed", MANIFEST, &[("world.toml", PACK)]);
    assert!(!setting.directory("pack").unwrap().exists());
    let core = Core::new_game(setting, 7).unwrap();
    assert_eq!(save(&core), save(&new_game(7)));
}

#[test]
fn a_line_that_is_no_line_of_a_save_is_named() {
    for (line, text, message) in [
        (1, "", "EOF"),
        (1, "{}", "missing field `format`"),
        (1, r#"{"format":1}"#, "missing field `setting`"),
        (1, r#"{"format":"1"}"#, "invalid type"),
        (1, r#"{"format":-1}"#, "invalid value"),
        (3, "", "EOF"),
        (3, "{", "EOF"),
        (3, "nothing", "expected value"),
        (3, "{}", "expected value"),
        (3, r#"{"smell":{}}"#, "unknown variant `smell`"),
        (3, r#"{"entity":{}}"#, "missing field `id`"),
        (10, r#"{"fact":{}}"#, "missing field `seq`"),
    ] {
        assert_wrong(sample_with_line(line, &[text]), line, message);
    }
    // Two values in a line, and one in two lines.
    let twice = format!("{0}{0}", sample_line(10));
    assert_wrong(sample_with_line(10, &[&twice]), 10, "trailing");
    let (start, end) = sample_line(10).split_at(20);
    assert_wrong(sample_with_line(10, &[start, end]), 10, "EOF");
    let mut bytes = GOLDEN.as_bytes().to_vec();
    bytes[GOLDEN.find("hand-lamp").unwrap()] = 0xff;
    assert_wrong(bytes, 4, "invalid unicode");
}

/// An unknown field or kind, and a value that is no value of its field.
#[test]
fn a_wrong_value_is_named() {
    let more = r#""more":1,"#;
    let wrong = |line, from: &str, to: &str, message: &str| {
        assert_wrong(sample_changed(line, from, to), line, message);
    };
    let unknown_field = |line, after: &str| {
        let with_more = format!("{after}{more}");
        wrong(line, after, &with_more, "unknown field `more`");
    };

    unknown_field(1, "{");
    unknown_field(1, r#""packs":[{"#);
    for seed in ["07", "+7", "", "-1", "18446744073709551616"] {
        let message = format!("{seed:?} is no seed");
        wrong(1, r#""seed":"7""#, &format!(r#""seed":"{seed}""#), &message);
    }
    wrong(1, r#""seed":"7""#, r#""seed":7"#, "invalid type");
    wrong(
        1,
        r#""version":"1.0.0""#,
        r#""version":"1.0""#,
        "is not a version",
    );
    wrong(1, r#""site":1"#, r#""site":1.5"#, "invalid type");

    // The line of the player.
    unknown_field(2, r#"{"entity":{"#);
    unknown_field(2, r#""state":{"#);
    unknown_field(2, r#""position":{"#);
    wrong(
        2,
        r#""player""#,
        r#""ruler""#,
        r#"no kind of entity "ruler""#,
    );
    wrong(
        2,
        r#""kind":"player""#,
        r#""kind":"item""#,
        "unknown field `position`",
    );
    for id in ["gen:/rim/player", "auth:/rim", COIL] {
        let message = format!("{id} is no ID of a player");
        wrong(2, "auth:/rim/player", id, &message);
    }
    wrong(2, "auth:/rim/player", "rim", r#""rim" is not a path ID"#);
    wrong(2, "[", "[1.0,", "trailing");
    wrong(2, "[", "[1e999,", "out of range");
    wrong(2, "[", "[null,", "invalid type");
    wrong(2, "[", "[NaN,", "expected value");
    let centre = {
        let (start, rest) = sample_line(2).split_once('[').unwrap();
        let (_, end) = rest.split_once(']').unwrap();
        format!("{start}[0.0,-0.0,0]{end}")
    };
    assert_wrong(sample_with_line(2, &[&centre]), 2, "not all zero");
    // The centre of a body that is not there is no place either.
    let centre = centre.replace("/pebble-2", "/gone");
    assert_wrong(sample_with_line(2, &[&centre]), 2, "not all zero");

    // Those of the items.
    unknown_field(3, r#""state":{"#);
    unknown_field(3, r#""in":{"#);
    wrong(
        3,
        r#""kind":"item""#,
        r#""kind":"player""#,
        "unknown field `item_kind`",
    );
    wrong(3, r#""wire""#, r#""Wire""#, r#""Wire" is no plain name"#);
    wrong(3, r#""in":{"#, r#""on":{"#, "unknown variant `on`");
    wrong(4, r#""carried""#, r#""lost""#, "unknown variant `lost`");

    // Those of the facts.
    unknown_field(5, r#"{"fact":{"#);
    unknown_field(5, r#""moved":{"#);
    wrong(5, r#""moved""#, r#""flew""#, "unknown variant `flew`");
    wrong(
        5,
        r#""cause":"player""#,
        r#""cause":"npc""#,
        "unknown variant `npc`",
    );
    // What only the player does.
    wrong(
        5,
        r#""cause":"player""#,
        r#""cause":"narrator""#,
        "unknown variant `moved`",
    );
    wrong(10, r#""duration":"#, r#""duration":-"#, "invalid value");
}

#[test]
fn a_line_in_the_wrong_place_is_named() {
    let line = sample_line;
    let order = "not in the order of their IDs";
    assert_wrong(sample_with_line(3, &[line(4), line(3)]), 4, order);
    assert_wrong(sample_with_line(3, &[line(3); 2]), 4, order);
    assert_wrong(sample_with_line(2, &[line(2); 2]), 3, order);
    let late = sample_with_line(5, &[line(5), line(4)]);
    assert_wrong(late, 6, "an entity comes after a fact");
    let without = sample_with_line(2, &[]);
    assert_wrong(without, 4, "a fact comes before the line of the player");
}

/// ADR 0005, D13: no game has a log in another form.
#[test]
fn a_fact_that_cannot_follow_those_before_it_is_named() {
    let line = sample_line;
    let follow = "the fact cannot follow those before it";
    assert_wrong(sample_changed(5, r#""seq":0"#, r#""seq":1"#), 5, follow);
    assert_wrong(sample_changed(6, r#""seq":1"#, r#""seq":0"#), 6, follow);
    assert_wrong(sample_changed(6, r#""time":0"#, r#""time":1"#), 6, follow);

    let fact = |seq, time, kind: &str| {
        format!(r#"{{"fact":{{"seq":{seq},"time":{time},"cause":"player","kind":{kind}}}}}"#)
    };
    let waited = |seq, time| fact(seq, time, r#"{"waited":{"duration":5}}"#);
    let moved = |seq, time| {
        let (_, kind) = line(5).split_once(r#""kind":"#).unwrap();
        fact(seq, time, kind.strip_suffix("}}").unwrap())
    };
    assert_eq!(moved(0, 0), line(5));
    // From the first fact of the sample on.
    let with = |facts: &[String]| {
        let start = [line(1), line(2), line(3), line(4)].join("\n");
        format!("{start}\n{}\n", facts.join("\n"))
    };
    // These facts are good ones, and only what they lead to is not in the sample.
    let error = load(with(&[waited(0, 0), moved(1, 5), waited(2, 5)]).as_bytes()).err();
    assert_eq!(error, Some(LoadError::Facts { what: "time" }));
    // The time goes back.
    assert_wrong(with(&[waited(0, 0), moved(1, 5), waited(2, 4)]), 7, follow);
    // Two waits side by side, and two moves with a wait between them or without.
    assert_wrong(with(&[waited(0, 0), waited(1, 5)]), 6, follow);
    assert_wrong(with(&[waited(0, 0), waited(0, 0)]), 6, follow);
    assert_wrong(with(&[moved(0, 0), moved(1, 0)]), 6, follow);
    assert_wrong(with(&[moved(0, 0), moved(0, 0)]), 6, follow);
    assert_wrong(with(&[moved(0, 0), waited(1, 0), moved(2, 5)]), 7, follow);
    let late = line(10).replace("155520000", "18446744073709551615");
    let too_long = sample_with_line(10, &[line(10), &late]);
    assert_wrong(too_long, 11, "cannot count so far");

    // Taken twice, not taken, and in no line of an entity.
    assert_wrong(sample_with_line(6, &[line(6); 2]), 7, "already carries");
    assert_wrong(sample_with_line(9, &[line(9); 2]), 10, "does not carry");
    assert_wrong(sample_changed(9, "item-1", "item-3"), 9, "does not carry");
    assert_wrong(
        sample_changed(6, "item-1", "item-3"),
        6,
        "no item has the ID",
    );
}

/// Line `line` of the sample with a market, counted from 1.
fn market_line(line: usize) -> &'static str {
    MARKET_GOLDEN.lines().nth(line - 1).unwrap()
}

/// P14 of issue 32: what a load checks of the facts of a rule, from the log alone. The lines of
/// the sample from 5 on are a wait, a move, the tick of hour 1, a move, a take, a wait, and the
/// ticks of hours 2 and 3.
#[test]
fn a_fact_of_a_rule_that_cannot_be_there_is_named() {
    let line = market_line;
    let follow = "the fact cannot follow those before it";
    let changed = |at: usize, from: &str, to: &str| {
        assert!(line(at).contains(from), "{from} is not in line {at}");
        with_line(MARKET_GOLDEN, at, &[&line(at).replacen(from, to, 1)])
    };
    let hour = |hour: u64| format!(r#""time":{}"#, hour * HOUR);
    // The whole sample loads also where no pack has a market, so nothing here is compared with
    // the packs.
    loaded(MARKET_GOLDEN.as_bytes());

    for (seq, other) in [(6, 5), (6, 7), (7, 6)] {
        let [from, to] = [seq, other].map(|seq| format!(r#""seq":{seq}"#));
        assert_wrong(changed(seq + 5, &from, &to), seq + 5, follow);
    }
    // No whole hour, though in the wait.
    for off in [1, 11] {
        let [from, to] = [216_000, 216_000 + off].map(|time| format!(r#""time":{time}"#));
        assert_wrong(changed(7, &from, &to), 7, follow);
    }
    assert_wrong(changed(11, &hour(2), r#""time":432001"#), 11, follow);
    // Before the wait and after it.
    assert_wrong(changed(7, &hour(1), &hour(0)), 7, follow);
    assert_wrong(changed(7, &hour(1), &hour(2)), 7, follow);
    assert_wrong(changed(11, &hour(2), &hour(1)), 11, follow);
    assert_wrong(changed(12, &hour(3), &hour(4)), 12, follow);
    // Not later than the one before it.
    assert_wrong(changed(12, &hour(3), &hour(2)), 12, follow);

    // With no wait before it, at the start and after something else of the player.
    let first = line(7).replace(r#""seq":2"#, r#""seq":0"#);
    assert_wrong(with_line(MARKET_GOLDEN, 5, &[&first]), 5, follow);
    let taken = line(9).replace(r#""seq":4"#, r#""seq":2"#);
    let late = line(7).replace(r#""seq":2"#, r#""seq":3"#);
    assert_wrong(with_line(MARKET_GOLDEN, 7, &[&taken, &late]), 8, follow);
    // A move is there only if a step reached the hour, which is then the last one of the wait.
    let moved = |seq, time: u64| {
        let from = format!(r#""seq":1,"time":{}"#, HOUR + 10);
        line(6).replace(&from, &format!(r#""seq":{seq},"time":{time}"#))
    };
    let end = 3 * HOUR + 10;
    let [second, third] = [(11, 6), (12, 7)].map(|(at, seq)| {
        let from = format!(r#""seq":{seq}"#);
        line(at).replace(&from, &format!(r#""seq":{}"#, seq + 1))
    });
    assert_wrong(
        with_line(MARKET_GOLDEN, 11, &[&moved(6, end), &second]),
        12,
        follow,
    );
    assert_wrong(
        with_line(MARKET_GOLDEN, 12, &[&moved(7, end), &third]),
        13,
        follow,
    );
    // An hour that has ticked does not tick again behind a short wait and a move.
    let again = [
        line(5).replace("216010", "216000"),
        line(7).replace(r#""seq":2"#, r#""seq":1"#),
        line(10)
            .replace(r#""seq":5,"time":216010"#, r#""seq":2,"time":216000"#)
            .replace("432000", "10"),
        moved(3, HOUR + 10),
        line(11)
            .replace(r#""seq":6"#, r#""seq":4"#)
            .replace(&hour(2), &hour(1)),
    ];
    let again = again.each_ref().map(String::as_str);
    assert_wrong(with_line(MARKET_GOLDEN, 5, &again), 9, follow);
    // It is there for the last whole hour of the wait only, however long ago that is: here the
    // first wait ends 50 minutes after it.
    let far = MARKET_GOLDEN
        .replace("216010", "396000")
        .replace("648010", "828000");
    loaded(far.as_bytes());

    // A list that is empty, in another order, with a market twice, or with one as it was.
    let one = |id: &str| format!(r#"{{"id":"{id}","stock":1,"price":1}}"#);
    let of = |list: &[String]| {
        let (start, _) = line(7).split_once('[').unwrap();
        let fact = format!("{start}[{}]}}}}}}", list.join(","));
        with_line(MARKET_GOLDEN, 7, &[&fact])
    };
    let before = MARKET.replace("market", "a-market");
    assert_wrong(of(&[]), 7, follow);
    assert_wrong(of(&[one(MARKET), one(&before)]), 7, follow);
    assert_wrong(of(&[one(MARKET), one(MARKET)]), 7, follow);
    let same = line(11).replace(
        r#""stock":2032,"price":1107"#,
        r#""stock":2016,"price":1116"#,
    );
    assert_wrong(with_line(MARKET_GOLDEN, 11, &[&same]), 11, follow);
    // In order it is a good fact, and only the entity lines have no such market.
    let error = |save: String| load(save.as_bytes()).err();
    let markets = Some(LoadError::Facts { what: "markets" });
    assert_eq!(error(of(&[one(&before), one(MARKET)])), markets);

    // The entity lines have what the facts lead to.
    assert_eq!(error(changed(3, "2048", "2047")), markets);
    assert_eq!(error(changed(3, "1098", "1099")), markets);
    assert_eq!(error(changed(3, "/market", "/market-2")), markets);
    assert_eq!(error(with_line(MARKET_GOLDEN, 3, &[])), markets);
}

/// P13 of issue 32.
#[test]
fn a_wrong_value_of_a_market_or_a_rule_is_named() {
    let wrong = |at: usize, from: &str, to: &str, message: &str| {
        let line = market_line(at);
        assert!(line.contains(from), "{from} is not in line {at}");
        let save = with_line(MARKET_GOLDEN, at, &[&line.replacen(from, to, 1)]);
        assert_wrong(save, at, message);
    };
    let rule = r#""cause":{"rule":"market"}"#;
    let player = r#""cause":"player""#;
    // The cause and the kind go together.
    wrong(7, rule, player, "unknown variant `markets`");
    wrong(5, player, rule, "unknown variant `waited`");
    wrong(
        7,
        rule,
        r#""cause":{"rule":"trade"}"#,
        "the fact cannot follow those before it",
    );
    wrong(7, rule, r#""cause":"rule""#, "invalid type");
    wrong(
        7,
        rule,
        r#""cause":{"npc":"market"}"#,
        "unknown variant `npc`",
    );
    wrong(
        7,
        rule,
        r#""cause":"narrator""#,
        "unknown variant `markets`",
    );
    for (at, after) in [(3, r#""state":{"#), (7, "[{"), (7, r#"{"fact":{"#)] {
        let more = format!(r#"{after}"more":1,"#);
        wrong(at, after, &more, "unknown field `more`");
    }
    for at in [3, 7] {
        for (number, message) in [
            ("4294967296", "invalid value"),
            ("-1", "invalid value"),
            ("1.5", "invalid type"),
            ("null", "invalid type"),
        ] {
            wrong(
                at,
                r#""stock":"#,
                &format!(r#""stock":{number},"was":"#),
                message,
            );
            wrong(
                at,
                r#""price":"#,
                &format!(r#""price":{number},"was":"#),
                message,
            );
        }
    }
    wrong(7, r#""id":"auth:"#, r#""id":"pack:"#, "is not a path ID");
}

/// The header and the entities of the sample with a log of these kinds of facts, all at the
/// start of the time.
fn sample_with_log(kinds: &[String]) -> String {
    let start = (1..=4).map(|k| sample_line(k).to_owned());
    let facts = kinds.iter().enumerate().map(|(seq, kind)| {
        format!(r#"{{"fact":{{"seq":{seq},"time":0,"cause":"player","kind":{kind}}}}}"#)
    });
    start.chain(facts).map(|line| line + "\n").collect()
}

/// Checks that all these facts can follow each other. Then the load gets as far as the time,
/// which is not that of the sample.
fn assert_good_log(kinds: &[String]) {
    let error = load(sample_with_log(kinds).as_bytes()).err();
    assert_eq!(error, Some(LoadError::Facts { what: "time" }), "{kinds:?}");
}

fn place_at(body: &str, x: f64) -> String {
    format!(r#"{{"body":"{body}","coordinates":[{x:?},0.0,0.0]}}"#)
}

fn moved_to(place: &str) -> String {
    format!(r#"{{"moved":{{"to":{place}}}}}"#)
}

/// Item 1 or 2 of the sample.
fn took(item: usize) -> String {
    let item = &in_locker()[item - 1];
    format!(r#"{{"took":{{"item":"{item}"}}}}"#)
}

fn dropped_at(item: usize, place: &str) -> String {
    let item = &in_locker()[item - 1];
    format!(r#"{{"dropped":{{"item":"{item}","parent":"{BUILDING}","position":{place}}}}}"#)
}

/// ADR 0006, D13: the log says where the player is from the first move or drop on.
#[test]
fn a_drop_where_the_player_is_not_is_named() {
    let [here, there] = [1_000.0, 1_001.0].map(|x| place_at(MOON, x));
    let other_moon = place_at(OTHER_MOON, 1_000.0);
    let moved = [took(1), took(2), moved_to(&here)];
    let dropped = [took(1), took(2), dropped_at(1, &here)];
    let moved_on = [&dropped[..], &[moved_to(&there)]].concat();
    for (log, good, bad) in [
        (&moved[..], &here, [&there, &other_moon]),
        (&dropped, &here, [&there, &other_moon]),
        (&moved_on, &there, [&here, &other_moon]),
    ] {
        let with = |place| [log, &[dropped_at(2, place)]].concat();
        assert_good_log(&with(good));
        for place in bad {
            let save = sample_with_log(&with(place));
            let line = 5 + log.len();
            assert_wrong(save, line, "the fact cannot follow those before it");
        }
    }
}

#[test]
fn a_move_to_the_centre_of_a_body_or_a_drop_there_is_named() {
    let centre = place_at(MOON, 0.0);
    let away = moved_to(&place_at(MOON, 1_000.0));
    let not_a_place = "three finite coordinates that are not all zero";
    let moved = [moved_to(&centre), took(1), away];
    assert_wrong(sample_with_log(&moved), 5, not_a_place);
    let dropped = [took(1), dropped_at(1, &centre)];
    assert_wrong(sample_with_log(&dropped), 6, not_a_place);
}

#[test]
fn a_take_of_a_dropped_item_that_is_out_of_reach_is_named() {
    let dropped = [took(1), dropped_at(1, &place_at(MOON, 1_000.0))];
    let from = |body, x| {
        let log = [moved_to(&place_at(body, x)), took(1)];
        [&dropped[..], &log].concat()
    };
    assert_good_log(&[&dropped[..], &[took(1)]].concat());
    assert_good_log(&from(MOON, 1_003.0));
    for far in [from(MOON, 1_003.1), from(OTHER_MOON, 1_000.0)] {
        assert_wrong(sample_with_log(&far), 8, "is more than 3 m away");
    }
}

/// With no move in the log, the player is where they were at the start.
#[test]
fn a_drop_before_any_move_is_where_the_player_is() {
    let (_, place) = sample_line(2).split_once(r#""position":"#).unwrap();
    let here = place.strip_suffix("}}}").unwrap();
    let waited = r#"{"waited":{"duration":155520000}}"#;
    let error = |place: &str| {
        let log = [took(1), dropped_at(1, place), waited.to_owned()];
        load(sample_with_log(&log).as_bytes()).err()
    };
    // The next thing that is wrong: in the sample the item is not there.
    assert_eq!(error(here), Some(LoadError::Facts { what: "items" }));
    let what = "place of the player";
    let elsewhere = place_at(MOON, 1_000.0);
    assert_eq!(error(&elsewhere), Some(LoadError::Facts { what }));
}

/// AGENTS.md, rule 8: what a save holds is what its facts lead to.
#[test]
fn a_state_that_the_facts_do_not_lead_to_does_not_load() {
    let untouched = sample_line(4).replace("item-2", "item-3");
    let before_the_wait: String = (1..=9).map(|k| format!("{}\n", sample_line(k))).collect();
    let cases = [
        (sample_changed(1, "155520000", "155520001"), "time"),
        (before_the_wait, "time"),
        (sample_with_line(11, &[]), "place of the player"),
        (sample_changed(2, "[", "[1"), "place of the player"),
        (sample_changed(3, "[-", "[-1"), "items"),
        (sample_changed(3, r#"house-4","#, r#"house-5","#), "items"),
        (sample_with_line(4, &[sample_line(4), &untouched]), "items"),
    ];
    for (k, (save, what)) in cases.into_iter().enumerate() {
        let error = load(save.as_bytes()).err();
        assert_eq!(error, Some(LoadError::Facts { what }), "case {k}");
    }
}

/// A save can come from anyone (`docs/adr/0006-save-format.md`, Limits).
#[test]
fn a_save_that_is_too_long_or_too_deep_is_refused() {
    let error = load(&vec![0; MOST_BYTES + 1]).err();
    assert_eq!(error, Some(LoadError::TooLong));

    let padded = |length| {
        let last = sample_line(11);
        let line = format!("{last}{}", " ".repeat(length - last.len()));
        sample_with_line(11, &[&line])
    };
    loaded(padded(MOST_LINE).as_bytes());
    assert_wrong(padded(MOST_LINE + 1), 11, "has more than 1048576 bytes");

    for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
        let count = MOST_LINE / 8;
        let deep = format!("{}0{}", open.repeat(count), close.repeat(count));
        let of_item = r#"{"entity":{"kind":"item","id":"#;
        let fact = r#"{"fact":{"seq":0,"time":0,"cause":"player","kind":"#;
        for (line, text) in [
            (1, deep.clone()),
            (1, format!(r#"{{"format":1,"a":{deep}}}"#)),
            (1, format!(r#"{{"format":{deep}}}"#)),
            (3, deep.clone()),
            (3, format!(r#"{of_item}"gen:/a","state":{deep}}}}}"#)),
            (3, format!(r#"{of_item}{deep},"state":0}}}}"#)),
            (5, format!("{fact}{deep}}}}}")),
        ] {
            assert_wrong(sample_with_line(line, &[&text]), line, " at column ");
        }
    }
}

/// What a person reads of a load error. It has at most 1,100 bytes: 1,024 of the text of the
/// save, and the words around that.
fn shown_within_bound(error: &LoadError) -> String {
    let shown = error.to_string();
    assert!(shown.len() <= 1100, "{} bytes", shown.len());
    shown
}

#[test]
fn a_wrong_id_of_a_mebibyte_is_shown_up_to_a_bound() {
    let long = "x".repeat(MOST_LINE - 1000);
    let error = load(sample_changed(2, "auth:/rim/player", &long).as_bytes()).err();
    let shown = shown_within_bound(&error.unwrap());
    assert!(shown.starts_with("line 2: \"xxx"), "{shown}");
    assert!(shown.ends_with("xxx... [cut]"), "{shown}");
}

#[test]
fn a_header_that_differs_is_shown_up_to_a_bound() {
    let long = format!("\"{}\"", "x".repeat(MOST_LINE - 1000));
    let error = load(sample_changed(1, r#""sample""#, &long).as_bytes()).err();
    let shown = shown_within_bound(&error.unwrap());
    let end = r#"xxx... [cut], and here it is "sample""#;
    assert!(shown.ends_with(end), "{shown}");
}

/// Why a line has a limit too: ADR 0006, Limits.
#[test]
fn a_message_can_have_six_times_the_bytes_of_its_line() {
    let long = "\u{7f}".repeat(MOST_LINE - 1000);
    let error = load(sample_changed(1, r#""7""#, &format!("\"{long}\"")).as_bytes()).err();
    let error = error.unwrap();
    let LoadError::Line { message, .. } = &error else {
        panic!("another error");
    };
    assert!(message.len() > 6 * long.len());
    shown_within_bound(&error);
}

#[test]
fn a_load_or_save_error_says_what_is_wrong() {
    let differs = LoadError::Differs {
        saved: "a\u{1b}".into(),
        here: "b\u{7}".into(),
    };
    let line = LoadError::Line {
        line: 3,
        message: "a\nb".into(),
    };
    let shown = [
        LoadError::TooLong.to_string(),
        LoadError::Cut.to_string(),
        LoadError::Format(2).to_string(),
        differs.to_string(),
        line.to_string(),
        LoadError::NoPlayer.to_string(),
        LoadError::Facts { what: "items" }.to_string(),
        LoadError::Generate(no_id()).to_string(),
        SaveError::NonFinite.to_string(),
        SaveError::TooLong.to_string(),
    ];
    let expected = [
        "the save has more than 256 MiB",
        "the save does not end with the end of a line",
        "the save has format 2, and only 1 is read",
        r"the save has the setting a\u{1b}, and here it is b\u{7}",
        r"line 3: a\nb",
        "the save has no line of the player",
        "the facts of the save do not lead to the items in it",
        "\"\" is not a path ID",
        "a coordinate is NaN or infinite",
        "the save would be too long to load",
    ];
    assert_eq!(shown, expected);
}

// -- a changed world ------------------------------------------------------------------

/// An error of a generator.
fn no_id() -> GenerateError {
    "".parse::<PathId>().unwrap_err().into()
}

/// The records of a pack without these, each given by its type and ID.
fn without(records: &str, gone: &[(&str, &str)]) -> String {
    let mut text = format!("\n{records}");
    for (record_type, id) in gone {
        let start = text.find(&format!("\n[[{record_type}]]\nid = \"{id}\"\n"));
        let start = start.unwrap_or_else(|| panic!("no {record_type} {id}"));
        let end = text[start + 1..].find("\n[[").unwrap();
        text.replace_range(start..start + 1 + end, "");
    }
    text
}

/// Everything that the pack of the sample has on `pebble`.
const ON_PEBBLE: [(&str, &str); 5] = [
    ("body", MOON),
    ("site", CAMP),
    ("building", HUT),
    ("item", COIL),
    ("item", LAMP),
];

/// The pack of the sample without `pebble`. The player would start on the other moon.
fn without_pebble() -> String {
    let start = |moon| format!("\nbody = \"{moon}\"");
    without(PACK, &ON_PEBBLE).replace(&start(MOON), &start(OTHER_MOON))
}

/// The pack of the sample, but `pebble` or `pebble-2` has no regions.
fn without_regions(moon: &str) -> String {
    let at = PACK.find(&format!("id = \"{moon}\"\n")).unwrap();
    let (before, after) = PACK.split_at(at);
    let text = before.to_owned() + &after.replacen("region_grid = 5\n", "", 1);
    if moon == OTHER_MOON {
        return text;
    }
    // A site has to be in a region.
    let start = |moon| format!("\nbody = \"{moon}\"");
    without(&text, &ON_PEBBLE[1..]).replace(&start(MOON), &start(OTHER_MOON))
}

/// The standard `site` generator, whose buildings `change` changes, as version 2.
struct Changed<F>(F);

impl<F: Fn(Vec<Building>) -> Result<Vec<Building>, GenerateError>> Generator for Changed<F> {
    fn name(&self) -> &'static str {
        "site"
    }

    fn version(&self) -> u32 {
        2
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        match GeneratorSet::standard().generate(world_seed, parent, params)? {
            Content::Site(buildings) => Ok(Content::Site(self.0(buildings)?)),
            other => panic!("{other:?}"),
        }
    }
}

fn with_site(
    change: impl Fn(Vec<Building>) -> Result<Vec<Building>, GenerateError> + 'static,
) -> GeneratorSet {
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(Changed(change)));
    set
}

/// No site has a `house-4`.
fn without_house_4() -> GeneratorSet {
    with_site(|mut buildings| {
        buildings.retain(|building| building.id.slot() != "house-4");
        Ok(buildings)
    })
}

/// What a load says of [`Changed`].
fn site_2() -> Difference {
    Difference::Generator {
        name: "site".to_owned(),
        saved: Some(1),
        here: Some(2),
    }
}

fn content(pack: &str) -> Difference {
    Difference::PackContent {
        id: pack.to_owned(),
        version: "1.0.0".parse().unwrap(),
    }
}

/// `here` is where an item is that was dropped in `saved`.
fn item_parent(item: &PathId, saved: &str, here: Option<&str>) -> Difference {
    Difference::ItemParent {
        item: item.clone(),
        saved: id(saved),
        here: here.map(id),
    }
}

/// What is stored of a game: every line of its save but the header.
fn stored(save: &str) -> &str {
    save.split_once('\n').unwrap().1
}

/// The game of a save in another world, and what the load reports. The load changes nothing
/// that is stored, so it writes no fact (AGENTS.md, rule 8).
fn load_changed(
    setting: &Setting,
    generators: GeneratorSet,
    save: &str,
) -> (Core, Vec<Difference>) {
    let (core, report) = Core::load_with(setting.clone(), generators, save.as_bytes())
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(stored(&text(&core)), stored(save));
    (core, report.differences)
}

/// The header of the sample with one thing changed.
#[test]
fn other_generators_or_packs_are_in_the_report() {
    let packs = GOLDEN.find(r#""packs":["#).unwrap() + r#""packs":["#.len();
    let pack = &GOLDEN[packs..GOLDEN.find("]}").unwrap()];
    let generator = |name: &str, saved, here| Difference::Generator {
        name: name.to_owned(),
        saved,
        here,
    };
    let version = |text: &str| text.parse().unwrap();
    let added = Difference::PackAdded {
        id: "pack".to_owned(),
        version: version("1.0.0"),
    };
    let missing = Difference::PackMissing {
        id: "other".to_owned(),
        version: version("1.0.0"),
    };
    let changed = Difference::PackVersion {
        id: "pack".to_owned(),
        saved: version("1.0.1"),
        here: version("1.0.0"),
    };
    let all: String = ["region", "resident", "site", "terrain"]
        .map(|name| format!("\"{name}\":1"))
        .join(",");
    let none = ["region", "resident", "site", "terrain"].map(|n| generator(n, None, Some(1)));
    for (from, to, expected) in [
        (
            r#""site":1"#,
            r#""site":2"#,
            vec![generator("site", Some(2), Some(1))],
        ),
        (r#""site":1,"#, "", vec![generator("site", None, Some(1))]),
        (
            r#""site":1,"#,
            r#""site":1,"smell":1,"#,
            vec![generator("smell", Some(1), None)],
        ),
        (&all, "", none.to_vec()),
        (
            r#""id":"pack""#,
            r#""id":"other""#,
            vec![missing, added.clone()],
        ),
        (
            r#""version":"1.0.0""#,
            r#""version":"1.0.1""#,
            vec![changed],
        ),
        (r#""hash":""#, r#""hash":"0"#, vec![content("pack")]),
        (pack, "", vec![added]),
    ] {
        let save = sample_with(from, to);
        let (core, found) = load_changed(&SAMPLE, GeneratorSet::standard(), &save);
        assert_eq!(found, with_added(GOLDEN, expected), "{from} {to}");
        assert_eq!(core.state_hash(), loaded(GOLDEN.as_bytes()).state_hash());
        // The next save is of this world.
        assert_eq!(text(&core), written_now(GOLDEN));
    }
}

#[test]
fn a_header_with_one_pack_twice_is_named() {
    let packs = GOLDEN.find(r#""packs":["#).unwrap() + r#""packs":["#.len();
    let pack = &GOLDEN[packs..GOLDEN.find("]}").unwrap()];
    let changed = pack.replace("1.0.0", "2.0.0");
    let other = pack.replace(r#""id":"pack""#, r#""id":"other""#);
    for twice in [
        format!("{pack},{pack}"),
        format!("{pack},{changed}"),
        format!("{pack},{other},{pack}"),
    ] {
        assert_wrong(sample_with(pack, &twice), 1, "the pack pack is there twice");
    }
}

/// W1 to W3 and W6 of ADR 0006, all at once, with real packs.
#[test]
fn a_report_has_each_difference_in_a_fixed_order() {
    let manifest = |id: &str, version: &str| format!("id = '{id}'\nversion = '{version}'");
    let edited = manifest("edited", "1.0.0") + "# A comment.";
    let [gone, older, before, left, right, newer, new_b, new_a] = [
        manifest("gone", "0.3.0"),
        manifest("older", "1.9.0"),
        manifest("edited", "1.0.0"),
        manifest("left", "1.0.0"),
        manifest("right", "1.0.0"),
        manifest("older", "1.10.0"),
        manifest("new-b", "1.0.0"),
        manifest("new-a", "1.0.0"),
    ];
    let records = [("world.toml", PACK)];
    let old = setting_of_packs(
        "order-old",
        &[
            (&right, &[]),
            (MANIFEST, &records),
            (&gone, &[]),
            (&older, &[]),
            (&before, &[]),
            (&left, &[]),
        ],
    );
    let changed = without(PACK, &[("body", OTHER_MOON)]).replace(PLAYER, "auth:/rim/pilot");
    let records = [("world.toml", &*changed)];
    let new = setting_of_packs(
        "order-new",
        &[
            (&new_b, &[]),
            (&left, &[]),
            (&edited, &[]),
            (MANIFEST, &records),
            (&newer, &[]),
            (&new_a, &[]),
            (&right, &[]),
        ],
    );
    let mut core = Core::new_game(old, 7).unwrap();
    let items = in_locker();
    for item in &items {
        fetch(&mut core, item);
    }
    let house = entity(&core, &id(BUILDING)).position;
    go(&mut core, &house);
    for item in &items {
        put(&mut core, item).unwrap();
    }
    go(&mut core, &elsewhere());
    let save = text(&core).replace(r#""site":1,"#, r#""site":1,"smell":3,"#);

    let version = |text: &str| text.parse().unwrap();
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let added = |id: &str| Difference::PackAdded {
        id: id.to_owned(),
        version: version("1.0.0"),
    };
    let site = BUILDING.strip_suffix("/house-4").unwrap();
    let expected = [
        site_2(),
        Difference::Generator {
            name: "smell".to_owned(),
            saved: Some(3),
            here: None,
        },
        content("pack"),
        Difference::PackMissing {
            id: "gone".to_owned(),
            version: version("0.3.0"),
        },
        Difference::PackVersion {
            id: "older".to_owned(),
            saved: version("1.9.0"),
            here: version("1.10.0"),
        },
        content("edited"),
        added("new-b"),
        added("new-a"),
        Difference::PackOrder {
            saved: names(&["right", "pack", "older", "edited", "left"]),
            here: names(&["left", "edited", "pack", "older", "right"]),
        },
        Difference::Player {
            saved: id(PLAYER),
            here: Some(id("auth:/rim/pilot")),
        },
        Difference::PlayerBody {
            body: id(OTHER_MOON),
        },
        item_parent(&items[0], BUILDING, Some(site)),
        item_parent(&items[1], BUILDING, Some(site)),
    ];
    let (_, found) = load_changed(&new, without_house_4(), &save);
    assert_eq!(found, expected);
}

/// W2 and W7 of ADR 0006: the item stays, and the queries give the nearest step that is left.
#[test]
fn an_item_whose_building_is_gone_is_in_what_is_left_around_it() {
    let mut session = new_game(7);
    fetch(&mut session, &id(COIL));
    let hut = entity(&session, &id(HUT)).position;
    go(&mut session, &hut);
    put(&mut session, &id(COIL)).unwrap();
    let in_hut = text(&session);
    let in_house = GOLDEN.to_owned();

    let no_sites = ["settlement = 0.2", "ruin = 0.4", "cave = 0.3", "wild = 0.1"];
    let no_sites = no_sites.iter().fold(PACK.to_owned(), |text, chance| {
        assert!(text.contains(chance));
        let (name, _) = chance.split_once(" =").unwrap();
        text.replace(&format!("params.{chance}"), &format!("params.{name} = 0.0"))
    });
    let site_1 = format!("auth:/{}/r5-0-2/site-1", id(MOON).path());
    let authored = format!(
        "{PACK}\n[[site]]\nid = '{site_1}'\nname = 'New camp'\nkind = 'ruin'\nposition = [0.5, 0.5]\n"
    );
    let small = PACK
        .replace("region_grid = 5", "region_grid = 2")
        .replace("/r0-3-3/", "/r0-1-1/");
    let hut_gone = [("building", HUT), ("item", COIL)];
    let a_hut_to_carry = format!(
        "{}\n[[item]]\nid = '{HUT}'\nkind = 'wire'\nposition = [3.0, -2.0]\n",
        without(PACK, &hut_gone)
    );

    let site = BUILDING.strip_suffix("/house-4").unwrap();
    let region = site.strip_suffix("/site-1").unwrap();
    let region_of_camp = format!("gen:/{}/r0-3-3", id(MOON).path());
    let wire = in_locker()[0].clone();
    // The generated site of a slot is there again when the authored one is gone.
    let camp_again = id(&format!("gen:/{}", id(CAMP).path()));
    let no_camp = setting_of(
        "gone-camp",
        MANIFEST,
        &[("world.toml", &without(PACK, &ON_PEBBLE[1..]))],
    );
    let game = Core::new_game(no_camp, 7).unwrap();
    assert!(game.entity(&camp_again).unwrap().is_some());

    let standard = GeneratorSet::standard;
    for (name, records, set, save, item, saved, here) in [
        (
            "house",
            PACK.to_owned(),
            without_house_4(),
            &in_house,
            &wire,
            BUILDING,
            Some(site),
        ),
        (
            "site",
            no_sites,
            standard(),
            &in_house,
            &wire,
            BUILDING,
            Some(region),
        ),
        (
            "authored",
            authored,
            standard(),
            &in_house,
            &wire,
            BUILDING,
            Some(region),
        ),
        (
            "region",
            small,
            standard(),
            &in_house,
            &wire,
            BUILDING,
            Some(MOON),
        ),
        (
            "grid",
            without_regions(MOON),
            standard(),
            &in_house,
            &wire,
            BUILDING,
            Some(MOON),
        ),
        (
            "body",
            without_pebble(),
            standard(),
            &in_house,
            &wire,
            BUILDING,
            None,
        ),
        (
            "hut",
            without(PACK, &hut_gone),
            standard(),
            &in_hut,
            &id(COIL),
            HUT,
            Some(CAMP),
        ),
        (
            "item",
            a_hut_to_carry,
            standard(),
            &in_hut,
            &id(COIL),
            HUT,
            Some(CAMP),
        ),
        (
            "camp",
            without(PACK, &ON_PEBBLE[1..]),
            standard(),
            &in_hut,
            &id(COIL),
            HUT,
            Some(&region_of_camp),
        ),
    ] {
        let old = loaded(save.as_bytes());
        let mut expected = Vec::new();
        if name == "house" {
            expected.push(site_2());
        }
        if records != PACK {
            expected.push(content("pack"));
        }
        expected.push(item_parent(item, saved, here));
        // The header of the other save names every generator: this run wrote it.
        if *save == GOLDEN {
            expected = with_added(GOLDEN, expected);
        }
        let setting = setting_of(
            &format!("gone-{name}"),
            MANIFEST,
            &[("world.toml", &records)],
        );
        let (mut core, found) = load_changed(&setting, set, save);
        // The facts are among the lines that `load_changed` compares: the last drop there
        // still names the parent of the save.
        assert_eq!(found, expected, "{name}");
        assert_eq!(core.state_hash(), old.state_hash(), "{name}");

        let mut there = entity(&old, item);
        assert_eq!(there.parent, id(saved));
        let in_it = |core: &Core, parent: &str| {
            let inside = core.contents(&id(parent)).unwrap();
            assert!(inside.is_sorted_by_key(|e| &e.id));
            inside.into_iter().find(|e| e.id == *item)
        };
        assert_eq!(in_it(&core, saved), None, "{name}");
        let Some(here) = here else {
            assert_eq!(core.entity(item), Ok(None));
            for parent in [site, region, MOON] {
                assert_eq!(in_it(&core, parent), None);
            }
            assert_eq!(
                take(&mut core, item),
                Err(CommandError::NoSuchItem(item.clone()))
            );
            continue;
        };
        there.parent = id(here);
        assert_eq!(entity(&core, item), there, "{name}");
        assert_eq!(in_it(&core, here), Some(there.clone()), "{name}");
        if core.region(&there.position).is_some() {
            go(&mut core, &there.position);
            assert!(core.nearby(1.0).unwrap().contains(&there), "{name}");
            take(&mut core, item).unwrap();
        }
    }
}

/// The game of a save in which the player is on `pebble-2` with `item-1`, and `item-2` lies
/// beside them.
fn session_on_the_other_moon() -> Core {
    let mut core = new_game(7);
    let [first, second] = in_locker();
    fetch(&mut core, &first);
    fetch(&mut core, &second);
    go(&mut core, &elsewhere());
    put(&mut core, &second).unwrap();
    core
}

/// The two ways in which the world has no regions under that player: `pebble-2` is gone, or
/// has no regions. The setting, the report of a load, and whether an item can lie there.
fn worlds_without_regions(name: &str) -> [(Setting, Vec<Difference>, bool); 2] {
    let [_, second] = in_locker();
    let parent = entity(&session_on_the_other_moon(), &second).parent;
    [
        (without(PACK, &[("body", OTHER_MOON)]), None),
        (without_regions(OTHER_MOON), Some(OTHER_MOON)),
    ]
    .map(|(records, here)| {
        // For a live step.
        let moon = format!("id = \"{MOON}\"\n");
        let records = records.replacen(&moon, &format!("{moon}gm = 1.0e7\n"), 1);
        let name = format!("{name}-{}", here.is_some());
        let setting = setting_of(&name, MANIFEST, &[("world.toml", &records)]);
        let report = vec![
            content("pack"),
            Difference::PlayerBody {
                body: id(OTHER_MOON),
            },
            item_parent(&second, parent.as_str(), here),
        ];
        (setting, report, here.is_some())
    })
}

/// W6 of ADR 0006: the game loads, and each query and command has an answer.
#[test]
fn a_player_can_be_where_the_world_has_no_regions() {
    let old = session_on_the_other_moon();
    let save = text(&old);
    let [first, second] = in_locker();
    let no_body = || CommandError::NoSuchBody(id(OTHER_MOON));
    for (setting, report, has_body) in worlds_without_regions("no-regions") {
        let load = || load_changed(&setting, GeneratorSet::standard(), &save);
        let (mut core, found) = load();
        assert_eq!(found, report);

        // What asks no world.
        assert_eq!(core.player(), old.player());
        assert_eq!((core.time(), core.facts()), (old.time(), old.facts()));
        assert_eq!(core.state_hash(), old.state_hash());
        assert_eq!(*core.setting(), setting);
        // What lies elsewhere does not depend on where the player is.
        assert_eq!(core.entity(&id(HUT)), old.entity(&id(HUT)));
        assert_eq!(core.contents(&id(HUT)), old.contents(&id(HUT)));

        let here = elsewhere();
        assert_eq!(core.region(&here), None);
        assert_eq!(core.ground(&here), Ok(None));
        assert_eq!(core.gravity(), Err(no_body()));
        let error = if has_body {
            SkyError::NoOrigin(id("auth:/rim/lode"))
        } else {
            SkyError::NoSuchBody(id(OTHER_MOON))
        };
        assert_eq!(sky(core.setting(), &here, core.time()), Err(error));
        // What is carried is with the player, and what was promoted there still lies there.
        let carried = entity(&core, &first);
        assert_eq!(
            (carried.parent.as_str(), &carried.position),
            (PLAYER, &here)
        );
        assert_eq!(core.contents(&id(PLAYER)).unwrap(), [carried]);
        let near = core.nearby(10_000.0).unwrap();
        assert_eq!(near, Vec::from_iter(core.entity(&second).unwrap()));
        assert_eq!(near.len(), usize::from(has_body));

        // A step is refused. The input and the jump stay for the next one that is not.
        core.set_move_input([0.0, 1.0], 0.0);
        core.jump();
        assert_eq!(core.step(), Err(no_body()));
        assert_eq!(text(&core), text(&load().0));
        let start = Position {
            body: id(MOON),
            coordinates: [900.0, 900.0, 900.0],
        };
        let start = core.ground(&start).unwrap().unwrap();
        go(&mut core, &start);
        assert_eq!(core.step(), Ok(vec![]));
        let to = core.player().position.clone();
        let below = core.ground(&to).unwrap().unwrap();
        let far = |a: &Position, b: &Position| {
            let [x, y, z] = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
            (x * x + y * y + z * z).sqrt()
        };
        assert!(far(&to, &below) > 0.04, "no jump: {}", far(&to, &below));
        assert!(
            far(&start, &below) > 0.05,
            "no walk: {}",
            far(&start, &below)
        );

        // The commands. For a drop see the test below.
        let (mut core, _) = load();
        let carried = Err(CommandError::AlreadyCarried(first.clone()));
        assert_eq!(take(&mut core, &first), carried);
        let taken = if has_body {
            Ok(vec![Event::ItemTaken {
                item: second.clone(),
            }])
        } else {
            Err(CommandError::NoSuchItem(second.clone()))
        };
        assert_eq!(take(&mut core, &second), taken);
        for (item, error) in [
            (id(COIL), CommandError::OutOfReach(id(COIL))),
            (id(HUT), CommandError::NoSuchItem(id(HUT))),
        ] {
            assert_eq!(take(&mut core, &item), Err(error));
        }
        let error = core.command(Command::UseAnomaly);
        assert_eq!(error, Err(CommandError::NoAnomaly));
        wait(&mut core, 5);
        assert_eq!(core.time(), GameTime(5));
        // The next save loads in the same world, with the same player.
        let (again, found) = load_changed(&setting, GeneratorSet::standard(), &text(&core));
        // Not the line of the pack, nor that of the item if the player has taken it.
        assert_eq!(found, report[1..if has_body { 2 } else { 3 }]);
        assert_eq!(again.state_hash(), core.state_hash());
        // Away, and not back.
        let to = here.clone();
        assert_eq!(core.command(Command::Teleport { to }), Err(no_body()));
        go(&mut core, &start);
        assert!(core.region(&start).is_some());
        put(&mut core, &first).unwrap();
        // Nor is the item back in the container that it was generated in.
        let (mut core, _) = load();
        let locker = id(second.as_str().rsplit_once('/').unwrap().0);
        let has = |found: &[Entity], id: &PathId| found.iter().any(|e| e.id == *id);
        assert!(!has(&core.contents(&locker).unwrap(), &second));
        let there = entity(&core, &locker).position;
        go(&mut core, &there);
        let near = core.nearby(100.0).unwrap();
        assert!(has(&near, &locker) && !has(&near, &second));
    }
}

/// E1 and E3 of ADR 0022 on a body that a later pack has changed: without regions it harms as
/// before, and gone it harms nobody from the first wait on.
#[test]
fn a_player_in_a_harm_can_be_where_the_world_has_no_regions() {
    // 5 points per hour of radiation.
    let moon = format!("id = \"{OTHER_MOON}\"\n");
    let harm = "environment = { pressure = 6.0e4, oxygen = 0.2, temperature = 280.0, \
                radiation = 6.0e-5, toxicity = 0.0 }\n";
    let setting = |name: &str, records: String| {
        let records = records.replacen(&moon, &format!("{moon}{harm}"), 1);
        setting_of(name, MANIFEST, &[("world.toml", &records)])
    };
    let whole = setting("harm-whole", PACK.to_owned());
    let mut core = Core::new_game(whole, 7).unwrap();
    go(&mut core, &elsewhere());
    wait(&mut core, GameTime::HOUR.0);
    let save = text(&core);
    let in_the_harm = core.condition();
    assert_eq!((in_the_harm.health, in_the_harm.radiation), (95, 5));

    let bare = setting("harm-bare", without_regions(OTHER_MOON));
    let gone = setting("harm-gone", without(PACK, &[("body", OTHER_MOON)]));
    // The harm and the health after one hour and, behind that, a sleep of 6, which mends 25 but
    // no higher than the needs leave.
    for (setting, radiation, waited, slept) in [(bare, 5, 90, 85), (gone, 0, 95, 94)] {
        let (mut core, report) = load_changed(&setting, GeneratorSet::standard(), &save);
        let body = id(OTHER_MOON);
        assert!(report.contains(&Difference::PlayerBody { body: body.clone() }));
        assert_eq!(core.condition(), in_the_harm);

        wait(&mut core, GameTime::HOUR.0);
        let c = core.condition();
        assert_eq!((c.health, c.radiation), (waited, radiation));
        let duration = LEAST_SLEEP;
        core.command(Command::Sleep { duration }).unwrap();
        let c = core.condition();
        assert_eq!((c.health, c.radiation), (slept, radiation));

        core.set_move_input([0.0, 1.0], 0.0);
        let before = text(&core);
        assert_eq!(core.step(), Err(CommandError::NoSuchBody(body)));
        assert_eq!(text(&core), before);

        let (again, _) = load_changed(&setting, GeneratorSet::standard(), &before);
        assert_eq!(again.condition(), core.condition());
        assert_eq!(text(&again), before);
    }
}

/// The world has nothing there that an item can be in.
#[test]
fn a_drop_where_the_world_has_no_regions_is_refused() {
    let save = text(&session_on_the_other_moon());
    let [first, second] = in_locker();
    for (setting, _, _) in worlds_without_regions("drop") {
        let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
        let error = CommandError::NoSuchBody(id(OTHER_MOON));
        assert_eq!(put(&mut core, &first), Err(error));
        assert_eq!(core.player().carried, BTreeSet::from([first.clone()]));
        assert_eq!(stored(&text(&core)), stored(&save));
        // What is not carried is dropped nowhere.
        let error = CommandError::NotCarried(second.clone());
        assert_eq!(put(&mut core, &second), Err(error));
    }
}

/// As a drop there: nothing would be there to lie in.
#[test]
fn a_throw_where_the_world_has_no_regions_is_refused() {
    let save = text(&session_on_the_other_moon());
    let [first, _] = in_locker();
    for (setting, _, _) in worlds_without_regions("throw") {
        let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
        let error = CommandError::NoSuchBody(id(OTHER_MOON));
        assert_eq!(core.throw(first.clone(), 0.0, 1.0), Err(error));
        assert_eq!(core.player().carried, BTreeSet::from([first.clone()]));
    }
}

/// The other half of W6 of ADR 0006.
#[test]
fn a_save_keeps_its_player() {
    let gone = without(PACK, &[("player", PLAYER)]);
    let other = PACK.replace(PLAYER, "auth:/rim/other");
    for (name, records, here) in [
        ("no-player", gone, None),
        ("other-player", other, Some(id("auth:/rim/other"))),
    ] {
        let setting = setting_of(name, MANIFEST, &[("world.toml", &records)]);
        let (mut core, found) = load_changed(&setting, GeneratorSet::standard(), GOLDEN);
        let saved = id(PLAYER);
        let player = Difference::Player { saved, here };
        let expected = vec![content("pack"), player.clone()];
        assert_eq!(found, with_added(GOLDEN, expected));
        assert_eq!(core.player(), loaded(GOLDEN.as_bytes()).player());
        assert_eq!(core.contents(&id(PLAYER)).unwrap().len(), 1);
        put(&mut core, &in_locker()[1]).unwrap();
        let (again, found) = load_changed(&setting, GeneratorSet::standard(), &text(&core));
        // Not the line of the pack: this save was written in this world.
        assert_eq!(found, [player]);
        assert_eq!(again.player(), core.player());
    }
}

/// A game has one player. If the save loaded, one of the two was lost.
#[test]
fn a_save_with_two_players_does_not_load() {
    let player = sample_line(2);
    let other = |id: &str| player.replace(PLAYER, id);
    // After the player, and before them with an item between the two.
    let save = sample_with_line(2, &[player, &other("auth:/rim/player-2")]);
    assert_wrong(save, 3, "there is a second line of the player");
    let coil = sample_line(4).replace(in_locker()[1].as_str(), COIL);
    let save = sample_with_line(2, &[&other("auth:/rim/a"), &coil, player]);
    assert_wrong(save, 4, "there is a second line of the player");
    let save = sample_with_line(2, &[player, player]);
    assert_wrong(save, 3, "not in the order of their IDs");
}

/// If it loaded, the player could take the coil, and the next save had two lines with one ID.
#[test]
fn a_player_with_the_id_of_an_item_does_not_load() {
    let save = text(&new_game(7)).replace(PLAYER, COIL);
    let played = load(save.as_bytes()).map(|mut core| {
        fetch(&mut core, &id(COIL));
        loaded(&self::save(&core));
    });
    let message = format!("{COIL} is no ID of a player");
    assert_eq!(played.err(), Some(LoadError::Line { line: 2, message }));
}

/// ADR 0006, "What a load does not check": of these the report has only what this world does not
/// have (a parent, the body of the player, a generator or a pack). Each of these has a test above.
#[test]
fn what_a_load_does_not_check_is_not_in_the_report() {
    let report = |save: &str| load_changed(&SAMPLE, GeneratorSet::standard(), save).1;
    for save in [
        // A parent that the world has, though it is not there.
        with_a_wrong_parent(),
        // An item that is not in the world, and a kind of item that no pack has.
        sample_with("locker-2/item-2", "locker-2/item-9"),
        sample_with(r#""wire""#, r#""rope""#),
        // A first take out of reach, and a move on a body that the setting does not have.
        sample_changed(5, "[-", "[-1"),
        sample_changed(5, r#"pebble""#, r#"gone""#),
    ] {
        assert_eq!(report(&save), with_added(GOLDEN, vec![]));
    }
    // A start elsewhere, in a save that this run wrote.
    assert_eq!(report(&with_another_start()), []);
}

/// Such a save is no game's: two items on two moons in one place, and a building with a name
/// that starts like that of another. They are looked for as what is gone is.
#[test]
fn a_parent_that_never_was_is_a_line_of_the_report() {
    let mut core = new_game(7);
    let [first, second] = in_locker();
    fetch(&mut core, &first);
    fetch(&mut core, &second);
    let house = entity(&core, &id(BUILDING)).position;
    go(&mut core, &house);
    put(&mut core, &first).unwrap();
    go(&mut core, &elsewhere());
    put(&mut core, &second).unwrap();
    let other_site = entity(&core, &second).parent;
    let (region, _) = other_site.as_str().rsplit_once('/').unwrap();
    let site = BUILDING.strip_suffix("/house-4").unwrap();
    for (parent, here) in [
        (format!("{region}/site-99"), [MOON, region]),
        (format!("{BUILDING}0"), [site, site]),
    ] {
        let mut save = text(&core);
        for old in [BUILDING, other_site.as_str()] {
            let named = |id: &str| format!(r#""parent":"{id}""#);
            assert_eq!(save.matches(&named(old)).count(), 2);
            save = save.replace(&named(old), &named(&parent));
        }
        let (game, found) = load_changed(&SAMPLE, GeneratorSet::standard(), &save);
        let items = [&first, &second];
        let expected = [0, 1].map(|k| item_parent(items[k], &parent, Some(here[k])));
        assert_eq!(found, expected);
        for (item, here) in items.into_iter().zip(here) {
            let inside = game.contents(&id(here)).unwrap();
            assert!(inside.contains(&entity(&game, item)), "{item} {here}");
        }
    }
}

#[test]
fn a_generator_that_gives_an_error_stops_a_load_that_needs_it() {
    let broken = || with_site(|_| Err(no_id()));
    let error = Core::load_with(SAMPLE.clone(), broken(), GOLDEN.as_bytes()).err();
    assert_eq!(error, Some(LoadError::Generate(no_id())));
    // Nothing was dropped, so nothing has to be looked for.
    let (_, found) = load_changed(&SAMPLE, broken(), &text(&new_game(7)));
    assert_eq!(found, [site_2()]);
}

/// How often the `site` generator runs: once for one parent, however many items it has, and
/// in a query not for what the query does not give.
#[test]
fn the_parent_of_many_items_is_worked_out_once() {
    let runs = Rc::new(Cell::new(0));
    let counted = {
        let runs = Rc::clone(&runs);
        move || {
            let runs = Rc::clone(&runs);
            with_site(move |buildings| {
                runs.set(runs.get() + 1);
                Ok(buildings)
            })
        }
    };
    let house = entity(&new_game(7), &id(BUILDING)).position;
    let far = entity(&new_game(7), &id(HUT)).position;
    let count = |run: &mut dyn FnMut()| {
        let before = runs.get();
        run();
        runs.get() - before
    };
    let counts = [1, 6].map(|items| {
        let mut core = new_game(7);
        let inside = core.nearby(10_000.0).unwrap().into_iter().filter(is_item);
        for item in inside.take(items) {
            fetch(&mut core, &item.id);
            go(&mut core, &house);
            put(&mut core, &item.id).unwrap();
        }
        let save = text(&core);
        let mut game = None;
        let load = count(&mut || game = Some(load_changed(&SAMPLE, counted(), &save).0));
        let mut core = game.unwrap();
        go(&mut core, &house);
        let near = count(&mut || assert!(core.nearby(0.0).unwrap().len() >= items));
        let inside = count(&mut || assert!(core.contents(&id(BUILDING)).unwrap().len() >= items));
        go(&mut core, &far);
        let elsewhere = count(&mut || _ = core.nearby(1.0).unwrap());
        let other = count(&mut || _ = core.contents(&id(HUT)).unwrap());
        [load, near, inside, elsewhere, other]
    });
    assert_eq!(counts[0], counts[1]);
    let [load, _, inside, elsewhere, other] = counts[0];
    assert_eq!((load, inside), (1, 2));
    // As many as without a promoted item, in a game that has the lines of the body too, which a
    // core keeps (ADR 0021, D23).
    let (mut core, _) = load_changed(&SAMPLE, counted(), &text(&new_game(7)));
    go(&mut core, &far);
    core.nearby(1.0).unwrap();
    let without = count(&mut || _ = core.nearby(1.0).unwrap());
    assert_eq!((elsewhere, other), (without, 0));
}

/// A standard generator that counts its runs.
struct Counted {
    name: &'static str,
    runs: Rc<Cell<usize>>,
}

impl Generator for Counted {
    fn name(&self) -> &'static str {
        self.name
    }

    fn version(&self) -> u32 {
        let set = GeneratorSet::standard();
        let mut found = set.iter().filter(|g| g.name() == self.name);
        found.next().unwrap().version()
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        self.runs.set(self.runs.get() + 1);
        GeneratorSet::standard().generate(world_seed, parent, params)
    }
}

/// D2 of issue 224: how often `region`, `site` and `terrain` run for the items that a load or a
/// query looks at. That is the number of different regions, sites and bodies that they name and the
/// world has, and not of the things there.
#[test]
fn a_site_is_made_once_however_many_things_in_it_the_items_name() {
    let runs: [Rc<Cell<usize>>; 3] = Default::default();
    let counted = || {
        let mut set = GeneratorSet::standard();
        for (name, runs) in ["region", "site", "terrain"].into_iter().zip(&runs) {
            let runs = Rc::clone(runs);
            set.insert(Box::new(Counted { name, runs }));
        }
        set
    };
    let count = |run: &mut dyn FnMut()| {
        let before = runs.each_ref().map(|runs| runs.get());
        run();
        [0, 1, 2].map(|k| runs[k].get() - before[k])
    };
    let plus = |a: [usize; 3], b: [usize; 3]| [0, 1, 2].map(|k| a[k] + b[k]);

    let mut core = new_game(7);
    let house = entity(&core, &id(BUILDING)).position;
    let items = UNTOUCHED.iter().filter(|e| is_item(e)).take(6);
    let items: Vec<_> = items.map(|e| e.id.clone()).collect();
    for item in &items {
        fetch(&mut core, item);
        go(&mut core, &house);
        put(&mut core, item).unwrap();
    }
    let save = text(&core);
    let mut other_moon = new_game(7);
    go(&mut other_moon, &elsewhere());

    let is_site = |e: &&Entity| matches!(e.kind, EntityKind::Site(_));
    let generated = |e: &&Entity| is_site(e) && e.id.as_str().starts_with("gen:");
    let sites: Vec<_> = UNTOUCHED.iter().filter(generated).collect();
    let site = BUILDING.strip_suffix("/house-4").unwrap();
    let region = site.strip_suffix("/site-1").unwrap();
    let elsewhere = sites.iter().find(|e| e.parent.as_str() != region).unwrap();
    let beside = sites
        .iter()
        .find(|e| e.parent.as_str() == region && e.id.as_str() != site);
    let far = other_moon.nearby(10_000.0).unwrap();
    let far = far.iter().find(generated).unwrap();

    // The IDs of the items change the site each time.
    let in_turn =
        |other: &str| [0, 1, 2, 3, 4, 5].map(|k| format!("{}/gone-{k}", [site, other][k % 2]));
    for (parents, expected) in [
        (in_turn(site), [1, 1, 1]),
        (in_turn(beside.unwrap().id.as_str()), [1, 2, 1]),
        (in_turn(elsewhere.id.as_str()), [2, 2, 1]),
        (in_turn(far.id.as_str()), [2, 2, 2]),
        // `site-1-a` is between `site-1` and `site-1/gone` in the order of the IDs, and the ones of
        // the other layer are before both.
        (
            [
                site.to_owned(),
                format!("{site}-a"),
                format!("{site}/gone"),
                format!("{site}-a/gone"),
                site.replace("gen:", "auth:") + "/gone",
                format!("{site}/house-4/gone"),
            ],
            [1, 1, 1],
        ),
    ] {
        let named = |id: &str| format!(r#""parent":"{id}""#);
        let lines = save.lines().map(|line| {
            let item = items
                .iter()
                .position(|item| line.contains(&format!("\"{item}\"")));
            let changed = item.map(|k| line.replace(&named(BUILDING), &named(&parents[k])));
            changed.unwrap_or_else(|| line.to_owned()) + "\n"
        });
        let changed: String = lines.collect();
        assert_eq!(changed.matches(&named(BUILDING)).count(), 0);

        let load = |save: &str| load_changed(&SAMPLE, counted(), save).0;
        let mut game = None;
        assert_eq!(
            count(&mut || game = Some(load(&changed))),
            expected,
            "{parents:?}"
        );
        let mut game = game.unwrap();
        // What the query asks of the world itself.
        let mut untouched = load(&text(&new_game(7)));
        for core in [&mut game, &mut untouched] {
            go(core, &house);
        }
        let near = count(&mut || _ = untouched.nearby(0.0).unwrap());
        let inside = count(&mut || _ = untouched.contents(&id(site)).unwrap());

        let has_all = |found: &[Entity], items: &[&PathId]| {
            items
                .iter()
                .all(|item| found.iter().any(|e| e.id == **item))
        };
        let all: Vec<_> = items.iter().collect();
        let in_site: Vec<_> = items
            .iter()
            .filter(|item| entity(&game, item).parent == id(site))
            .collect();
        assert!(in_site.len() >= 2, "{parents:?}");
        let runs = count(&mut || assert!(has_all(&game.nearby(0.0).unwrap(), &all)));
        assert_eq!(runs, plus(near, expected), "nearby {parents:?}");
        let runs = count(&mut || assert!(has_all(&game.contents(&id(site)).unwrap(), &in_site)));
        assert_eq!(runs, plus(inside, [1, 1, 1]), "contents {parents:?}");
        let runs = count(&mut || _ = game.contents(&id(MOON)).unwrap());
        assert_eq!(runs, expected, "contents of the moon {parents:?}");
        let runs = count(&mut || _ = entity(&game, &items[0]));
        assert_eq!(runs, [1, 1, 1], "entity {parents:?}");
    }
}

/// The first moon with a `gm`, and the market.
const MARKET_WORLD: &str = r#"
[[body]]
id = "auth:/rim/lode/pebble"
name = "Pebble"
kind = "moon"
radius = 1_500.0
region_grid = 5
gm = 1.0e7

[[market]]
id = "auth:/rim/lode/pebble/r0-3-3/site-1/market"
good = "wire"
stock = 2000
target_stock = 9000
capacity = 60000
production_per_tick = 47
consumption_per_tick = 31
base_price = 250
min_price = 20
max_price = 5000
"#;

/// [`SAMPLE`] with these records in a second pack, whose ID is `market`.
fn with_records(name: &str, records: &str, more: &str) -> Setting {
    let packs = [
        (MANIFEST, &[("world.toml", records)][..]),
        (MARKET_MANIFEST, &[("market.toml", more)]),
    ];
    setting_of_packs(name, &packs)
}

/// P10 of issue 32: a market whose record is gone stays as it was, and goes on from there with
/// the numbers that the record has when it is back.
#[test]
fn a_stored_market_waits_for_its_record_to_come_back() {
    let set = GeneratorSet::standard;
    let (mut core, found) = load_changed(&SAMPLE, set(), MARKET_GOLDEN);
    let version = "1.0.0".parse().unwrap();
    let id = "market".to_owned();
    let missing = Difference::PackMissing { id, version };
    assert_eq!(found, with_added(MARKET_GOLDEN, vec![missing]));
    assert_eq!(market(&core), None);
    let facts = core.facts().len();
    wait(&mut core, 2 * HOUR);
    assert_eq!((core.macro_ticks(), core.market_visits()), (2, 0));
    // One fact, the longer wait, and none of the rule.
    assert_eq!(core.facts().len(), facts + 1);
    let saved = text(&core);
    assert!(saved.contains(market_line(3)));

    // The price that is stored does not follow from the new numbers, which count from the next
    // tick on. 100 * 9000 / 2047 is 439.6.
    let records = MARKET_PACK
        .replace("base_price = 250", "base_price = 100")
        .replace("production_per_tick = 47", "production_per_tick = 30");
    let setting = with_records("market-back", PACK, &records);
    let (mut core, _) = load_changed(&setting, set(), &saved);
    assert_eq!(market(&core), Some((2_048, 1_098)));
    wait(&mut core, HOUR);
    assert_eq!(market(&core), Some((2_047, 439)));
    let hour = core.time().0 / HOUR;
    let seq = core.facts().len() as u64 - 1;
    assert_eq!(core.facts().last(), Some(&ticked(seq, hour, (2_047, 439))));
    load_changed(&setting, set(), &text(&core));
}

/// P15 of issue 32: the packs changed, and an item that the player took is now where a market
/// was. The two are two things, and every save of the game loads.
#[test]
fn an_item_and_a_stored_market_can_have_one_id() {
    let set = GeneratorSet::standard;
    let of_item =
        format!("\n[[item]]\nid = \"{MARKET}\"\nkind = \"wire\"\nposition = [0.0, 0.0]\n");
    let setting = with_records("item-at-market", PACK, &of_item);
    let (mut core, _) = load_changed(&setting, set(), MARKET_GOLDEN);
    fetch(&mut core, &id(MARKET));
    let saved = text(&core);
    assert_eq!(
        entity_lines(&saved),
        [id(LAMP), id(MARKET), id(MARKET), id(PLAYER)]
    );
    let (core, _) = load_changed(&setting, set(), &saved);
    assert!(core.player().carried.contains(&id(MARKET)));
    // And back where the market is.
    let (mut core, _) = load_changed(&WITH_MARKET, set(), &saved);
    assert_eq!(market(&core), Some((2_048, 1_098)));
    wait(&mut core, HOUR);
    load_changed(&WITH_MARKET, set(), &text(&core));

    // In this order only, and no other two lines with one ID.
    let lines: Vec<_> = saved.lines().collect();
    let [item, stored, player] = [lines[2], lines[3], lines[4]];
    let same = player.replace(PLAYER, MARKET);
    let order = "not in the order of their IDs";
    for (at, by) in [
        (3, [stored, item]),
        (3, [item, item]),
        (4, [stored, stored]),
        (4, [stored, &same]),
    ] {
        let without = if by == [stored, item] {
            with_line(&saved, 4, &[])
        } else {
            saved.clone()
        };
        assert_wrong(with_line(&without, at, &by), at + 1, order);
    }
}

/// As `an_item_and_a_stored_market_can_have_one_id`, for an item that is used up.
#[test]
fn a_used_item_and_a_stored_market_can_have_one_id() {
    let set = GeneratorSet::standard;
    let of_item = format!(
        "\n[[item_kind]]\nid = \"balm\"\nname = \"Balm\"\nheals = 1\n\
         \n[[item]]\nid = \"{MARKET}\"\nkind = \"balm\"\nposition = [0.0, 0.0]\n"
    );
    let setting = with_records("balm-at-market", PACK, &of_item);
    let (mut core, _) = load_changed(&setting, set(), MARKET_GOLDEN);
    fetch(&mut core, &id(MARKET));
    core.command(Command::Use { item: id(MARKET) }).unwrap();
    let saved = text(&core);
    assert_eq!(
        entity_lines(&saved),
        [id(LAMP), id(MARKET), id(MARKET), id(PLAYER)]
    );
    let (core, _) = load_changed(&setting, set(), &saved);
    assert_eq!(core.entity(&id(MARKET)).unwrap(), None);
    // The line of the market comes first.
    let lines: Vec<_> = saved.lines().collect();
    let swapped = with_line(&with_line(&saved, 4, &[]), 3, &[lines[3], lines[2]]);
    assert_wrong(swapped, 4, "not in the order of their IDs");
}

/// Worlds for the setting of the sample save. No two are the same.
static WORLDS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let moon = format!("id = \"{MOON}\"\n");
    let small = PACK
        .replace("region_grid = 5", "region_grid = 2")
        .replace("/r0-3-3/", "/r0-1-1/");
    let worlds = [
        // With gravity on one of the moons, for live steps.
        PACK.replacen(&moon, &format!("{moon}gm = 1.0e7\n"), 1),
        without(PACK, &[("body", OTHER_MOON)]),
        without_pebble(),
        without_regions(MOON),
        without_regions(OTHER_MOON),
        small,
        without(
            PACK,
            &[("player", PLAYER), ("building", HUT), ("item", COIL)],
        ),
        without(PACK, &ON_PEBBLE[1..]).replace("ruin = 0.4", "ruin = 0.0"),
        // A market, and one with the ID that an item has in other worlds.
        without(PACK, &[("body", MOON)]) + MARKET_WORLD,
        without(PACK, &[("body", MOON), ("item", LAMP)])
            + &MARKET_WORLD.replace(MARKET, LAMP).replace("2000", "3000"),
    ];
    let worlds = worlds.iter().enumerate().map(|(k, records)| {
        setting_of(&format!("world-{k}"), MANIFEST, &[("world.toml", records)])
    });
    worlds.collect()
});

// -- laws ----------------------------------------------------------------------------

/// VISION.md, Touch and promotion: opening a container and closing it again is no touch.
#[test]
fn looking_leaves_the_save_as_it_is() {
    let mut core = new_game(7);
    let (locker, inside) = full_lockers().next().unwrap();
    go(&mut core, &locker.position);
    // Before anything was touched, and after.
    for touched in [false, true] {
        if touched {
            take(&mut core, &inside[0].id).unwrap();
        }
        let before = (text(&core), core.state_hash());
        for _ in 0..100 {
            let found = core.contents(&locker.id).unwrap();
            assert_eq!(found.len(), inside.len() - usize::from(touched));
            assert_eq!(entity(&core, &locker.id), *locker);
            for item in inside.iter().map(|item| &item.id) {
                assert!(is_item(&entity(&core, item)));
            }
            assert!(!core.nearby(20.0).unwrap().is_empty());
            assert!(core.region(&locker.position).is_some());
        }
        assert_eq!((text(&core), core.state_hash()), before);
    }
}

#[test]
fn the_state_hash_covers_the_items() {
    let hash = |save: &str| loaded(save.as_bytes()).state_hash();
    let parent = |id: &str| format!(r#""parent":"{id}""#);
    let mut both = sample_session();
    fetch(&mut both, &in_locker()[0]);
    go(&mut both, &elsewhere());
    let line = |k| sample_line(k).replacen("[-", "[-1", 1);
    let farther = sample_with_line(3, &[&line(3)])
        .replace(sample_line(8), &line(8))
        .replace(sample_line(9), &line(9));
    let hashes = [
        hash(GOLDEN),
        // Another kind of item, in another building, somewhere else, and carried.
        hash(&sample_with(r#""wire""#, r#""rope""#)),
        hash(&sample_with(&parent(BUILDING), &parent(HUT))),
        hash(&farther),
        both.state_hash(),
        // Another item is carried.
        hash(&sample_with("item-2", "item-3")),
    ];
    let different = BTreeSet::from_iter(&hashes);
    assert_eq!(different.len(), hashes.len(), "{hashes:?}");
}

/// What a player does, with items picked from a list by number.
#[derive(Clone, Debug)]
enum Act {
    /// To an item, wherever it is now.
    Go(usize),
    /// To a place that the fact log names.
    Back(usize),
    /// Anywhere on or off one of the moons.
    Fly(bool, [f64; 3]),
    Take(usize),
    Drop(usize),
    Wait(u64),
    Look,
}

fn any_act() -> impl Strategy<Value = Act> {
    let coordinates = [-3.0e3..3.0e3, -3.0e3..3.0e3, -3.0e3..3.0e3];
    prop_oneof![
        4 => (0..8usize).prop_map(Act::Go),
        1 => any::<usize>().prop_map(Act::Back),
        1 => (any::<bool>(), coordinates).prop_map(|(other, to)| Act::Fly(other, to)),
        4 => (0..8usize).prop_map(Act::Take),
        3 => (0..8usize).prop_map(Act::Drop),
        2 => prop_oneof![8 => 0..10_000_000u64, 1 => any::<u64>()].prop_map(Act::Wait),
        1 => Just(Act::Look),
    ]
}

/// The game of `seed` after these acts.
fn after(seed: u64, acts: &[Act]) -> Core {
    let mut core = new_game(seed);
    let near = core.nearby(400.0).unwrap();
    let mut items: Vec<_> = near.into_iter().filter(is_item).map(|e| e.id).collect();
    items.extend([id(COIL), id(LAMP)]);
    play(&mut core, &items, acts);
    core
}

/// Does these acts with these items. One that the game refuses changes nothing.
fn play(core: &mut Core, items: &[PathId], acts: &[Act]) {
    let item = |k: usize| items[items.len() - 1 - k % items.len()].clone();
    for act in acts {
        let command = match act {
            Act::Go(k) => Command::Teleport {
                to: entity(core, &item(*k)).position,
            },
            Act::Back(k) => {
                let places = core.facts().iter().filter_map(|fact| match fact.kind() {
                    FactKind::Player(PlayerFact::Moved { to: place })
                    | FactKind::Player(PlayerFact::Dropped {
                        position: place, ..
                    }) => Some(place),
                    _ => None,
                });
                let places: Vec<_> = places.collect();
                let Some(place) = places.get(k % places.len().max(1)) else {
                    continue;
                };
                Command::Teleport {
                    to: (*place).clone(),
                }
            }
            Act::Fly(other, coordinates) => Command::Teleport {
                to: Position {
                    body: id(if *other { OTHER_MOON } else { MOON }),
                    coordinates: *coordinates,
                },
            },
            Act::Take(k) => Command::Take { item: item(*k) },
            Act::Drop(k) => Command::Drop { item: item(*k) },
            Act::Wait(units) => Command::Wait {
                duration: GameTime(*units),
            },
            Act::Look => {
                core.nearby(30.0).unwrap();
                core.contents(&id(HUT)).unwrap();
                continue;
            }
        };
        let before = save(core);
        if core.command(command).is_err() {
            assert_eq!(save(core), before);
        }
    }
}

/// The IDs in the entity lines of a save.
fn entity_lines(save: &str) -> Vec<PathId> {
    let ids = save
        .lines()
        .filter_map(|line| line.strip_prefix(r#"{"entity":{"id":""#));
    ids.map(|rest| id(rest.split_once('"').unwrap().0))
        .collect()
}

proptest! {
    /// "Round trip", "Replay" and "Invariants" of `docs/verification.md`.
    #[test]
    fn a_save_and_a_replay_give_the_same_game(
        seed: u64,
        acts in vec(any_act(), 0..=40),
    ) {
        let mut core = after(seed, &acts);
        let saved = text(&core);
        let mut again = loaded(saved.as_bytes());
        prop_assert_eq!(&text(&again), &saved);
        prop_assert_eq!(again.state_hash(), core.state_hash());
        prop_assert_eq!(again.player(), core.player());
        prop_assert_eq!(again.facts(), core.facts());
        let replayed = Core::replay(SAMPLE.clone(), seed, core.facts());
        let replayed = replayed.unwrap_or_else(|error| panic!("{error}"));
        prop_assert_eq!(&text(&replayed), &saved);
        prop_assert_eq!(replayed.state_hash(), core.state_hash());
        prop_assert_eq!(replayed.facts(), core.facts());

        // What the player does next has the same outcome in both.
        for core in [&mut core, &mut again] {
            for item in core.player().carried.clone() {
                put(core, &item).unwrap();
            }
        }
        prop_assert_eq!(core.nearby(30.0).unwrap(), again.nearby(30.0).unwrap());
        prop_assert_eq!(text(&core), text(&again));
    }

    /// The player has a line, whatever they did. And the save of a game that was only ever in one
    /// world has no difference from it.
    #[test]
    fn an_entity_whose_state_no_fact_changed_has_no_line(
        seed: u64,
        acts in vec(any_act(), 0..=40),
    ) {
        let core = after(seed, &acts);
        let mut changed = BTreeSet::from([id(PLAYER)]);
        for fact in core.facts() {
            if let FactKind::Player(PlayerFact::Took { item }) = fact.kind() {
                changed.insert(item.clone());
            }
        }
        prop_assert_eq!(entity_lines(&text(&core)), Vec::from_iter(changed));
        let (_, report) = Core::load(SAMPLE.clone(), &save(&core)).unwrap();
        prop_assert_eq!(report.differences, []);
    }

    /// Whatever the bytes are, a load ends with a game or an error, and the game can be
    /// played and saved.
    #[test]
    fn a_broken_save_is_an_error_or_a_game(
        edits in vec((any::<prop::sample::Index>(), 0..4u8, any::<u8>()), 1..=3),
        sample in 0..3_usize,
    ) {
        let (setting, save_of) = [
            (&SAMPLE, GOLDEN),
            (&WITH_MARKET, MARKET_GOLDEN),
            (&WITH_NARRATOR, NARRATOR_GOLDEN),
        ][sample];
        let load = |save: &[u8]| Core::load(Setting::clone(setting), save).map(|(core, _)| core);
        let loaded = |save: &[u8]| load(save).unwrap_or_else(|error| panic!("{error}"));
        let mut bytes = save_of.as_bytes().to_vec();
        for (at, edit, by) in edits {
            let at = at.index(bytes.len());
            let digit = b'0' + by % 10;
            match edit {
                0 => bytes[at] = by,
                1 => bytes[at] = digit,
                2 => _ = bytes.remove(at),
                _ => bytes.insert(at, digit),
            }
        }
        if let Ok(mut core) = load(&bytes) {
            let before = save(&core);
            prop_assert_eq!(save(&loaded(&before)), before);
            for item in core.player().carried.clone() {
                let place = core.player().position.clone();
                let dropped = put(&mut core, &item).map(|_| ());
                let expected = match core.region(&place) {
                    Some(_) => Ok(()),
                    None => Err(CommandError::NoSuchBody(place.body)),
                };
                prop_assert_eq!(dropped, expected);
            }
            wait(&mut core, if sample > 0 { HOUR } else { 1 });
            core.nearby(10.0).unwrap();
            prop_assert_eq!(loaded(&save(&core)).state_hash(), core.state_hash());
        }
    }

    /// R10 of issue 27: every game that a load gives can be played on, and every save of it
    /// loads again. No new game writes these saves.
    #[test]
    fn a_game_that_only_a_load_gives_can_be_played_on(
        save in prop::sample::select(vec![
            with_a_wrong_parent(),
            with_another_start(),
            // An item that is not in the world, a building that is carried, a first take out
            // of reach, and a move on a body that the setting does not have.
            sample_with("locker-2/item-2", "locker-2/item-9"),
            sample_with(&in_locker()[1].to_string(), &BUILDING.replace("house-4", "house-5")),
            sample_changed(5, "[-", "[-1"),
            sample_changed(5, r#"pebble""#, r#"gone""#),
        ]),
        acts in vec(any_act(), 0..=40),
    ) {
        let mut core = loaded(save.as_bytes());
        let mut items = entity_lines(&save);
        items.retain(|item| *item != id(PLAYER));
        items.extend(in_locker());
        play(&mut core, &items, &acts);
        let saved = text(&core);
        let again = loaded(saved.as_bytes());
        prop_assert_eq!(again.state_hash(), core.state_hash());
        prop_assert_eq!(text(&again), saved);
    }

    /// Issue 30: the rule of R10 of issue 27 across changed worlds. A game goes from one world
    /// into the next, and is played in each.
    #[test]
    fn a_game_that_is_loaded_into_other_worlds_can_be_played_on(
        worlds in vec((0..WORLDS.len(), any::<bool>(), vec(any_act(), 0..=12)), 1..=4),
    ) {
        let mut saved = GOLDEN.to_owned();
        for (world, drifts, acts) in worlds {
            let setting = &WORLDS[world];
            let set = || if drifts { without_house_4() } else { GeneratorSet::standard() };
            let (mut core, _) = load_changed(setting, set(), &saved);
            let mut items = entity_lines(&saved);
            items.extend(in_locker());
            items.extend([id(COIL), id(LAMP)]);
            // `play` goes to an item, so it has to be in this world.
            items.retain(|item| core.entity(item).unwrap().is_some());
            // The player is no item, and is never among them. What they carry always is.
            prop_assert!(!items.is_empty() || core.player().carried.is_empty());
            if !items.is_empty() {
                play(&mut core, &items, &acts);
            }
            _ = core.step();
            saved = text(&core);
            let (again, found) = load_changed(setting, set(), &saved);
            prop_assert_eq!(again.state_hash(), core.state_hash());
            prop_assert_eq!(&text(&again), &saved);
            // Only what the game still has from another world.
            let left = |found: &Difference| matches!(
                found,
                Difference::Player { .. }
                    | Difference::PlayerBody { .. }
                    | Difference::ItemParent { .. }
            );
            prop_assert!(found.iter().all(left), "{:?}", found);
        }
    }

    /// Alone, as a line, and as a line after a good header.
    #[test]
    fn bytes_that_are_no_save_are_an_error(bytes: Vec<u8>) {
        prop_assert!(load(&bytes).is_err());
        let line = [&bytes[..], b"\n"].concat();
        prop_assert!(load(&line).is_err());
        let header = format!("{}\n", sample_line(1));
        prop_assert!(load(&[header.as_bytes(), &line].concat()).is_err());
    }
}

// -- the ship: take-off and landing --------------------------------------------------

/// The sample save of format 1 with a ship that took off and landed.
const SHIP_GOLDEN: &str = include_str!("../../../golden/saves/v1-ship.jsonl");

const SHIP: &str = "auth:/rim/tern";
const YARD: &str = "auth:/rim/lode/pebble-2/r0-3-3/yard";
/// The wait of a take-off and of a landing.
const SEQUENCE: GameTime = GameTime(HOUR / 2);

/// [`SAMPLE`] with a ship, a gravity on both moons and a site on the other one.
static WITH_SHIP: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ship/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// The files of the pack of [`WITH_SHIP`] that [`SAMPLE`] has not.
const SHIP_MANIFEST: &str = include_str!("fixtures/saves/v1-ship/pack/pack.toml");
const SHIP_PACK: &str = include_str!("fixtures/saves/v1-ship/pack/records/ship.toml");

fn ship_game() -> Core {
    Core::new_game(WITH_SHIP.clone(), 7).unwrap()
}

fn load_ship(save: &str) -> Result<Core, LoadError> {
    Core::load(WITH_SHIP.clone(), save.as_bytes()).map(|(core, _)| core)
}

/// Goes to the ship and takes off.
fn take_off(core: &mut Core) {
    let ship = core.ship().unwrap().unwrap();
    go(core, &ship.position);
    core.command(Command::TakeOff).unwrap();
}

fn land(core: &mut Core, site: &str) -> Result<Vec<Event>, CommandError> {
    core.command(Command::Land { site: id(site) })
}

fn above_other_moon() -> Position {
    Position {
        body: id(OTHER_MOON),
        coordinates: [0.0, 2_500.0, 0.0],
    }
}

/// The session that made `golden/saves/v1-ship.jsonl`: a new game, a take-off from the camp, a
/// teleport aboard to the other moon, a wait of an hour, and a landing at the yard there.
fn ship_session() -> Core {
    let mut core = ship_game();
    take_off(&mut core);
    go(&mut core, &above_other_moon());
    wait(&mut core, HOUR);
    land(&mut core, YARD).unwrap();
    core
}

/// The game aboard, after the player has taken the lamp and the coil and dropped the coil.
fn aboard_with_lamp() -> (Core, Position) {
    let mut core = ship_game();
    fetch(&mut core, &id(LAMP));
    fetch(&mut core, &id(COIL));
    put(&mut core, &id(COIL)).unwrap();
    let coil = core.player().position.clone();
    take_off(&mut core);
    (core, coil)
}

/// AGENTS.md, rule 7, for the line of a ship and the facts of a take-off and a landing.
#[test]
fn the_sample_save_with_a_ship_loads_and_holds_the_session() {
    let load = Core::load(WITH_SHIP.clone(), SHIP_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(SHIP_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(SHIP_GOLDEN));
    assert_eq!(core.time(), GameTime(HOUR + 2 * SEQUENCE.0));

    let ship = core.ship().unwrap().unwrap();
    assert_eq!((ship.id.as_str(), ship.site), (SHIP, Some(id(YARD))));
    assert_eq!(ship.position, core.player().position);
    assert_eq!(ship.modules, ["engine", "tank"]);
    assert_eq!(ship.fuel, 40);

    let stood = ship_game().ship().unwrap().unwrap().position;
    let [moved, first, took_off, again, second, set_down] = core.facts() else {
        panic!("{:?}", core.facts());
    };
    let kind = |fact: &Fact| match fact.kind() {
        FactKind::Player(kind) => kind.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(kind(moved), PlayerFact::Moved { to: stood.clone() });
    let waited = |duration| PlayerFact::Waited { duration };
    assert_eq!(kind(first), waited(SEQUENCE));
    // Straight up, at 1.1 radii.
    let PlayerFact::TookOff { to } = kind(took_off) else {
        panic!("{took_off:?}");
    };
    let from_centre = |p: &Position| p.coordinates.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert!((from_centre(&to) - 1_650.0).abs() < 1.0e-9);
    let up = |p: &Position| p.coordinates.map(|x| x / from_centre(p));
    assert!((0..3).all(|k| (up(&to)[k] - up(&stood)[k]).abs() < 1.0e-12));
    let to = above_other_moon();
    assert_eq!(kind(again), PlayerFact::Moved { to });
    assert_eq!(kind(second), waited(GameTime(HOUR + SEQUENCE.0)));
    let landed = PlayerFact::SetDown {
        site: id(YARD),
        position: ship.position.clone(),
        fuel: 40,
    };
    assert_eq!(kind(set_down), landed);
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_ship() {
    let core = ship_session();
    assert_eq!(text(&core), written_now(SHIP_GOLDEN));
    let replayed = Core::replay(WITH_SHIP.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(SHIP_GOLDEN));
}

/// Saves, loads and saves again, and replays. Both games are that of the save.
fn assert_saved(core: &Core) {
    let saved = text(core);
    let (again, report) =
        Core::load(WITH_SHIP.clone(), saved.as_bytes()).unwrap_or_else(|e| panic!("{e}: {saved}"));
    assert_eq!(report.differences, []);
    assert_eq!(text(&again), saved);
    // The loaded game has the live steps in its log, as the save has.
    let replayed = Core::replay(WITH_SHIP.clone(), 7, again.facts());
    let replayed = replayed.unwrap_or_else(|e| panic!("{e}: {saved}"));
    for other in [again, replayed] {
        assert_eq!(other.state_hash(), core.state_hash(), "{saved}");
        assert_eq!(other.ship(), core.ship(), "{saved}");
        assert_eq!(other.player().position, core.player().position, "{saved}");
    }
}

proptest! {
    /// A3 of Issue 283: on the ground and aboard.
    #[test]
    fn a_game_with_a_ship_saves_loads_and_replays_the_same(acts in vec(0..10_u8, 0..10)) {
        let mut core = ship_game();
        fetch(&mut core, &id(LAMP));
        fetch(&mut core, &id(COIL));
        for act in acts {
            // A refusal changes nothing, and most acts can be refused.
            match act {
                // From beside the ship, which is refused aboard.
                0 | 1 => {
                    let ship = core.ship().unwrap().unwrap();
                    go(&mut core, &ship.position);
                    _ = core.command(Command::TakeOff);
                }
                2 => _ = land(&mut core, CAMP).or_else(|_| land(&mut core, YARD)),
                3 => go(&mut core, &above_other_moon()),
                4 => {
                    let pole = Position {
                        body: id(MOON),
                        coordinates: [0.0, 0.0, 1_700.0],
                    };
                    go(&mut core, &pole);
                }
                5 => wait(&mut core, 100),
                6 => {
                    for _ in 0..90 {
                        _ = core.step().unwrap();
                    }
                }
                7 => _ = core.command(Command::Sleep { duration: GameTime(6 * HOUR) }),
                8 => _ = core.throw(id(LAMP), 1.0, 1.0),
                _ => _ = put(&mut core, &id(COIL)).or_else(|_| take(&mut core, &id(COIL))),
            }
            assert_saved(&core);
        }
    }
}

/// The line that is written for the ship while it is flown.
#[test]
fn a_save_made_aboard_has_the_ship_flown() {
    let mut core = ship_game();
    take_off(&mut core);
    let line = format!(
        r#"{{"entity":{{"id":"{SHIP}","kind":"ship","state":{{"place":"flown","modules":["engine","tank"],"fuel":40,"hull":0}}}}}}"#
    );
    assert!(
        text(&core).lines().any(|found| found == line),
        "{}",
        text(&core)
    );
    assert_saved(&core);
}

/// A4 of Issue 283.
#[test]
fn a_load_aboard_reports_no_missing_body_under_the_player() {
    let mut core = ship_game();
    take_off(&mut core);
    for (body, coordinates) in [
        (MOON, [0.0, 0.0, 1_650.0]),
        (MOON, [0.0, 0.0, -90_000.0]),
        (MOON, [-70.0, 30.0, 20.0]),
        (OTHER_MOON, [5_000.0, 5_000.0, 5_000.0]),
    ] {
        let to = Position {
            body: id(body),
            coordinates,
        };
        go(&mut core, &to);
        assert_saved(&core);
        assert!(core.ship().unwrap().unwrap().aboard());
    }
}

/// `save` with these facts of the player behind it, at its time and after their waits, and its
/// header at the time that they lead to.
fn with_facts(save: &str, facts: &[PlayerFact]) -> String {
    let base = load_ship(save).unwrap_or_else(|e| panic!("{e}"));
    with_facts_after(&base, save, facts)
}

/// The line of a fact of the player in a save, without its end of line.
fn fact_line(seq: usize, time: u64, kind: &PlayerFact) -> String {
    let kind = serde_json::to_string(kind).unwrap();
    format!("{{\"fact\":{{\"seq\":{seq},\"time\":{time},\"cause\":\"player\",\"kind\":{kind}}}}}")
}

/// [`with_facts`], where `base` is the game of `save`.
fn with_facts_after(base: &Core, save: &str, facts: &[PlayerFact]) -> String {
    let (mut seq, mut time) = (base.facts().len(), base.time().0);
    let mut lines = String::new();
    for kind in facts {
        lines += &fact_line(seq, time, kind);
        lines += "\n";
        seq += 1;
        if let PlayerFact::Waited { duration } = kind {
            time += duration.0;
        }
    }
    let was = format!("\"time\":{},\"generators\"", base.time().0);
    let now = format!("\"time\":{time},\"generators\"");
    assert!(save.contains(&was), "{save}");
    format!("{}{lines}", save.replacen(&was, &now, 1))
}

/// Checks that the load refuses the last of these facts behind `save`, and says this.
fn assert_refused(save: &str, facts: &[PlayerFact], message: &str) {
    let changed = with_facts(save, facts);
    let line = changed.lines().count();
    match load_ship(&changed).err() {
        Some(LoadError::Line {
            line: at,
            message: found,
        }) => assert!(at == line && found == message, "{facts:?}: {at}: {found}"),
        other => panic!("{facts:?}: {other:?}"),
    }
}

/// Checks that the load takes these facts behind `save` line by line, and only finds at the end
/// that the entity lines say something else.
fn assert_follows(save: &str, facts: &[PlayerFact]) {
    let found = load_ship(&with_facts(save, facts)).map(drop);
    assert!(
        matches!(found, Err(LoadError::Facts { .. })),
        "{facts:?}: {found:?}"
    );
}

const CANNOT: &str = "the fact cannot follow those before it";

fn waited(duration: GameTime) -> PlayerFact {
    PlayerFact::Waited { duration }
}

/// R4 of Issue 283, on the ground: the ship has landed at the yard, and the player is there.
#[test]
fn a_load_refuses_a_take_off_that_cannot_be() {
    let core = ship_session();
    let save = text(&core);
    let at = core.player().position.clone();
    let up = higher(&at, 1.5);
    let took_off = |to: &Position| PlayerFact::TookOff { to: to.clone() };
    let whole = waited(SEQUENCE);
    assert_follows(&save, &[whole.clone(), took_off(&up)]);
    // No wait before it, or one that is too short.
    assert_refused(&save, &[took_off(&up)], CANNOT);
    let short = waited(GameTime(SEQUENCE.0 - 1));
    assert_refused(&save, &[short, took_off(&up)], CANNOT);
    // To the centre, and to another body.
    let centre = higher(&at, 0.0);
    let place = CommandError::NoSuchPlace.to_string();
    assert_refused(&save, &[whole.clone(), took_off(&centre)], &place);
    let other = Position {
        body: id(MOON),
        ..up.clone()
    };
    assert_refused(&save, &[whole.clone(), took_off(&other)], CANNOT);
    // From farther than 15 m.
    let moved = |to: Position| PlayerFact::Moved { to };
    let near = moved(moved_by(&at, [14.9, 0.0, 0.0]));
    assert_follows(&save, &[near, whole.clone(), took_off(&up)]);
    let far = moved(moved_by(&at, [15.1, 0.0, 0.0]));
    let message = CommandError::TooFarFromShip.to_string();
    assert_refused(&save, &[far, whole, took_off(&up)], &message);
    // A landing with the player on the ground.
    let set_down = PlayerFact::SetDown {
        site: id(YARD),
        position: at,
        fuel: 40,
    };
    let message = CommandError::NotAboard.to_string();
    assert_refused(&save, &[waited(SEQUENCE), set_down], &message);
}

/// R4 of Issue 283, aboard.
#[test]
fn a_load_refuses_aboard_what_cannot_be() {
    let (mut core, coil) = aboard_with_lamp();
    // Down beside the coil, still aboard: only being aboard is against a take or a drop.
    go(&mut core, &coil);
    let save = text(&core);
    let aboard = CommandError::Aboard.to_string();
    let took = PlayerFact::Took { item: id(COIL) };
    assert_refused(&save, &[took], &aboard);
    let dropped = PlayerFact::Dropped {
        item: id(LAMP),
        parent: id(CAMP),
        position: coil.clone(),
    };
    assert_refused(&save, &[dropped], &aboard);
    let consulted = PlayerFact::Consulted { market: id(MARKET) };
    assert_refused(&save, &[consulted], &aboard);
    let whole = waited(SEQUENCE);
    let took_off = PlayerFact::TookOff {
        to: higher(&coil, 1.5),
    };
    assert_refused(&save, &[whole.clone(), took_off], &aboard);

    let set_down = |site: &str, position: &Position| PlayerFact::SetDown {
        site: id(site),
        position: position.clone(),
        fuel: 40,
    };
    let good = set_down(CAMP, &coil);
    assert_follows(&save, &[whole.clone(), good.clone()]);
    assert_refused(&save, std::slice::from_ref(&good), CANNOT);
    let short = waited(GameTime(SEQUENCE.0 - 1));
    assert_refused(&save, &[short, good], CANNOT);
    let centre = set_down(CAMP, &higher(&coil, 0.0));
    let place = CommandError::NoSuchPlace.to_string();
    assert_refused(&save, &[whole.clone(), centre], &place);
    let elsewhere = Position {
        body: id(OTHER_MOON),
        ..coil.clone()
    };
    assert_refused(&save, &[whole.clone(), set_down(YARD, &elsewhere)], CANNOT);
    // What is no site of the body that the ship is at: one of another body, the body, a region,
    // something in a site, and the ship.
    let hut = format!("{CAMP}/hut");
    for site in [YARD, MOON, "auth:/rim/lode/pebble/r0-3-3", &hut, SHIP] {
        let message = CommandError::NoSuchSite(id(site)).to_string();
        assert_refused(&save, &[whole.clone(), set_down(site, &coil)], &message);
    }
}

/// R4 of Issue 283, the entity lines.
#[test]
fn a_load_refuses_a_line_of_a_ship_that_cannot_be() {
    let save = text(&ship_session());
    let mut lines = (1..).zip(save.lines());
    let (number, ship) = lines
        .find(|(_, line)| line.contains(r#""kind":"ship""#))
        .unwrap();
    let player = save.lines().nth(1).unwrap();
    assert!(player.contains(r#""kind":"player""#), "{player}");
    let refused = |save: String, line: usize, message: &str| match load_ship(&save).err() {
        Some(LoadError::Line {
            line: at,
            message: found,
        }) => assert!(
            at == line && found.contains(message),
            "{message}: {at}: {found}"
        ),
        other => panic!("{message}: {other:?}"),
    };
    let changed = |from: &str, to: &str| {
        assert!(ship.contains(from), "{ship}");
        save.replace(ship, &ship.replace(from, to))
    };
    // With the ID of the player, behind their line and before it.
    let order = "the entities are not in the order of their IDs";
    let taken = ship.replace(SHIP, PLAYER);
    let behind = with_line(&save, number, &[&taken]);
    refused(behind, number, order);
    let before = with_line(&save, 2, &[&taken, player]);
    let before = with_line(&before, number + 1, &[]);
    refused(before, 3, order);
    for other in ["gen:/rim/tern", "auth:/rim/tern/x", "auth:/zzz"] {
        refused(changed(SHIP, other), number, "is no ID of a ship");
    }
    let name = "is no plain name";
    refused(changed(r#""engine""#, r#""a/b""#), number, name);
    let second = ship.replace(SHIP, "auth:/rim/tern-2");
    let twice = with_line(&save, number, &[ship, &second]);
    refused(twice, number + 1, "there is a second line of the ship");
    // A fact of a take-off without the line.
    let none = with_line(&save, number, &[]);
    let took_off = none
        .lines()
        .position(|line| line.contains("took_off"))
        .unwrap()
        + 1;
    refused(none, took_off, &CommandError::NoShip.to_string());

    // What the facts do not lead to.
    let error = Some(LoadError::Facts { what: "ship" });
    assert_eq!(
        load_ship(&changed(r#""fuel":40"#, r#""fuel":39"#)).err(),
        error
    );
    assert_eq!(load_ship(&changed(YARD, CAMP)).err(), error);
    let (_, place) = ship.split_once(r#""place":"#).unwrap();
    let (place, _) = place.split_once(r#","modules""#).unwrap();
    assert_eq!(load_ship(&changed(place, r#""flown""#)).err(), error);
    // And a line without a take-off in the facts.
    let new = text(&ship_game());
    let flown = ship.replace(place, r#""flown""#);
    let with = with_line(&new, 2, &[new.lines().nth(1).unwrap(), &flown]);
    assert_eq!(load_ship(&with).err(), error);
    // The modules and the damage are what the line says.
    let other = changed(r#""hull":0"#, r#""hull":7"#);
    assert_eq!(text(&load_ship(&other).unwrap()), other);
}

/// [`WITH_SHIP`] with the pack of the ship changed, and these records of the first pack.
fn changed_ship(name: &str, world: &str, ship: &str) -> Setting {
    let packs: [(&str, &[(&str, &str)]); 2] = [
        (MANIFEST, &[("world.toml", world)]),
        (SHIP_MANIFEST, &[("ship.toml", ship)]),
    ];
    setting_of_packs(name, &packs)
}

/// A promoted ship stays in a game whose packs have changed, with the modules that it has. One
/// that no pack has now weighs and pushes nothing.
#[test]
fn a_promoted_ship_is_kept_in_a_changed_world() {
    let mut core = ship_game();
    take_off(&mut core);
    let save = text(&core);
    // The engine has another ID now.
    let renamed = SHIP_PACK.replace("\"engine\"", "\"motor\"");
    let setting = changed_ship("renamed-engine", PACK, &renamed);
    let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    assert_eq!(core.ship().unwrap().unwrap().modules, ["engine", "tank"]);
    let heavy = CommandError::TooHeavy(id(MOON));
    assert_eq!(land(&mut core, CAMP), Err(heavy));
    // No pack has a ship at all.
    let setting = setting_of("no-ship-pack", MANIFEST, &[("world.toml", PACK)]);
    let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    let ship = core.ship().unwrap().unwrap();
    assert!(ship.aboard());
    assert_eq!(
        core.entity(&id(SHIP)).unwrap().unwrap().kind,
        EntityKind::Ship
    );
    let lacks = CommandError::Lacks {
        body: id(MOON),
        field: "gm",
    };
    assert_eq!(land(&mut core, CAMP), Err(lacks));
    assert_eq!(
        text(&core),
        save.replace(header_of(&save), header_of(&text(&core)))
    );
}

/// ADR 0020, D12: the hull weighs nothing where no pack has the ship's record now.
#[test]
fn a_ship_whose_record_is_gone_has_a_hull_that_weighs_nothing() {
    let mut core = ship_game();
    take_off(&mut core);
    let save = text(&core);
    // Upwards the ship has 15 kN: at 1 m/s^2 it lifts 10 t at most, and its modules weigh 2 t.
    let heavy = SHIP_PACK.replace("mass = 1_000.0", "mass = 20_000.0");
    let setting = changed_ship("heavy-hull", PACK, &heavy);
    let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    assert_eq!(land(&mut core, CAMP), Err(CommandError::TooHeavy(id(MOON))));
    // The same records, the ship under another ID: none is the record of the saved ship.
    let renamed = heavy.replace(SHIP, "auth:/rim/skua");
    let setting = changed_ship("heavy-hull-renamed", PACK, &renamed);
    let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    land(&mut core, CAMP).unwrap();
}

fn header_of(save: &str) -> &str {
    save.lines().next().unwrap()
}

/// The ship of a save goes by the ID in its line, whatever ID the packs give their ship now.
#[test]
fn the_id_of_a_promoted_ship_wins_over_that_of_the_packs() {
    let mut core = ship_game();
    take_off(&mut core);
    let save = text(&core);
    let renamed = "auth:/rim/skua";
    let setting = changed_ship("renamed-ship", PACK, &SHIP_PACK.replace(SHIP, renamed));
    let (core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    assert_eq!(core.ship().unwrap().unwrap().id.as_str(), SHIP);
    assert_eq!(entity(&core, &id(SHIP)).kind, EntityKind::Ship);
    assert_eq!(core.entity(&id(renamed)), Ok(None));
}

/// ADR 0020, D17: the report has a line for the changed pack and none for the ship, which is in
/// the region of the site that it landed at.
#[test]
fn a_landed_ship_whose_site_is_gone_is_in_its_region() {
    let core = ship_session();
    let save = text(&core);
    let barn = "auth:/rim/lode/pebble-2/r0-3-3/barn";
    let setting = changed_ship("no-yard", PACK, &SHIP_PACK.replace(YARD, barn));
    let (core, differences) = load_changed(&setting, GeneratorSet::standard(), &save);
    let changed = matches!(&differences[..], [Difference::PackContent { id, .. }] if id == "ship");
    assert!(changed, "{differences:?}");
    assert_eq!(core.ship().unwrap().unwrap().site, Some(id(YARD)));
    let region = id("gen:/rim/lode/pebble-2/r0-3-3");
    assert_eq!(entity(&core, &id(SHIP)).parent, region);
    let there = core.contents(&region).unwrap();
    assert!(
        there.iter().any(|e| e.kind == EntityKind::Ship),
        "{there:?}"
    );
}

/// No save has a player's line and another with that ID. So where a changed pack gives the ID
/// that the saved player has to a ship, the game has no ship.
#[test]
fn a_ship_with_the_id_of_the_saved_player_is_none() {
    let mut core = ship_game();
    let ship = core.ship().unwrap().unwrap();
    go(&mut core, &ship.position);
    let save = text(&core);
    // The player record has another ID now, and the ship has the old one of the player.
    let world = PACK.replace(PLAYER, "auth:/rim/other");
    let pack = SHIP_PACK.replace(SHIP, PLAYER);
    let setting = changed_ship("ship-as-player", &world, &pack);
    let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    let taken = core.command(Command::TakeOff);
    let written = text(&core);
    assert_eq!(Core::load(setting, written.as_bytes()).err(), None);
    assert_eq!(taken, Err(CommandError::NoShip));
    assert_eq!(core.ship(), Ok(None));
    assert_eq!(core.landing_sites(), Ok(vec![]));
    assert_eq!(core.entity(&id(PLAYER)), Ok(None));
    let camp = core.contents(&id(CAMP)).unwrap();
    let near = core.nearby(100.0).unwrap();
    assert!(camp.iter().chain(&near).all(|e| e.kind != EntityKind::Ship));
}

/// ADR 0006, W6, for the ship: the game loads over a moon that is gone.
#[test]
fn a_ship_can_be_where_the_world_has_no_body() {
    let mut core = ship_game();
    take_off(&mut core);
    go(&mut core, &above_other_moon());
    let aboard = text(&core);
    land(&mut core, YARD).unwrap();
    let landed = text(&core);

    let world = without(PACK, &[("body", OTHER_MOON)]);
    let records: Vec<_> = SHIP_PACK.split("\n[[").collect();
    let gone = |record: &&str| record.contains(OTHER_MOON);
    let ship: Vec<_> = records.into_iter().filter(|r| !gone(r)).collect();
    let setting = changed_ship("no-moon", &world, &ship.join("\n[["));
    let load = |save| load_changed(&setting, GeneratorSet::standard(), save).0;
    let body = || CommandError::NoSuchBody(id(OTHER_MOON));

    let mut core = load(&aboard);
    let ship = core.ship().unwrap().unwrap();
    assert_eq!((ship.aboard(), &ship.position), (true, &above_other_moon()));
    // As a promoted item, it is given only where the world has its body.
    assert_eq!(core.entity(&id(SHIP)), Ok(None));
    assert_eq!(core.landing_sites(), Ok(vec![]));
    assert_eq!(
        land(&mut core, YARD),
        Err(CommandError::NoSuchSite(id(YARD)))
    );
    // Aboard, a step asks nothing of the body.
    assert_eq!(core.step(), Ok(vec![]));

    let mut core = load(&landed);
    let ship = core.ship().unwrap().unwrap();
    assert_eq!(ship.site, Some(id(YARD)));
    assert_eq!(core.command(Command::TakeOff), Err(body()));
}

/// What the calls of the W6 table need besides the ship: a lamp that feeds, a market with its
/// prompt, a line at the camp, money and an environment on the other moon.
fn around_the_ship() -> String {
    let environment = "gm = 4.5e6\nenvironment = { pressure = 6.0e4, oxygen = 0.2, \
                       temperature = 280.0, radiation = 0.0, toxicity = 0.0 }\n";
    let market = MARKET_PACK.split_once("[[market]]").unwrap().1;
    let news = include_str!("fixtures/saves/v1-narrator/pack/records/news.toml");
    let prompt = news.split_once("[[narrator_prompt]]").unwrap().1;
    let ship = SHIP_PACK.replace("gm = 4.5e6\n", environment);
    format!(
        r#"{ship}
# So that Lode is on the map, and `systems_near` has something to answer with.
[[system]]
id = "auth:/rim/lode"
position = [0.0, 0.0, 0.0]

[[item_kind]]
id = "hand-lamp"
feeds = true

[[player]]
id = "{PLAYER}"
money = 5

[[site]]
id = "auth:/rim/lode/pebble/r0-3-3/halt"
name = "Halt"
kind = "wild"
position = [0.2, 0.2]

[[line]]
id = "{LOOP}"
name = "Loop"
kind = "tram"
stops = ["{CAMP}", "auth:/rim/lode/pebble/r0-3-3/halt"]
minutes = 5
vehicles = 1
capacity = 4
fare = 1

[[market]]{market}
[[narrator_prompt]]{prompt}"#
    )
}

const LOOP: &str = "auth:/rim/lode/pebble/loop";

/// Checks that the command is refused with this and changes nothing.
fn assert_unchanged(core: &mut Core, command: Command, error: CommandError) {
    let before = text(core);
    assert_eq!(core.command(command.clone()), Err(error), "{command:?}");
    assert_eq!(text(core), before, "{command:?}");
}

/// The height of a ship over a body without terrain, where the radius is the ground.
fn above_the_radius(core: &Core) -> f64 {
    let here = &core.player().position;
    let radius = core.body(&here.body).unwrap().radius.unwrap();
    let distance = here.coordinates.iter().map(|x| x * x).sum::<f64>().sqrt();
    distance - radius
}

/// ADR 0006, W6: each command and method of a game whose player is on a body that the world does
/// not have, or that has no regions now, on foot with the ship elsewhere, on foot at the ship, and
/// aboard. Left out is `system_position`, which asks for no body.
#[test]
fn each_call_has_an_answer_where_the_world_has_no_regions_on_foot_and_aboard() {
    let pack = around_the_ship();
    let whole = changed_ship("ship-whole", PACK, &pack);
    let without_records = |naming: &str| {
        let kept: Vec<_> = pack.split("\n[[").filter(|r| !r.contains(naming)).collect();
        kept.join("\n[[")
    };
    let world = without(PACK, &[("body", OTHER_MOON)]);
    let gone = changed_ship("ship-gone", &world, &without_records(OTHER_MOON));
    // A site has to be in a region, so the yard goes too.
    let world = without_regions(OTHER_MOON);
    let bare = changed_ship("ship-bare", &world, &without_records(YARD));

    let [lamp, coil] = [id(LAMP), id(COIL)];
    let mut core = Core::new_game(whole.clone(), 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    buy(&mut core, LOOP, HALT).unwrap();
    fetch(&mut core, &lamp);
    fetch(&mut core, &coil);
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, &elsewhere());
    put(&mut core, &coil).unwrap();
    let away = text(&core);
    go(&mut core, &ship);
    core.command(Command::TakeOff).unwrap();
    go(&mut core, &above_other_moon());
    land(&mut core, YARD).unwrap();
    let ship = core.player().position.clone();
    fetch(&mut core, &coil);
    go(&mut core, &ship);
    put(&mut core, &coil).unwrap();
    let at_ship = text(&core);
    core.command(Command::TakeOff).unwrap();
    // The coil is in reach.
    go(&mut core, &ship);
    let flown = text(&core);

    let moon = id(OTHER_MOON);
    let no_body = || CommandError::NoSuchBody(id(OTHER_MOON));
    for (setting, has_body) in [(&gone, false), (&bare, true)] {
        for (save, at_the_ship, aboard) in [
            (&away, false, false),
            (&at_ship, true, false),
            (&flown, true, true),
        ] {
            let whole = load_changed(&whole, GeneratorSet::standard(), save).0;
            let (mut core, report) = load_changed(setting, GeneratorSet::standard(), save);
            // A ship can be at a body that has lost its regions, and flies on there.
            let flies = aboard && has_body;
            let line = Difference::PlayerBody { body: moon.clone() };
            assert_eq!(report.contains(&line), !flies);
            let here = core.player().position.clone();

            // As in the whole world.
            assert_eq!(core.player(), whole.player());
            assert_eq!((core.time(), core.facts()), (whole.time(), whole.facts()));
            assert_eq!(core.setting(), setting);
            assert_eq!(core.state_hash(), whole.state_hash());
            assert_eq!(core.condition(), whole.condition());
            let counted = [
                core.schedule_evaluations(),
                core.macro_ticks(),
                core.market_visits(),
            ];
            assert_eq!(counted, [0; 3]);
            let market = core.market(&id(MARKET));
            assert!(market.is_some());
            assert_eq!(market, whole.market(&id(MARKET)));
            assert!(core.line(&id(LOOP)).is_some());
            assert_eq!(core.line(&id(LOOP)), whole.line(&id(LOOP)));
            assert_eq!(core.money(), 4);
            assert!(core.ticket().is_some());
            assert_eq!(core.ticket(), whole.ticket());
            let departures = core.departures(&id(CAMP), 2);
            assert_eq!(departures.len(), 2);
            assert_eq!(departures, whole.departures(&id(CAMP), 2));
            let vehicle = core.vehicle(&id(LOOP), 0, core.time()).unwrap();
            assert!(vehicle.as_ref().unwrap().position.is_some());
            assert_eq!(Ok(vehicle), whole.vehicle(&id(LOOP), 0, whole.time()));
            assert_eq!(core.entity(&id(HUT)), whole.entity(&id(HUT)));
            assert_eq!(core.contents(&id(HUT)), whole.contents(&id(HUT)));
            assert_eq!(core.contents(&id(PLAYER)), whole.contents(&id(PLAYER)));

            // What asks the packs for the body.
            assert_eq!(core.environment(&moon).is_some(), has_body);
            assert_eq!(core.body(&moon).is_some(), has_body);
            let bodies = core.system(&id("auth:/rim/lode")).len();
            assert_eq!(bodies, 1 + usize::from(has_body));
            assert!(!whole.species(&moon).unwrap().is_empty());
            assert_eq!(core.species(&moon), Ok(vec![]));
            assert!(whole.biome(&moon, [0.0, 0.0, 1.0]).unwrap().is_some());
            assert_eq!(core.biome(&moon, [0.0, 0.0, 1.0]), Ok(None));
            let region = whole.region(&here).unwrap();
            let herds = whole.herds(&region).unwrap();
            assert!(!herds.is_empty());
            assert_eq!(core.herds(&region), Ok(vec![]));
            assert_eq!(core.population(&region, &herds[0].species), Ok(0));

            // What asks for the ground there, or for the body as a whole.
            assert_eq!(core.region(&here), None);
            assert_eq!(core.ground(&here), Ok(None));
            assert_eq!(
                core.grounds(&here.body, &[here.coordinates]),
                Ok(vec![None])
            );
            let gravity = if flies {
                whole.gravity()
            } else {
                Err(no_body())
            };
            assert_eq!(core.gravity(), gravity);
            let height = core.flight().unwrap().map(|flight| flight.height);
            if flies {
                let found = height.flatten().unwrap();
                assert!((found - above_the_radius(&core)).abs() < 1.0e-9, "{found}");
            } else {
                assert_eq!(height, aboard.then_some(None));
            }
            let error = if has_body {
                SkyError::NoOrigin(id("auth:/rim/lode"))
            } else {
                SkyError::NoSuchBody(moon.clone())
            };
            assert_eq!(core.sky(), Err(error.clone()));
            assert_eq!(sky(core.setting(), &here, core.time()), Err(error));
            let trip = TripError::NoSuchBody(moon.clone());
            assert_eq!(core.trip(&id(CAMP)), Err(trip));
            let trip = TripError::NoSuchSite(id(YARD));
            assert_eq!(core.trip(&id(YARD)), Err(trip));

            // The ship.
            let ship = core.ship().unwrap().unwrap();
            assert_eq!(Ok(Some(&ship)), whole.ship().as_ref().map(Option::as_ref));
            assert_eq!(ship.aboard(), aboard);
            let sites = core.landing_sites().unwrap();
            let in_the_whole = whole.landing_sites().unwrap();
            assert!(!in_the_whole.is_empty());
            assert_eq!(sites, if at_the_ship { vec![] } else { in_the_whole });
            let found = core.entity(&id(SHIP)).unwrap();
            let expected = if at_the_ship {
                has_body.then(|| (moon.clone(), ship.position.clone()))
            } else {
                Some((id(CAMP), ship.position.clone()))
            };
            assert_eq!(found.map(|e| (e.parent, e.position)), expected);
            let near = core.nearby(10_000.0).unwrap();
            let near: Vec<_> = near.into_iter().map(|e| e.id).collect();
            let mut expected = vec![];
            if has_body {
                expected.push(coil.clone());
                expected.extend(at_the_ship.then(|| id(SHIP)));
            }
            assert_eq!(near, expected);
            // They are directly in the body, which has no regions.
            let there = core.contents(&moon).unwrap();
            let there: Vec<_> = there.into_iter().map(|e| e.id).collect();
            assert_eq!(there, expected);

            // The map asks the player's system, which is there, and not the body.
            let near = core.systems_near(20.0).unwrap();
            assert_eq!(near.len(), 1, "{near:?}");
            assert_eq!(Ok(near), whole.systems_near(20.0));
            // The moon has settlements in the whole world, so ports.
            assert!(!whole.ports(&moon).unwrap().is_empty());
            assert_eq!(core.ports(&moon), Ok(vec![]));
            // A plan asks for the body to go to, and for the ship's, not for the player on foot.
            let to_moon = match (has_body, at_the_ship) {
                (false, _) => Err(no_body()),
                (true, true) => Err(CommandError::AlreadyThere(moon.clone())),
                (true, false) => Ok(IN_SYSTEM),
            };
            assert_eq!(core.jump_plan(&moon).map(|plan| plan.time), to_moon);
            let to_pebble = if at_the_ship {
                Ok(IN_SYSTEM)
            } else {
                Err(CommandError::AlreadyThere(id(MOON)))
            };
            assert_eq!(core.jump_plan(&id(MOON)).map(|plan| plan.time), to_pebble);
            assert_eq!(core.jump_goals(), Err(CommandError::NoJumpDrive));

            // A provider has nothing for a game that was loaded.
            let before = text(&core);
            assert_eq!(core.pump(), []);
            let fake = FakeProvider::from_transcript(TRANSCRIPT).unwrap();
            core.set_provider(Some(Box::new(fake)));
            assert_eq!(core.pump(), []);
            assert_eq!(text(&core), before);

            // What is refused.
            let aboard_or = |on_foot| {
                if aboard {
                    CommandError::Aboard
                } else {
                    on_foot
                }
            };
            let take_off = aboard_or(if at_the_ship {
                no_body()
            } else {
                CommandError::TooFarFromShip
            });
            let land_at = |site| {
                if aboard {
                    CommandError::NoSuchSite(id(site))
                } else {
                    CommandError::NotAboard
                }
            };
            // Beside a ship that stands on such a body the world has no settlement for it.
            let fit = aboard_or(if at_the_ship {
                CommandError::NotAtSettlement
            } else {
                CommandError::TooFarFromShip
            });
            assert_eq!(core.refit_plan(0, ""), Err(fit.clone()));
            let item = || lamp.clone();
            let consult = |market| Command::ConsultNarrator { market: id(market) };
            let to = here.clone();
            let mut refused = vec![
                (refit_command(0, ""), fit),
                (Command::Drop { item: item() }, aboard_or(no_body())),
                (Command::UseAnomaly, aboard_or(CommandError::NoAnomaly)),
                (
                    consult(MARKET),
                    aboard_or(CommandError::NotAtMarket(id(MARKET))),
                ),
                (consult(HUT), aboard_or(CommandError::NoSuchMarket(id(HUT)))),
                (Command::TakeOff, take_off),
                (Command::Land { site: id(YARD) }, land_at(YARD)),
                (Command::Land { site: id(CAMP) }, land_at(CAMP)),
                (
                    Command::Travel { to: id(CAMP) },
                    aboard_or(CommandError::Trip(TripError::NoSuchBody(moon.clone()))),
                ),
                (
                    Command::Travel { to: id(YARD) },
                    aboard_or(CommandError::Trip(TripError::NoSuchSite(id(YARD)))),
                ),
                (
                    Command::BuyTicket {
                        line: id(LOOP),
                        to: id(HALT),
                    },
                    aboard_or(CommandError::TicketHeld(id(LOOP))),
                ),
            ];
            let jump_to = |body: &str| Command::JumpTo { body: id(body) };
            match to_moon {
                Err(error) if aboard => refused.push((jump_to(OTHER_MOON), error)),
                _ => refused.push((jump_to(OTHER_MOON), CommandError::NotAboard)),
            }
            if !aboard {
                refused.push((jump_to(MOON), CommandError::NotAboard));
            }
            if aboard || !has_body {
                let error = aboard_or(CommandError::NoSuchItem(coil.clone()));
                refused.push((Command::Take { item: coil.clone() }, error));
            }
            if !flies {
                refused.push((Command::Teleport { to }, no_body()));
            }
            for (command, error) in refused {
                assert_unchanged(&mut core, command, error);
            }
            assert_eq!(core.throw(item(), 0.0, 1.0), Err(aboard_or(no_body())));
            assert_eq!(core.attack(None, 0.0, 1.0), Err(aboard_or(no_body())));
            assert_eq!(text(&core), before);

            // A jump leads away, also from a body that is gone.
            if aboard {
                let (mut jumped, _) = load_changed(setting, GeneratorSet::standard(), save);
                jumped.command(jump_to(MOON)).unwrap();
                assert_eq!(jumped.player().position.body, id(MOON));
            }

            // What works.
            core.set_move_input([0.0, 1.0], 0.0);
            core.set_flight_input(AWAY);
            core.jump();
            if aboard {
                assert_eq!(core.step(), Ok(vec![]));
                // The ship holds still where its body is gone.
                assert_eq!(core.player().position != here, flies);
            } else {
                assert_eq!(core.step(), Err(no_body()));
                assert_eq!(text(&core), before);
                if has_body {
                    let taken = Event::ItemTaken { item: coil.clone() };
                    assert_eq!(take(&mut core, &coil), Ok(vec![taken]));
                }
            }
            wait(&mut core, 5);
            let duration = LEAST_SLEEP;
            core.command(Command::Sleep { duration }).unwrap();
            let used = Event::ItemUsed { item: item() };
            let eaten = core.command(Command::Use { item: item() });
            assert_eq!(eaten, Ok(vec![used]));
            load_changed(setting, GeneratorSet::standard(), &text(&core));
            // A teleport to a body with regions leads away, with the ship if aboard.
            let start = Position {
                body: id(MOON),
                coordinates: [900.0, 900.0, 900.0],
            };
            go(&mut core, &start);
            assert_eq!(core.ship().unwrap().unwrap().aboard(), aboard);
        }
    }

    // A market that the packs have, and no prompt for it.
    let world = without(PACK, &[("body", OTHER_MOON)]);
    let setting = setting_of_packs(
        "no-prompt-there",
        &[
            (MANIFEST, &[("world.toml", &world)]),
            (MARKET_MANIFEST, &[("market.toml", MARKET_PACK)]),
        ],
    );
    let save = text(&session_on_the_other_moon());
    let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &save);
    let market = id(MARKET);
    let command = Command::ConsultNarrator { market };
    assert_unchanged(&mut core, command, CommandError::NoPrompt);
}

/// The sample save of format 1 with an item lying on a generated planet, another taken there, and
/// the ship landed on a generated moon.
const GENERATED_GOLDEN: &str = include_str!("../../../golden/saves/v1-generated.jsonl");

/// [`WITH_SHIP`] with generated systems.
static WITH_GENERATED: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-generated/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

const GEN_PLANET: &str = "gen:/rim/s0-1/planet-1";
const GEN_MOON: &str = "gen:/rim/s0-1/planet-1-moon-1";
/// A settlement on that moon.
const MOON_SITE: &str = "gen:/rim/s0-1/planet-1-moon-1/r4-114-114/site-3";
/// A house of a settlement on that planet, and two items of other houses of it.
const PLANET_HOUSE: &str = "gen:/rim/s0-1/planet-1/r0-0-773/site-2/house-1";
const PLANET_LAMP: &str = "gen:/rim/s0-1/planet-1/r0-0-773/site-2/house-5/locker-1/item-1";
const PLANET_WIRE: &str = "gen:/rim/s0-1/planet-1/r0-0-773/site-2/house-2/item-1";

/// The session that made `golden/saves/v1-generated.jsonl`: a new game, a take-off from the camp,
/// a teleport aboard over a generated moon, a landing at a settlement there, two items taken from
/// houses of a generated planet, one of them dropped in a third house, and a wait of 30 days.
fn generated_session() -> Core {
    let mut core = Core::new_game(WITH_GENERATED.clone(), 7).unwrap();
    take_off(&mut core);
    let over = Position {
        body: id(GEN_MOON),
        coordinates: [0.0, 0.0, 438_000.0],
    };
    go(&mut core, &over);
    land(&mut core, MOON_SITE).unwrap();
    fetch(&mut core, &id(PLANET_LAMP));
    fetch(&mut core, &id(PLANET_WIRE));
    let house = entity(&core, &id(PLANET_HOUSE)).position;
    go(&mut core, &house);
    put(&mut core, &id(PLANET_LAMP)).unwrap();
    wait(&mut core, 30 * GameTime::DAY.0);
    core
}

/// AGENTS.md, rule 7, for what a game holds on a generated body.
#[test]
fn the_sample_save_on_a_generated_body_loads_and_holds_the_session() {
    let load = Core::load(WITH_GENERATED.clone(), GENERATED_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(GENERATED_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(GENERATED_GOLDEN));

    let lamp = entity(&core, &id(PLANET_LAMP));
    assert_eq!(lamp.parent, id(PLANET_HOUSE));
    assert_eq!(lamp.position.body, id(GEN_PLANET));
    assert_eq!(lamp.position, core.player().position);
    assert!(core.contents(&id(PLANET_HOUSE)).unwrap().contains(&lamp));
    assert_eq!(core.player().carried, BTreeSet::from([id(PLANET_WIRE)]));

    let ship = core.ship().unwrap().unwrap();
    assert_eq!(ship.site, Some(id(MOON_SITE)));
    assert_eq!(ship.position.body, id(GEN_MOON));
}

/// The text of a save with the fact lines as they would be had the core written no `endured`:
/// without those lines, with the waits that they keep apart as one, and numbered anew.
fn without_endured(save: &str) -> String {
    let mut lines = Vec::new();
    let mut facts: Vec<(u64, serde_json::Value)> = Vec::new();
    for line in save.lines() {
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(line) else {
            panic!("{line}");
        };
        let Some(fact) = value.get_mut("fact") else {
            lines.push(line.to_owned());
            continue;
        };
        if fact["kind"].get("endured").is_some() {
            continue;
        }
        let duration = |kind: &serde_json::Value| kind["waited"]["duration"].as_u64();
        if let Some(more) = duration(&fact["kind"])
            && let Some((_, last)) = facts.last_mut()
            && let Some(before) = duration(&last["kind"])
        {
            last["kind"]["waited"]["duration"] = (before + more).into();
            continue;
        }
        let time = fact["time"].as_u64().unwrap();
        facts.push((time, fact.take()));
    }
    for (seq, (time, fact)) in facts.iter().enumerate() {
        let (cause, kind) = (&fact["cause"], &fact["kind"]);
        lines.push(format!(
            r#"{{"fact":{{"seq":{seq},"time":{time},"cause":{cause},"kind":{kind}}}}}"#
        ));
    }
    lines.join("\n") + "\n"
}

/// The values of each JSON line, whatever the order of their keys.
fn values(save: &str) -> Vec<serde_json::Value> {
    let lines = save.lines().map(serde_json::from_str);
    lines.collect::<Result<_, _>>().unwrap()
}

/// As `the_session_makes_the_sample_save`. The sample is older than `endured`, and its session is
/// on generated bodies that harm: but for those facts it is written as then.
#[test]
fn the_session_makes_the_sample_save_on_a_generated_body() {
    let core = generated_session();
    let written = text(&core);
    assert!(written.contains(r#""endured""#), "{written}");
    let then = written_now(GENERATED_GOLDEN);
    assert_eq!(values(&without_endured(&written)), values(&then));
    let replayed = Core::replay(WITH_GENERATED.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written);
}

/// A `system` generator of another version, whose bodies have no regions.
struct NoRegions;

impl Generator for NoRegions {
    fn name(&self) -> &'static str {
        "system"
    }

    fn version(&self) -> u32 {
        2
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let made = GeneratorSet::standard().generate(world_seed, parent, params)?;
        let Content::System(mut bodies) = made else {
            panic!("{made:?}");
        };
        for body in &mut bodies {
            body.region_grid = None;
        }
        Ok(Content::System(bodies))
    }
}

/// Issue 290: ADR 0006, W6, for a generated body that the player is on, which is gone or has no
/// regions now. Left out is `system_position`, which asks for no body.
#[test]
fn each_call_has_an_answer_where_a_generated_body_is_gone_or_has_no_regions() {
    // With a suit, without which the take-off from the moon would kill the player.
    let worn = id(&format!("{HUT}/suit"));
    let pack = format!(
        "{}\n[[item_kind]]\nid = 'suit'\nname = 'Suit'\n\
         protects = ['oxygen', 'temperature', 'radiation', 'toxins']\n\
         [[item]]\nid = '{worn}'\nkind = 'suit'\nposition = [2.0, -1.0]\n",
        around_the_ship()
    );
    let galaxy = include_str!("fixtures/saves/v1-generated/pack/records/galaxy.toml");
    let whole = setting_of_packs(
        "generated-whole",
        &[
            (MANIFEST, &[("world.toml", PACK)]),
            (SHIP_MANIFEST, &[("ship.toml", &pack)]),
            (
                include_str!("fixtures/saves/v1-generated/pack/pack.toml"),
                &[("galaxy.toml", galaxy)],
            ),
        ],
    );
    let without_grid = changed_ship("generated-without-grid", PACK, &pack);

    let [lamp, coil] = [id(LAMP), id(COIL)];
    let start = || {
        let mut core = Core::new_game(whole.clone(), 7).unwrap();
        fetch(&mut core, &worn);
        fetch(&mut core, &lamp);
        fetch(&mut core, &coil);
        core
    };
    let mut core = start();
    let house = entity(&core, &id(PLANET_HOUSE)).position;
    go(&mut core, &house);
    put(&mut core, &coil).unwrap();
    let away = text(&core);
    let mut core = start();
    take_off(&mut core);
    let over = Position {
        body: id(GEN_MOON),
        coordinates: [0.0, 0.0, 438_000.0],
    };
    go(&mut core, &over);
    land(&mut core, MOON_SITE).unwrap();
    let ship = core.player().position.clone();
    put(&mut core, &coil).unwrap();
    let at_ship = text(&core);
    core.command(Command::TakeOff).unwrap();
    // The coil is in reach.
    go(&mut core, &ship);
    let flown = text(&core);

    for (setting, has_body) in [(&without_grid, false), (&whole, true)] {
        let generators = || {
            let mut set = GeneratorSet::standard();
            if has_body {
                set.insert(Box::new(NoRegions));
            }
            set
        };
        for (save, at_the_ship, aboard) in [
            (&away, false, false),
            (&at_ship, true, false),
            (&flown, true, true),
        ] {
            let whole = load_changed(&whole, GeneratorSet::standard(), save).0;
            let (mut core, report) = load_changed(setting, generators(), save);
            let here = core.player().position.clone();
            let body = here.body.clone();
            let flies = aboard && has_body;
            let line = Difference::PlayerBody { body: body.clone() };
            assert_eq!(report.contains(&line), !flies);
            let no_body = || CommandError::NoSuchBody(body.clone());

            // As in the whole world.
            assert_eq!(core.player(), whole.player());
            assert_eq!((core.time(), core.facts()), (whole.time(), whole.facts()));
            assert_eq!(core.state_hash(), whole.state_hash());
            assert_eq!(core.condition(), whole.condition());
            assert_eq!(core.setting(), setting);
            let counted = [
                core.schedule_evaluations(),
                core.macro_ticks(),
                core.market_visits(),
            ];
            assert_eq!(counted, [0; 3]);
            assert!(core.market(&id(MARKET)).is_some());
            assert_eq!(core.market(&id(MARKET)), whole.market(&id(MARKET)));
            assert_eq!(core.line(&id(LOOP)), whole.line(&id(LOOP)));
            assert_eq!((core.money(), whole.money()), (5, 5));
            assert_eq!((core.ticket(), whole.ticket()), (None, None));
            // A generated line of the body, which the whole world has and this one has not.
            let ports = whole.ports(&body).unwrap();
            let number = ports[1].id.slot().strip_prefix("port-").unwrap();
            let generated = body.child(&format!("line-{number}")).unwrap();
            assert!(whole.line(&generated).is_some());
            assert_eq!(core.line(&generated), None);
            let departures = core.departures(&id(CAMP), 2);
            assert_eq!(departures, whole.departures(&id(CAMP), 2));
            let vehicle = core.vehicle(&id(LOOP), 0, core.time());
            assert_eq!(vehicle, whole.vehicle(&id(LOOP), 0, whole.time()));
            assert_eq!(core.entity(&id(HUT)), whole.entity(&id(HUT)));
            assert_eq!(core.contents(&id(PLAYER)), whole.contents(&id(PLAYER)));

            // What asks for the body, the ground there or the sky.
            assert_eq!(core.environment(&body).is_some(), has_body);
            assert_eq!(core.body(&body).is_some(), has_body);
            let bodies = core.system(&id("gen:/rim/s0-1"));
            assert_eq!(bodies.iter().any(|found| found.id == body), has_body);
            assert_eq!(bodies.is_empty(), !has_body);
            assert_eq!(core.region(&here), None);
            assert_eq!(core.ground(&here), Ok(None));
            assert_eq!(
                core.grounds(&here.body, &[here.coordinates]),
                Ok(vec![None])
            );
            let gravity = if flies {
                whole.gravity()
            } else {
                Err(no_body())
            };
            assert_eq!(core.gravity(), gravity);
            let height = core.flight().unwrap().map(|flight| flight.height);
            if flies {
                let found = height.flatten().unwrap();
                assert!((found - above_the_radius(&core)).abs() < 1.0e-9, "{found}");
            } else {
                assert_eq!(height, aboard.then_some(None));
            }
            let gone = SkyError::NoSuchBody(body.clone());
            let error = if has_body {
                SkyError::Lacks {
                    body: body.clone(),
                    field: "region_grid",
                }
            } else {
                gone.clone()
            };
            if flies {
                assert!(!core.sky().unwrap().is_empty());
            } else {
                assert_eq!(core.sky(), Err(error));
            }
            assert_eq!(sky(core.setting(), &here, core.time()), Err(gone));
            // Issue 379: no wildlife there, no way from there to a site of a pack, and no
            // generated site to go to.
            assert!(whole.biome(&body, here.coordinates).unwrap().is_some());
            assert_eq!(core.species(&body), Ok(vec![]));
            assert_eq!(core.biome(&body, here.coordinates), Ok(None));
            // Nothing lives on this moon in the whole world either.
            assert_eq!(whole.species(&body), Ok(vec![]));
            let region = whole.region(&here).unwrap();
            assert_eq!(core.herds(&region), Ok(vec![]));
            let species = body.child("species-1").unwrap();
            assert_eq!(core.population(&region, &species), Ok(0));
            let trip = TripError::NoSuchBody(body.clone());
            assert_eq!(core.trip(&id(CAMP)), Err(trip));
            let trip = TripError::NoSuchSite(id(MOON_SITE));
            assert_eq!(core.trip(&id(MOON_SITE)), Err(trip));

            // The ship.
            let ship = core.ship().unwrap().unwrap();
            assert_eq!(Ok(Some(&ship)), whole.ship().as_ref().map(Option::as_ref));
            assert_eq!(ship.aboard(), aboard);
            let sites = core.landing_sites().unwrap();
            let in_the_whole = whole.landing_sites().unwrap();
            assert_eq!(sites, if at_the_ship { vec![] } else { in_the_whole });
            let found = core.entity(&id(SHIP)).unwrap();
            let expected = if at_the_ship {
                has_body.then(|| (body.clone(), ship.position.clone()))
            } else {
                Some((id(CAMP), ship.position.clone()))
            };
            assert_eq!(found.map(|e| (e.parent, e.position)), expected);
            let mut expected = vec![];
            if has_body {
                expected.push(coil.clone());
                expected.extend(at_the_ship.then(|| id(SHIP)));
            }
            let near = core.nearby(10_000.0).unwrap();
            let near: Vec<_> = near.into_iter().map(|e| e.id).collect();
            assert_eq!(near, expected);
            let there = core.contents(&body).unwrap();
            let there: Vec<_> = there.into_iter().map(|e| e.id).collect();
            assert_eq!(there, expected);

            // The map asks the player's system, which is gone without the grid.
            if has_body {
                let near = core.systems_near(20.0).unwrap();
                assert!(!near.is_empty());
                assert_eq!(Ok(near), whole.systems_near(20.0));
            } else {
                assert_eq!(core.systems_near(20.0), Err(MapError::NotOnMap));
            }
            assert!(!whole.ports(&body).unwrap().is_empty());
            assert_eq!(core.ports(&body), Ok(vec![]));
            // A plan asks for the body to go to, and for the ship's, not for the player on foot.
            let planet = id(GEN_PLANET);
            // The planet of the moon: from the camp, the ship is in another system.
            let to_planet = match (has_body, at_the_ship) {
                (false, _) => Err(CommandError::NoSuchBody(planet.clone())),
                (true, true) => Ok(IN_SYSTEM),
                (true, false) => Err(CommandError::NoJumpDrive),
            };
            assert_eq!(core.jump_plan(&planet).map(|plan| plan.time), to_planet);
            let to_pebble = if at_the_ship {
                Err(CommandError::NoJumpDrive)
            } else {
                Err(CommandError::AlreadyThere(id(MOON)))
            };
            assert_eq!(core.jump_plan(&id(MOON)).map(|plan| plan.time), to_pebble);
            assert_eq!(core.jump_goals(), Err(CommandError::NoJumpDrive));

            // A provider has nothing for a game that was loaded.
            let before = text(&core);
            let fake = FakeProvider::from_transcript(TRANSCRIPT).unwrap();
            core.set_provider(Some(Box::new(fake)));
            assert_eq!(core.pump(), []);
            assert_eq!(text(&core), before);

            // What is refused.
            let aboard_or = |on_foot| {
                if aboard {
                    CommandError::Aboard
                } else {
                    on_foot
                }
            };
            let take_off = aboard_or(if at_the_ship {
                no_body()
            } else {
                CommandError::TooFarFromShip
            });
            let land_at = |site| {
                if aboard {
                    CommandError::NoSuchSite(id(site))
                } else {
                    CommandError::NotAboard
                }
            };
            // Beside a ship that stands on such a body the world has no settlement for it.
            let fit = aboard_or(if at_the_ship {
                CommandError::NotAtSettlement
            } else {
                CommandError::TooFarFromShip
            });
            assert_eq!(core.refit_plan(0, ""), Err(fit.clone()));
            let item = || lamp.clone();
            let consult = |market| Command::ConsultNarrator { market: id(market) };
            let to = here.clone();
            let mut refused = vec![
                (refit_command(0, ""), fit),
                (Command::Drop { item: item() }, aboard_or(no_body())),
                (Command::UseAnomaly, aboard_or(CommandError::NoAnomaly)),
                (
                    consult(MARKET),
                    aboard_or(CommandError::NotAtMarket(id(MARKET))),
                ),
                (consult(HUT), aboard_or(CommandError::NoSuchMarket(id(HUT)))),
                (Command::TakeOff, take_off),
                (
                    Command::Land {
                        site: id(MOON_SITE),
                    },
                    land_at(MOON_SITE),
                ),
                (Command::Land { site: id(CAMP) }, land_at(CAMP)),
                (
                    Command::BuyTicket {
                        line: id(LOOP),
                        to: id(HALT),
                    },
                    aboard_or(CommandError::NotAtStop(id(LOOP))),
                ),
                (
                    Command::BuyTicket {
                        line: generated.clone(),
                        to: id(HALT),
                    },
                    aboard_or(CommandError::NoSuchLine(generated.clone())),
                ),
            ];
            let travel = |site: &str, error| {
                let command = Command::Travel { to: id(site) };
                (command, aboard_or(CommandError::Trip(error)))
            };
            refused.push(travel(CAMP, TripError::NoSuchBody(body.clone())));
            let gone = TripError::NoSuchSite(id(MOON_SITE));
            refused.push(travel(MOON_SITE, gone));
            let jump_to = |body: &str| Command::JumpTo { body: id(body) };
            match to_planet {
                Err(error) if aboard => refused.push((jump_to(GEN_PLANET), error)),
                Err(_) => refused.push((jump_to(GEN_PLANET), CommandError::NotAboard)),
                Ok(_) if !aboard => refused.push((jump_to(GEN_PLANET), CommandError::NotAboard)),
                Ok(_) => {}
            }
            if aboard || !has_body {
                let error = aboard_or(CommandError::NoSuchItem(coil.clone()));
                refused.push((Command::Take { item: coil.clone() }, error));
            }
            if !flies {
                refused.push((Command::Teleport { to }, no_body()));
            }
            for (command, error) in refused {
                assert_unchanged(&mut core, command, error);
            }
            assert_eq!(core.throw(item(), 0.0, 1.0), Err(aboard_or(no_body())));
            assert_eq!(core.attack(None, 0.0, 1.0), Err(aboard_or(no_body())));
            assert_eq!(text(&core), before);

            // A jump inside the system works where the ship's body is there.
            if aboard && has_body {
                let (mut jumped, _) = load_changed(setting, generators(), save);
                jumped.command(jump_to(GEN_PLANET)).unwrap();
                assert_eq!(jumped.player().position.body, planet);
            }

            // The live level, and what works.
            core.set_move_input([0.0, 1.0], 0.0);
            core.set_flight_input(AWAY);
            core.jump();
            if aboard {
                assert_eq!(core.step(), Ok(vec![]));
                // The ship holds still where its body is gone.
                assert_eq!(core.player().position != here, flies);
            } else {
                assert_eq!(core.step(), Err(no_body()));
                assert_eq!(text(&core), before);
                if has_body {
                    let taken = Event::ItemTaken { item: coil.clone() };
                    assert_eq!(take(&mut core, &coil), Ok(vec![taken]));
                }
            }
            wait(&mut core, 5);
            let duration = LEAST_SLEEP;
            core.command(Command::Sleep { duration }).unwrap();
            let used = Event::ItemUsed { item: item() };
            let eaten = core.command(Command::Use { item: item() });
            assert_eq!(eaten, Ok(vec![used]));
            load_changed(setting, generators(), &text(&core));
            // A teleport to a body with regions leads away, with the ship if aboard.
            let start = Position {
                body: id(MOON),
                coordinates: [900.0, 900.0, 900.0],
            };
            go(&mut core, &start);
            assert_eq!(core.ship().unwrap().unwrap().aboard(), aboard);
        }
    }
}

/// ADR 0006, W6, for a rider on a generated body that is gone or has no regions now.
#[test]
fn each_call_has_an_answer_on_a_ride_where_a_generated_body_is_gone_or_has_no_regions() {
    let galaxy = include_str!("fixtures/saves/v1-generated/pack/records/galaxy.toml");
    // The fare of a line over a planet is more than the sample's purse, and the ride would kill
    // a rider without a suit.
    let worn = id(&format!("{HUT}/suit"));
    let records = format!(
        "{}\n[[item_kind]]\nid = 'suit'\nname = 'Suit'\n\
         protects = ['oxygen', 'temperature', 'radiation', 'toxins']\n\
         [[item]]\nid = '{worn}'\nkind = 'suit'\nposition = [2.0, -1.0]\n",
        RIDE_PACK.replace("money = 500", "money = 1_000_000")
    );
    let base: [(&str, &[(&str, &str)]); 2] = [
        (MANIFEST, &[("world.toml", PACK)]),
        (RIDE_MANIFEST, &[("ride.toml", &records)]),
    ];
    let systems: (&str, &[(&str, &str)]) = (
        include_str!("fixtures/saves/v1-generated/pack/pack.toml"),
        &[("galaxy.toml", galaxy)],
    );
    let whole = setting_of_packs("ride-generated-whole", &[base[0], base[1], systems]);
    let without_grid = setting_of_packs("ride-generated-without-grid", &base);

    // On the generated planet, from the first stop of a line of it to the second.
    let planet = id(GEN_PLANET);
    let mut core = Core::new_game(whole.clone(), 7).unwrap();
    let ports = core.ports(&planet).unwrap();
    let number = ports[1].id.slot().strip_prefix("port-").unwrap();
    let line = planet.child(&format!("line-{number}")).unwrap();
    let stops = core.line(&line).unwrap().stops;
    let from = entity(&core, &stops[0]).position;
    fetch(&mut core, &worn);
    go(&mut core, &from);
    buy(&mut core, line.as_str(), stops[1].as_str()).unwrap();
    board(&mut core);
    let riding = text(&core);

    for (setting, has_body) in [(&without_grid, false), (&whole, true)] {
        let generators = || {
            let mut set = GeneratorSet::standard();
            if has_body {
                set.insert(Box::new(NoRegions));
            }
            set
        };
        let (mut core, report) = load_changed(setting, generators(), &riding);
        let body = planet.clone();
        let no_body = || CommandError::NoSuchBody(body.clone());
        assert!(report.contains(&Difference::PlayerBody { body: body.clone() }));

        // Without a way the rider is where they boarded.
        let here = core.player().position.clone();
        let ride = core.ride().expect("a ride");
        assert_eq!(ride.position, here);
        assert_at_the_end(&core, &from);
        assert_eq!(core.boarding(), Err(CommandError::Riding));

        // What asks for the player's place, or for their body.
        assert_eq!(core.gravity(), Err(no_body()));
        assert_eq!(core.flight(), Ok(None));
        assert_eq!(core.region(&here), None);
        assert_eq!(core.ground(&here), Ok(None));
        assert_eq!(core.grounds(&body, &[here.coordinates]), Ok(vec![None]));
        assert_eq!(core.environment(&body).is_some(), has_body);
        assert_eq!(core.species(&body), Ok(vec![]));
        assert_eq!(core.biome(&body, here.coordinates), Ok(None));
        let region = Core::new_game(whole.clone(), 7).unwrap().region(&from);
        let region = region.unwrap();
        assert_eq!(core.herds(&region), Ok(vec![]));
        let species = body.child("species-1").unwrap();
        assert_eq!(core.population(&region, &species), Ok(0));
        assert_eq!(core.ports(&body), Ok(vec![]));
        assert_eq!(core.line(&line), None);
        assert_eq!(core.nearby(10_000.0), Ok(vec![]));
        // The map asks the player's system, which is gone without the grid.
        let near = core.systems_near(20.0);
        if has_body {
            assert!(!near.unwrap().is_empty());
        } else {
            assert_eq!(near, Err(MapError::NotOnMap));
        }
        assert!(core.sky().is_err());

        // What is refused, before the world is asked.
        let [item, market] = [id(LAMP), id(MARKET)];
        for command in [
            Command::Teleport { to: here.clone() },
            Command::Take { item: item.clone() },
            Command::Drop { item: item.clone() },
            Command::UseAnomaly,
            Command::ConsultNarrator { market },
            Command::Board,
            Command::BuyTicket {
                line: line.clone(),
                to: stops[1].clone(),
            },
            Command::TakeOff,
            Command::Travel {
                to: stops[1].clone(),
            },
            refit_command(0, ""),
        ] {
            assert_unchanged(&mut core, command, CommandError::Riding);
        }
        assert_eq!(core.refit_plan(0, ""), Err(CommandError::Riding));
        assert_eq!(core.throw(item, 0.0, 1.0), Err(CommandError::Riding));
        assert_eq!(core.attack(None, 0.0, 1.0), Err(CommandError::Riding));

        // A live step works and the clock moves, and so does a wait, up to the arrival.
        let before = core.time();
        assert_eq!(core.step(), Ok(vec![]));
        assert!(core.time() > before);
        assert_eq!(core.player().position, here);
        // So does a sleep in the seat, up to just before the arrival, and then no more.
        let duration = GameTime(u64::MAX);
        core.command(Command::Sleep { duration }).unwrap();
        assert_eq!(core.player().position, here);
        assert_unchanged(&mut core, Command::Sleep { duration }, CommandError::Riding);
        assert_eq!(left(&core), 1);
        wait(&mut core, 1);
        assert_eq!(core.ride(), None);
        assert_ne!(core.player().position, here);
        assert_eq!(core.step(), Err(no_body()));
        load_changed(setting, generators(), &text(&core));
    }
}

/// Nothing that these visits to generated systems write outlives the next visit, so the save after
/// a hundred visits is that after one. The acceptance test of B4 compares a hundred visits with
/// ten.
#[test]
fn a_hundred_visits_to_generated_systems_leave_the_save_that_one_leaves() {
    let after = |systems: usize| {
        let mut core = generated_session();
        let cells = (0..16).flat_map(|i| (0..16).map(move |j| format!("gen:/rim/s{i}-{j}")));
        let bodies: Vec<_> = cells
            .filter_map(|system| {
                let bodies = core.system(&id(&system)).into_iter();
                bodies
                    .filter(|body| body.region_grid.is_some())
                    .map(|body| (body.id, body.radius.unwrap()))
                    .next()
            })
            .take(systems)
            .collect();
        assert_eq!(bodies.len(), systems);
        // From the last to the first, so both games end on the same body.
        for (body, radius) in bodies.into_iter().rev() {
            let coordinates = [radius, 0.0, 0.0];
            go(&mut core, &Position { body, coordinates });
            core.nearby(2_000.0).unwrap();
            core.sky().unwrap();
        }
        save(&core)
    };
    assert_eq!(after(100), after(1));
}

// -- flight (ADR 0020, "Flight in live steps") --------------------------------------

/// Thrust and turn on every axis, without assistance.
const AWAY: Input = Input {
    thrust: [1.0, 1.0, 1.0],
    turn: [1.0, 1.0, 1.0],
    assistance: false,
};

fn flight(core: &Core) -> FlightState {
    core.flight().unwrap().expect("the player is aboard")
}

/// The top of a ship with this attitude, along the axes of its body.
fn top([x, y, z, w]: [f64; 4]) -> [f64; 3] {
    [
        2.0 * (x * z + w * y),
        2.0 * (y * z - w * x),
        1.0 - 2.0 * (x * x + y * y),
    ]
}

/// Issue 291, A3.
#[test]
fn a_save_made_in_flight_loads_with_the_ship_there_and_at_rest() {
    let mut core = ship_game();
    take_off(&mut core);
    let fresh = flight(&core);
    core.set_flight_input(AWAY);
    for _ in 0..200 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    let flying = flight(&core);
    assert_ne!(flying.velocity, [0.0; 3]);
    assert_ne!(flying.attitude, fresh.attitude);
    let place = core.player().position.clone();
    assert_saved(&core);

    let saved = text(&core);
    let mut again = load_ship(&saved).unwrap();
    assert_eq!(text(&again), saved);
    assert_eq!(again.player().position, place);
    assert_eq!(again.ship().unwrap().unwrap().position, place);
    let loaded = flight(&again);
    assert_eq!(loaded.velocity, [0.0; 3]);
    assert!(loaded.assistance);
    // Level: its top points straight up.
    let distance = place.coordinates.iter().map(|x| x * x).sum::<f64>().sqrt();
    for (found, place) in top(loaded.attitude).into_iter().zip(place.coordinates) {
        assert!((found - place / distance).abs() < 1.0e-9);
    }
    // No input after a load: the ship stays.
    for _ in 0..100 {
        assert_eq!(again.step(), Ok(vec![]));
    }
    for (found, place) in again
        .player()
        .position
        .coordinates
        .into_iter()
        .zip(place.coordinates)
    {
        assert!((found - place).abs() < 1.0e-9);
    }
}

/// What a changed pack can leave a ship without. It then holds still, and the clock moves.
#[test]
fn a_ship_that_cannot_fly_after_a_pack_change_holds_still() {
    // A ship in the air over a third moon, which only this setting has.
    let third = "auth:/rim/lode/pebble-3";
    let more = format!(
        "{PACK}\n[[body]]\nid = \"{third}\"\nname = \"Pebble 3\"\nkind = \"moon\"\n\
         radius = 1_500.0\nregion_grid = 5\ngm = 2.25e6\n"
    );
    let with_third = changed_ship("third-moon", &more, SHIP_PACK);
    let mut core = Core::new_game(with_third.clone(), 7).unwrap();
    take_off(&mut core);
    let over_the_moon = text(&core);
    let coordinates = [0.0, 0.0, 2_500.0];
    go(
        &mut core,
        &Position {
            body: id(third),
            coordinates,
        },
    );
    let over_the_third = text(&core);

    // The engine and the tank have other IDs, and so has the ship: no mass is left.
    let weightless = SHIP_PACK
        .replace("\"engine\"", "\"motor\"")
        .replace("\"tank\"", "\"cistern\"")
        .replace(SHIP, "auth:/rim/skua");
    let no_gm = SHIP_PACK.replace("gm = 2.25e6\n", "");
    let no_thrust = SHIP_PACK.replace("thrust = 30_000.0\n", "");
    let lacks = CommandError::Lacks {
        body: id(MOON),
        field: "gm",
    };
    let gone = CommandError::NoSuchBody(id(third));
    for (name, pack, save, error, has_ground) in [
        (
            "body-gone",
            SHIP_PACK.to_owned(),
            &over_the_third,
            Some(gone),
            false,
        ),
        ("no-gm", no_gm, &over_the_moon, Some(lacks), true),
        ("no-thrust", no_thrust, &over_the_moon, None, true),
        ("no-mass", weightless, &over_the_moon, None, true),
    ] {
        assert!(pack != SHIP_PACK || name == "body-gone", "{name}");
        let setting = changed_ship(name, PACK, &pack);
        let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), save);
        let coordinates = core.player().position.coordinates;
        let squared: f64 = coordinates.iter().map(|x| x * x).sum();
        match error {
            Some(error) => assert_eq!(core.gravity(), Err(error), "{name}"),
            None => assert!((core.gravity().unwrap() - 2.25e6 / squared).abs() < 1.0e-9),
        }
        let (place, time) = (core.player().position.clone(), core.time());
        let before = flight(&core);
        assert_eq!(before.height.is_some(), has_ground, "{name}");
        core.set_flight_input(AWAY);
        for _ in 0..100 {
            assert_eq!(core.step(), Ok(vec![]), "{name}");
        }
        assert_eq!(core.player().position, place, "{name}");
        assert_eq!(core.time(), GameTime(time.0 + 100 * 24), "{name}");
        let after = flight(&core);
        assert_eq!(
            (after.velocity, after.attitude),
            ([0.0; 3], before.attitude),
            "{name}"
        );
    }
    // The same input moves the ship where the pack lacks nothing.
    let mut core = load_ship(&over_the_moon).unwrap();
    let place = core.player().position.clone();
    core.set_flight_input(AWAY);
    for _ in 0..100 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert_ne!(core.player().position, place);
}

// -- exposure ----------------------------------------------------------------

/// The setting of the sample save `golden/saves/v1-endured.jsonl`: both moons harm.
static WITH_ENDURED: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-endured/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// The things of that setting that protect.
const SUIT: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/suit";
const MASK: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/mask";

/// The session that made `golden/saves/v1-endured.jsonl`: a new game on a moon that harms, 6
/// minutes outside, the mask and the suit taken in the hut, the suit dropped outside and taken
/// again, a sleep, a take-off, a landing on the other moon, and there, with the suit dropped, half
/// an hour in the vacuum with the mask and two live steps.
fn endured_session() -> Core {
    let mut core = Core::new_game(WITH_ENDURED.clone(), 7).unwrap();
    wait(&mut core, HOUR / 10);
    fetch(&mut core, &id(MASK));
    fetch(&mut core, &id(SUIT));
    let lamp = entity(&core, &id(LAMP)).position;
    go(&mut core, &lamp);
    put(&mut core, &id(SUIT)).unwrap();
    take(&mut core, &id(SUIT)).unwrap();
    let duration = GameTime(6 * HOUR);
    core.command(Command::Sleep { duration }).unwrap();
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, &ship);
    core.command(Command::TakeOff).unwrap();
    let above = Position {
        body: id(OTHER_MOON),
        coordinates: [0.0, 0.0, 2_000.0],
    };
    go(&mut core, &above);
    let site = id("auth:/rim/lode/pebble-2/r0-3-3/yard");
    core.command(Command::Land { site }).unwrap();
    put(&mut core, &id(SUIT)).unwrap();
    wait(&mut core, HOUR / 2);
    for _ in 0..2 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    core
}

/// AGENTS.md, rule 7, for the fact `endured`.
#[test]
fn the_sample_save_with_a_harm_loads_and_holds_the_session() {
    let load = Core::load(WITH_ENDURED.clone(), ENDURED_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(ENDURED_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(ENDURED_GOLDEN));
    let c = core.condition();
    // The cold of the vacuum, which the mask does not keep off.
    let harms = [c.oxygen, c.temperature, c.radiation, c.toxins];
    assert_eq!((c.health, harms, c.dead), (79, [0, 30, 0, 0], false));
    assert_eq!(core.player().carried, BTreeSet::from([id(MASK)]));

    let endured = |health, harm: [u32; 4]| PlayerFact::Endured {
        health,
        oxygen: harm[0],
        temperature: harm[1],
        radiation: harm[2],
        toxins: harm[3],
    };
    let found: Vec<_> = core
        .facts()
        .iter()
        .filter_map(|fact| match fact.kind() {
            FactKind::Player(kind @ PlayerFact::Endured { .. }) => Some(kind.clone()),
            _ => None,
        })
        .collect();
    let point = HOUR;
    // In the hut, with the suit on the ground and then with it, and beside the ship without it.
    let expected = [
        endured(883 * point / 10, [0; 4]),
        endured(883 * point / 10, [0, 30, 2, 25]),
        endured(883 * point / 10, [0; 4]),
        endured(94 * point, [0, 30, 0, 0]),
    ];
    assert_eq!(found, expected);
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_harm() {
    let core = endured_session();
    assert_eq!(text(&core), written_now(ENDURED_GOLDEN));
    // The facts of the save: the two steps at the end are no facts of the running game yet.
    let load = Core::load(WITH_ENDURED.clone(), ENDURED_GOLDEN.as_bytes());
    let facts = load.unwrap_or_else(|e| panic!("{e}")).0.facts().to_vec();
    let replayed = Core::replay(WITH_ENDURED.clone(), 7, &facts).unwrap();
    assert_eq!(text(&replayed), written_now(ENDURED_GOLDEN));
    assert_eq!(replayed.state_hash(), core.state_hash());
}

// -- the jump (docs/adr/0020-ships-flight-and-the-drive.md) ------------------------------

const EMBER: &str = "auth:/rim/lode/ember";
const CRAG: &str = "auth:/rim/lode/crag";

/// The setting of the sample save with a jump: [`WITH_SHIP`], a star without regions, a small
/// moon, the motion of the bodies and a market.
static WITH_JUMP: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-jump/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

fn jump(core: &mut Core, body: &str) -> Result<Vec<Event>, CommandError> {
    core.command(Command::JumpTo { body: id(body) })
}

/// Saves, loads and saves again, and replays, in [`WITH_JUMP`].
fn assert_jumps_saved(core: &Core) {
    let saved = text(core);
    let (again, report) =
        Core::load(WITH_JUMP.clone(), saved.as_bytes()).unwrap_or_else(|e| panic!("{e}: {saved}"));
    assert_eq!(report.differences, []);
    assert_eq!(text(&again), saved);
    let replayed = Core::replay(WITH_JUMP.clone(), 7, again.facts());
    let replayed = replayed.unwrap_or_else(|e| panic!("{e}: {saved}"));
    for other in [again, replayed] {
        assert_eq!(other.state_hash(), core.state_hash(), "{saved}");
        assert_eq!(other.ship(), core.ship(), "{saved}");
        assert_eq!(other.player().position, core.player().position, "{saved}");
    }
}

proptest! {
    /// A4 and R1 of issue 292: a game with jumps, to a star too, and what is done between them.
    #[test]
    fn a_game_with_jumps_saves_loads_and_replays_the_same(acts in vec(0..10_u8, 0..12)) {
        let mut core = Core::new_game(WITH_JUMP.clone(), 7).unwrap();
        for act in acts {
            // A refusal changes nothing, and most acts can be refused.
            match act {
                0 => {
                    let ship = core.ship().unwrap().unwrap();
                    go(&mut core, &ship.position);
                    _ = core.command(Command::TakeOff);
                }
                1 => _ = land(&mut core, CAMP).or_else(|_| land(&mut core, YARD)),
                2 => _ = jump(&mut core, MOON),
                3 => _ = jump(&mut core, OTHER_MOON),
                4 => _ = jump(&mut core, EMBER),
                5 => _ = jump(&mut core, CRAG),
                6 => wait(&mut core, 100),
                7 => {
                    for _ in 0..90 {
                        core.set_flight_input(Input {
                            thrust: [0.0, 1.0, 0.0],
                            turn: [0.0, 0.0, 1.0],
                            assistance: false,
                        });
                        _ = core.step().unwrap();
                    }
                }
                8 => go(&mut core, &above_other_moon()),
                _ => _ = core.command(Command::ConsultNarrator { market: id(MARKET) }),
            }
            assert_jumps_saved(&core);
        }
    }
}

/// R2 and A4 of issue 292: the ship at a star, which has no regions, in flight.
#[test]
fn a_save_made_at_a_star_loads_and_reports_no_missing_body() {
    let mut core = Core::new_game(WITH_JUMP.clone(), 7).unwrap();
    take_off(&mut core);
    jump(&mut core, EMBER).unwrap();
    core.set_flight_input(Input {
        thrust: [1.0, 0.0, 0.0],
        turn: [0.0; 3],
        assistance: false,
    });
    for _ in 0..90 {
        core.step().unwrap();
    }
    assert_eq!(core.player().position.body, id(EMBER));
    assert_jumps_saved(&core);
}

/// A jump follows a wait of 2 hours or more aboard, to another body than the ship is at, and
/// takes no fuel inside a system.
#[test]
fn a_load_refuses_a_jump_that_cannot_be() {
    let mut core = ship_game();
    take_off(&mut core);
    let save = text(&core);
    let at = core.player().position.clone();
    let there = above_other_moon();
    let jumped = |to: &Position, fuel| PlayerFact::Jumped {
        to: to.clone(),
        fuel,
    };
    let two_hours = GameTime(2 * HOUR);
    let whole = waited(two_hours);
    assert_follows(&save, &[whole.clone(), jumped(&there, 40)]);
    assert_refused(&save, &[jumped(&there, 40)], CANNOT);
    let short = waited(GameTime(two_hours.0 - 1));
    assert_refused(&save, &[short, jumped(&there, 40)], CANNOT);
    let here = higher(&at, 1.5);
    assert_refused(&save, &[whole.clone(), jumped(&here, 40)], CANNOT);
    for fuel in [39, 41] {
        assert_refused(&save, &[whole.clone(), jumped(&there, fuel)], CANNOT);
    }
    let centre = higher(&there, 0.0);
    let place = CommandError::NoSuchPlace.to_string();
    assert_refused(&save, &[whole.clone(), jumped(&centre, 40)], &place);
    // Which body is in which system is the world's, and the load does not ask it.
    let far = Position {
        body: id("auth:/rim/far/rock"),
        ..there.clone()
    };
    assert_follows(&save, &[whole.clone(), jumped(&far, 40)]);

    // Of a player whom a harm that the log says has killed by the end of the wait.
    let dying = PlayerFact::Endured {
        health: 1,
        oxygen: 120,
        temperature: 0,
        radiation: 0,
        toxins: 0,
    };
    let dead = CommandError::Dead.to_string();
    assert_refused(&save, &[dying, whole.clone(), jumped(&there, 40)], &dead);

    // On the ground.
    let save = text(&ship_session());
    let aboard = CommandError::NotAboard.to_string();
    assert_refused(&save, &[whole, jumped(&there, 40)], &aboard);
}

/// The session that made `golden/saves/v1-jump.jsonl`: a new game, a consult at the market of the
/// camp, a take-off, a jump to the other moon, a landing at its yard, a take-off, a jump to the
/// star, and there some live steps and a wait of an hour.
fn jump_session() -> Core {
    let mut core = Core::new_game(WITH_JUMP.clone(), 7).unwrap();
    let lamp = entity(&core, &id(LAMP)).position;
    go(&mut core, &lamp);
    let market = id(MARKET);
    core.command(Command::ConsultNarrator { market }).unwrap();
    take_off(&mut core);
    jump(&mut core, OTHER_MOON).unwrap();
    land(&mut core, YARD).unwrap();
    take_off(&mut core);
    jump(&mut core, EMBER).unwrap();
    core.set_flight_input(Input {
        thrust: [0.0, 1.0, 0.0],
        turn: [0.0; 3],
        assistance: true,
    });
    for _ in 0..90 {
        core.step().unwrap();
    }
    wait(&mut core, HOUR);
    core
}

/// AGENTS.md, rule 7, for the fact of a jump, and A5 of issue 292.
#[test]
fn the_sample_save_with_a_jump_loads_and_is_written_back() {
    let load = Core::load(WITH_JUMP.clone(), JUMP_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(JUMP_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(JUMP_GOLDEN));

    let ship = core.ship().unwrap().unwrap();
    assert!(ship.aboard());
    assert_eq!(ship.fuel, 40);
    assert_eq!(ship.position, core.player().position);
    assert_eq!(ship.position.body, id(EMBER));
    let jumps = core.facts().iter().filter_map(|fact| match fact.kind() {
        FactKind::Player(PlayerFact::Jumped { to, fuel }) => Some((to.body.clone(), *fuel)),
        _ => None,
    });
    let expected = [(id(OTHER_MOON), 40), (id(EMBER), 40)];
    assert_eq!(jumps.collect::<Vec<_>>(), expected);
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_jump() {
    let core = jump_session();
    assert_eq!(text(&core), written_now(JUMP_GOLDEN));
    let replayed = Core::replay(WITH_JUMP.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(JUMP_GOLDEN));
}

/// The sample save of format 1 with a ticket that was bought.
const TICKET_GOLDEN: &str = include_str!("../../../golden/saves/v1-ticket.jsonl");

/// [`SAMPLE`] with money for the player and a line.
static WITH_TICKET: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ticket/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// The files of the pack of [`WITH_TICKET`] that [`SAMPLE`] has not.
const TICKET_MANIFEST: &str = include_str!("fixtures/saves/v1-ticket/pack/pack.toml");
const TICKET_PACK: &str = include_str!("fixtures/saves/v1-ticket/pack/records/ticket.toml");
const HALT: &str = "auth:/rim/lode/pebble/r0-3-3/halt";

fn buy(core: &mut Core, line: &str, to: &str) -> Result<Vec<Event>, CommandError> {
    let (line, to) = (id(line), id(to));
    core.command(Command::BuyTicket { line, to })
}

/// The line and the destination of the ticket that the player holds.
fn held(core: &Core) -> Option<(PathId, PathId)> {
    core.ticket().map(|ticket| (ticket.line, ticket.to))
}

/// Saves, loads and saves again, and replays, in [`WITH_TICKET`].
fn assert_purse_saved(core: &Core) {
    let saved = text(core);
    let (again, report) = Core::load(WITH_TICKET.clone(), saved.as_bytes())
        .unwrap_or_else(|e| panic!("{e}: {saved}"));
    assert_eq!(report.differences, []);
    assert_eq!(text(&again), saved);
    let replayed = Core::replay(WITH_TICKET.clone(), 7, again.facts());
    let replayed = replayed.unwrap_or_else(|e| panic!("{e}: {saved}"));
    for other in [again, replayed] {
        assert_eq!(other.state_hash(), core.state_hash(), "{saved}");
        assert_eq!(other.money(), core.money(), "{saved}");
        assert_eq!(other.ticket(), core.ticket(), "{saved}");
    }
}

/// The session that made `golden/saves/v1-ticket.jsonl`: a new game, at the camp a ticket to the
/// halt, and a wait.
fn ticket_session() -> Core {
    let mut core = Core::new_game(WITH_TICKET.clone(), 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    buy(&mut core, LOOP, HALT).unwrap();
    wait(&mut core, 100);
    core
}

/// AGENTS.md, rule 7, for the line of the purse and the fact of a purchase.
#[test]
fn the_sample_save_with_a_ticket_loads_and_is_written_back() {
    let load = Core::load(WITH_TICKET.clone(), TICKET_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(TICKET_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(TICKET_GOLDEN));
    assert_eq!(core.money(), 488);
    assert_eq!(held(&core), Some((id(LOOP), id(HALT))));
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_ticket() {
    let core = ticket_session();
    assert_eq!(text(&core), written_now(TICKET_GOLDEN));
    let replayed = Core::replay(WITH_TICKET.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(TICKET_GOLDEN));
}

/// A load asks no record what the fare or the money at the start were. At the first purchase it
/// takes a price and a balance whose sum a record can give, and at a later one a balance that the
/// price leaves of the last, but no second ticket. Aboard the ship and of a dead player it takes
/// no purchase.
#[test]
fn a_load_refuses_a_purchase_that_cannot_be() {
    let save = text(&ship_game());
    let bought = |price, balance| PlayerFact::Bought {
        line: id(LOOP),
        to: id(HALT),
        price,
        balance,
    };
    let most = u64::from(u32::MAX);
    for (price, balance) in [(12, 488), (0, 0), (u32::MAX, 0), (0, most), (1, most - 1)] {
        assert_follows(&save, &[bought(price, balance)]);
    }
    for (price, balance) in [
        (u32::MAX, 1),
        (0, most + 1),
        (1, most),
        (0, u64::MAX),
        (1, u64::MAX),
        (u32::MAX, u64::MAX),
    ] {
        assert_refused(&save, &[bought(price, balance)], CANNOT);
    }

    let held = CommandError::TicketHeld(id(LOOP)).to_string();
    assert_refused(&save, &[bought(12, 488), bought(8, 480)], &held);
    for balance in [479, 481, u64::MAX] {
        assert_refused(&save, &[bought(12, 488), bought(8, balance)], CANNOT);
    }

    // Of a player whom a harm that the log says has killed by the end of the wait.
    let dying = PlayerFact::Endured {
        health: 1,
        oxygen: 120,
        temperature: 0,
        radiation: 0,
        toxins: 0,
    };
    let dead = CommandError::Dead.to_string();
    let long = waited(GameTime(2 * HOUR));
    assert_refused(&save, &[dying, long, bought(12, 488)], &dead);

    let mut core = ship_game();
    take_off(&mut core);
    let aboard = CommandError::Aboard.to_string();
    assert_refused(&text(&core), &[bought(12, 488)], &aboard);
}

/// E5 of ADR 0022. The log is that of a game, but for an `endured` before the wait, which leaves so
/// little health that the wait kills.
#[test]
fn a_replay_refuses_the_purchase_of_a_dead_player() {
    let mut core = Core::new_game(WITH_TICKET.clone(), 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    wait(&mut core, 2 * HOUR);
    buy(&mut core, LOOP, HALT).unwrap();
    // So nothing but the death can refuse the purchase.
    let alive = Core::replay(WITH_TICKET.clone(), 7, core.facts()).unwrap();
    assert_eq!(held(&alive), Some((id(LOOP), id(HALT))));

    let mut kinds: Vec<_> = core
        .facts()
        .iter()
        .map(|fact| match fact.kind() {
            FactKind::Player(kind) => (fact.time(), kind.clone()),
            _ => panic!("{fact:?}"),
        })
        .collect();
    let waited = kinds
        .iter()
        .position(|(_, kind)| matches!(kind, PlayerFact::Waited { .. }))
        .unwrap();
    let dying = PlayerFact::Endured {
        health: 1,
        oxygen: 120,
        temperature: 0,
        radiation: 0,
        toxins: 0,
    };
    kinds.insert(waited, (kinds[waited].0, dying));
    let facts: Vec<_> = (0..)
        .zip(kinds)
        .map(|(seq, (time, kind))| Fact::by_player(seq, time, kind))
        .collect();
    let (bought, before) = facts.split_last().unwrap();
    assert!(matches!(
        bought.kind(),
        FactKind::Player(PlayerFact::Bought { .. })
    ));
    let dead = Core::replay(WITH_TICKET.clone(), 7, before).unwrap();
    assert!(dead.condition().dead);
    // A replay gives no reason, only the fact that it refuses.
    let error = Core::replay(WITH_TICKET.clone(), 7, &facts).err();
    let seq = bought.seq();
    assert_eq!(error, Some(ReplayError::Fact { seq }));
}

#[test]
fn a_load_refuses_a_purse_line_that_the_facts_do_not_give() {
    let load = |save: &str| {
        let loaded = Core::load(WITH_TICKET.clone(), save.as_bytes());
        loaded.map(drop)
    };
    let lines: Vec<&str> = TICKET_GOLDEN.lines().collect();
    let purse = lines
        .iter()
        .position(|line| line.contains(r#""kind":"purse""#));
    let purse = purse.expect("a line of the purse");
    let (player, line) = (lines[purse - 1], lines[purse]);
    assert!(player.contains(r#""kind":"player""#), "{player}");

    let facts_say_otherwise = |save: &str| match load(save) {
        Err(LoadError::Facts { what: "purse" }) => {}
        other => panic!("{other:?}: {save}"),
    };
    facts_say_otherwise(&TICKET_GOLDEN.replacen(&format!("{line}\n"), "", 1));
    for (from, to) in [
        (r#""balance":488"#, r#""balance":489"#),
        (
            r#""to":"auth:/rim/lode/pebble/r0-3-3/halt""#,
            r#""to":"auth:/rim/lode/pebble/x""#,
        ),
        (
            r#""line":"auth:/rim/lode/pebble/loop""#,
            r#""line":"auth:/rim/lode/pebble/x""#,
        ),
        (
            concat!(
                r#","ticket":{"line":"auth:/rim/lode/pebble/loop","#,
                r#""to":"auth:/rim/lode/pebble/r0-3-3/halt"}"#
            ),
            "",
        ),
    ] {
        assert!(line.contains(from), "{from}: {line}");
        facts_say_otherwise(&TICKET_GOLDEN.replacen(line, &line.replacen(from, to, 1), 1));
    }
    // A purse, and no fact of one.
    let untouched = text(&Core::new_game(WITH_TICKET.clone(), 7).unwrap());
    let own = untouched.lines().nth(1).unwrap();
    facts_say_otherwise(&untouched.replacen(own, &format!("{own}\n{line}"), 1));

    let refused = |save: String, at: usize, message: &str| match load(&save) {
        Err(LoadError::Line {
            line,
            message: found,
        }) => assert!(
            line == at && found.contains(message),
            "{line}: {found}: {save}"
        ),
        other => panic!("{other:?}: {save}"),
    };
    // The lines of a save are counted from 1.
    let (at, behind) = (purse + 1, purse + 2);
    let order = "the entities are not in the order of their IDs";
    let with = |lines_there: &[&str]| with_line(TICKET_GOLDEN, at, lines_there);
    refused(with(&[line, line]), behind, order);
    let other = line.replacen(PLAYER, "auth:/rim/zed", 1);
    refused(
        with(&[&other]),
        at,
        "there is no line of the player auth:/rim/zed before it",
    );
    let before = with_line(TICKET_GOLDEN, purse, &[line, player]);
    let before = with_line(&before, purse + 2, &[]);
    refused(before, purse, "there is no line of the player");
    let item =
        format!(r#"{{"entity":{{"id":"{PLAYER}","kind":"used","state":{{"item_kind":"wire"}}}}}}"#);
    refused(with(&[line, &item]), behind, order);
    let ship = format!(
        concat!(
            r#"{{"entity":{{"id":"{}","kind":"ship","state":"#,
            r#"{{"place":"flown","modules":[],"fuel":0,"hull":1}}}}}}"#
        ),
        PLAYER
    );
    refused(with(&[line, &ship]), behind, order);
    for (from, to) in [
        (r#"{"balance""#, r#"{"debt":1,"balance""#),
        (r#"{"line""#, r#"{"seat":1,"line""#),
        (r#""balance":488"#, r#""balance":-1"#),
    ] {
        assert!(line.contains(from), "{from}: {line}");
        let message = match from {
            r#""balance":488"# => "invalid value",
            _ => "unknown field",
        };
        refused(with(&[&line.replacen(from, to, 1)]), at, message);
    }
}

/// Only the save says what the player has from the first purchase on. Until then the record does,
/// and a ticket stays held when the packs no longer have its line.
#[test]
fn a_changed_world_changes_no_money_that_the_save_has() {
    let load_in = |name: &str, records: &str, save: &str| {
        let setting = setting_of_packs(
            name,
            &[
                (MANIFEST, &[("world.toml", PACK)]),
                (TICKET_MANIFEST, &[("ticket.toml", records)]),
            ],
        );
        let (core, _) = load_changed(&setting, GeneratorSet::standard(), save);
        core
    };
    let poor = TICKET_PACK.replace("money = 500", "money = 1");
    let no_line = poor.split_once("[[line]]").unwrap().0;

    let untouched = text(&Core::new_game(WITH_TICKET.clone(), 7).unwrap());
    assert_eq!(load_in("poor-before", &poor, &untouched).money(), 1);
    // The setting's player is another one than the save's.
    let other = untouched.replace(PLAYER, "auth:/rim/other");
    assert_eq!(load_in("another-player", &poor, &other).money(), 1);

    for (name, records) in [("poor-after", poor.as_str()), ("no-line", no_line)] {
        let mut core = load_in(name, records, &text(&ticket_session()));
        assert_eq!(core.money(), 488);
        assert_eq!(held(&core), Some((id(LOOP), id(HALT))));
        let error = CommandError::TicketHeld(id(LOOP));
        assert_unchanged(
            &mut core,
            Command::BuyTicket {
                line: id(LOOP),
                to: id(HALT),
            },
            error,
        );
    }
}

/// The fare leaves the balance as it was, and the ticket is in the save all the same.
#[test]
fn a_ticket_for_nothing_is_saved() {
    let free = TICKET_PACK.replace("fare = 12", "fare = 0");
    let setting = setting_of_packs(
        "free",
        &[
            (MANIFEST, &[("world.toml", PACK)]),
            (TICKET_MANIFEST, &[("ticket.toml", &free)]),
        ],
    );
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    buy(&mut core, LOOP, HALT).unwrap();
    let saved = text(&core);
    assert!(
        saved.contains(r#""kind":"purse","state":{"balance":500,"ticket""#),
        "{saved}"
    );
    let again = load_changed(&setting, GeneratorSet::standard(), &saved).0;
    assert_eq!((again.money(), held(&again)), (500, held(&core)));
    assert_eq!(text(&again), saved);
}

#[test]
fn the_state_hash_covers_the_purse() {
    // The same moves and no purchase, and then one of these.
    let after = |to: Option<&str>, money: u32, fare: u32| {
        let records = TICKET_PACK
            .replace("money = 500", &format!("money = {money}"))
            .replace("fare = 12", &format!("fare = {fare}"))
            .replace(
                r#"r0-3-3/halt"]"#,
                r#"r0-3-3/halt", "auth:/rim/lode/pebble/r0-3-3/end"]"#,
            )
            + "[[site]]\nid = 'auth:/rim/lode/pebble/r0-3-3/end'\nname = 'End'\n\
               kind = 'wild'\nposition = [0.8, 0.8]\n";
        let name = format!(
            "hash-{}-{money}-{fare}",
            to.map_or("none", |to| &to[to.len() - 3..])
        );
        let setting = setting_of_packs(
            &name,
            &[
                (MANIFEST, &[("world.toml", PACK)]),
                (TICKET_MANIFEST, &[("ticket.toml", &records)]),
            ],
        );
        let mut core = Core::new_game(setting, 7).unwrap();
        let camp = entity(&core, &id(CAMP)).position;
        go(&mut core, &camp);
        if let Some(to) = to {
            buy(&mut core, LOOP, to).unwrap();
        }
        core.state_hash()
    };
    let end = "auth:/rim/lode/pebble/r0-3-3/end";
    let hashes = [
        after(None, 500, 12),
        after(Some(HALT), 500, 12),
        after(Some(end), 500, 12),
        after(Some(HALT), 600, 12),
        // Nothing paid, and a ticket.
        after(Some(HALT), 500, 0),
    ];
    let distinct: BTreeSet<_> = hashes.iter().collect();
    assert_eq!(distinct.len(), hashes.len(), "{hashes:?}");
    // What the record says is in no hash until a fact says it.
    assert_eq!(after(None, 500, 12), after(None, 600, 12));
}

proptest! {
    /// A4 of issue 285: a game in which tickets are bought and refused.
    #[test]
    fn a_game_with_a_ticket_saves_loads_and_replays_the_same(acts in vec(0..6_u8, 0..12)) {
        let mut core = Core::new_game(WITH_TICKET.clone(), 7).unwrap();
        for act in acts {
            // A refusal changes nothing, and most acts can be refused.
            match act {
                0 => {
                    let camp = entity(&core, &id(CAMP)).position;
                    go(&mut core, &camp);
                }
                1 => {
                    let halt = entity(&core, &id(HALT)).position;
                    go(&mut core, &halt);
                }
                2 => _ = buy(&mut core, LOOP, HALT),
                3 => _ = buy(&mut core, LOOP, CAMP),
                4 => wait(&mut core, 100),
                // There is no live step on a body without `gm`.
                _ => _ = core.step(),
            }
            assert_purse_saved(&core);
        }
    }

    /// The sample save with a ticket, with up to three bytes changed, gives an error or a game,
    /// whose save loads.
    #[test]
    fn a_broken_save_with_a_ticket_is_an_error_or_a_game(
        edits in vec((any::<prop::sample::Index>(), 0..4u8, any::<u8>()), 1..=3),
    ) {
        let load = |save: &[u8]| Core::load(WITH_TICKET.clone(), save).map(|(core, _)| core);
        let mut bytes = TICKET_GOLDEN.as_bytes().to_vec();
        for (at, edit, by) in edits {
            let at = at.index(bytes.len());
            let digit = b'0' + by % 10;
            match edit {
                0 => bytes[at] = by,
                1 => bytes[at] = digit,
                2 => _ = bytes.remove(at),
                _ => bytes.insert(at, digit),
            }
        }
        if let Ok(mut core) = load(&bytes) {
            let before = save(&core);
            let again = load(&before).unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(save(&again), before);
            // Buying on never adds to what the player has.
            let money = core.money();
            _ = buy(&mut core, LOOP, HALT);
            prop_assert!(core.money() <= money);
            wait(&mut core, HOUR);
            let again = load(&save(&core)).unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(again.state_hash(), core.state_hash());
        }
    }
}

// -- the ride -------------------------------------------------------------------------

/// The sample save of format 1 made in the middle of a ride.
const RIDE_GOLDEN: &str = include_str!("../../../golden/saves/v1-ride.jsonl");

/// [`SAMPLE`] with money for the player, a line of three stops and a gravity on its moon.
static WITH_RIDE: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ride/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

/// The files of the pack of [`WITH_RIDE`] that [`SAMPLE`] has not.
const RIDE_MANIFEST: &str = include_str!("fixtures/saves/v1-ride/pack/pack.toml");
const RIDE_PACK: &str = include_str!("fixtures/saves/v1-ride/pack/records/ride.toml");
/// The third stop of the line, an hour from the camp.
const END: &str = "auth:/rim/lode/pebble/r0-1-1/yard";

/// Checks that the player is at `end`, but for rounding.
fn assert_at_the_end(core: &Core, end: &Position) {
    let here = &core.player().position;
    assert_eq!(here.body, end.body);
    let off = [0, 1, 2].map(|k| (here.coordinates[k] - end.coordinates[k]).abs());
    assert!(off.iter().all(|x| *x < 1.0e-6), "{off:?}");
}

/// A player at the camp with a ticket to the third stop.
fn with_ticket(setting: &Setting) -> Core {
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    buy(&mut core, LOOP, END).unwrap();
    core
}

fn board(core: &mut Core) {
    core.command(Command::Board).unwrap();
}

/// The time from now to the arrival of the ride.
fn left(core: &Core) -> u64 {
    core.ride().expect("a ride").arrival.0 - core.time().0
}

/// The session that made `golden/saves/v1-ride.jsonl`: a new game, at the camp a ticket to the
/// third stop, a boarding, the ride waited away, a wait of one unit, at the third stop a ticket
/// back to the camp, a boarding, a third of that ride waited away and ten live steps.
fn two_rides_session() -> Core {
    let mut core = with_ticket(&WITH_RIDE);
    wait(&mut core, 1);
    board(&mut core);
    let left = left(&core);
    wait(&mut core, left);
    // So the log has a wait between the two rides.
    wait(&mut core, 1);
    buy(&mut core, LOOP, CAMP).unwrap();
    ride_a_third(&mut core);
    core
}

/// One ride that is not over: a new game, at the camp a ticket to the third stop, a boarding a
/// little later, a third of the ride waited away and ten live steps.
fn ride_session() -> Core {
    let mut core = with_ticket(&WITH_RIDE);
    wait(&mut core, 1);
    ride_a_third(&mut core);
    core
}

/// Boards, waits a third of the ride away and takes ten live steps.
fn ride_a_third(core: &mut Core) {
    board(core);
    let third = left(core) / 3;
    wait(core, third);
    core.set_move_input([0.0, 1.0], 0.0);
    for _ in 0..10 {
        core.step().unwrap();
    }
}

/// Checks that a load of the save and a replay of its log give this game.
fn assert_ride_saved(setting: &Setting, core: &Core) {
    let saved = text(core);
    let (again, report) =
        Core::load(setting.clone(), saved.as_bytes()).unwrap_or_else(|e| panic!("{e}: {saved}"));
    assert_eq!(report.differences, []);
    assert_eq!(text(&again), saved);
    let replayed = Core::replay(setting.clone(), 7, again.facts());
    let replayed = replayed.unwrap_or_else(|e| panic!("{e}: {saved}"));
    for other in [again, replayed] {
        assert_eq!(other.state_hash(), core.state_hash(), "{saved}");
        assert_eq!(other.player(), core.player(), "{saved}");
        assert_eq!(other.ride(), core.ride(), "{saved}");
        assert_eq!(other.ticket(), core.ticket(), "{saved}");
        assert_eq!(other.money(), core.money(), "{saved}");
    }
}

/// AGENTS.md, rule 7, for the facts of a ride, of which a save has no line of their own.
#[test]
fn the_sample_save_with_a_ride_loads_and_is_written_back() {
    let load = Core::load(WITH_RIDE.clone(), RIDE_GOLDEN.as_bytes());
    let (mut core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(RIDE_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(RIDE_GOLDEN));
    let ride = core.ride().expect("a save in the middle of a ride");
    assert_eq!((ride.line, ride.to), (id(LOOP), id(CAMP)));
    assert!(core.time() < ride.arrival);
    assert_eq!((core.money(), core.ticket()), (476, None));
    let left = left(&core);
    wait(&mut core, left);
    assert_eq!(core.ride(), None);
    assert_at_the_end(&core, &entity(&core, &id(CAMP)).position);
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_ride() {
    let core = two_rides_session();
    assert_eq!(text(&core), written_now(RIDE_GOLDEN));
    let (loaded, _) = Core::load(WITH_RIDE.clone(), RIDE_GOLDEN.as_bytes()).unwrap();
    let replayed = Core::replay(WITH_RIDE.clone(), 7, loaded.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(RIDE_GOLDEN));
}

/// A game that was loaded on the way rides on as the one that was saved.
#[test]
fn a_save_on_a_ride_loads_and_rides_on() {
    let mut core = ride_session();
    assert_ride_saved(&WITH_RIDE, &core);
    let load = Core::load(WITH_RIDE.clone(), &save(&core));
    let (mut loaded, _) = load.unwrap_or_else(|e| panic!("{e}"));
    for game in [&mut core, &mut loaded] {
        for _ in 0..5 {
            game.step().unwrap();
        }
        let left = left(game);
        wait(game, left + 1);
        assert_eq!(game.ride(), None);
    }
    assert_eq!(text(&loaded), text(&core));
    assert_ride_saved(&WITH_RIDE, &core);
}

/// A boarding and a landing of a thrown item on a ride are in one log with no move between.
#[test]
fn what_was_thrown_before_a_ride_comes_down_during_it() {
    let mut core = with_ticket(&WITH_RIDE);
    fetch(&mut core, &id(LAMP));
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    core.throw(id(LAMP), 0.0, 1.0).unwrap();
    board(&mut core);
    let landed = Event::ItemLanded { item: id(LAMP) };
    let events: Vec<_> = (0..2_000).flat_map(|_| core.step().unwrap()).collect();
    assert_eq!(events, [landed]);
    assert_ride_saved(&WITH_RIDE, &core);
}

/// The halt is on the way to the yard, so both games pay the same fare and board the same vehicle
/// at the same time and place: only the rides differ.
#[test]
fn the_state_hash_covers_the_ride() {
    let riding_to = |to: &str| {
        let mut core = Core::new_game(WITH_RIDE.clone(), 7).unwrap();
        let camp = entity(&core, &id(CAMP)).position;
        go(&mut core, &camp);
        buy(&mut core, LOOP, to).unwrap();
        board(&mut core);
        core
    };
    let (halt, end) = (riding_to(HALT), riding_to(END));
    let shown = |core: &Core| {
        let place = core.player().position.clone();
        (core.time(), place, core.money(), core.ticket())
    };
    assert_eq!(shown(&halt), shown(&end));
    assert_ne!(halt.ride(), end.ride());
    assert_ne!(halt.state_hash(), end.state_hash());

    // The time of the arrival and the place of it too: a load takes another of each.
    let facts: Vec<_> = end
        .facts()
        .iter()
        .map(|fact| match fact.kind() {
            FactKind::Player(kind) => (fact.time().0, kind.clone()),
            _ => panic!("{fact:?}"),
        })
        .collect();
    let hash_with = |change: &dyn Fn(&mut GameTime, &mut Position)| {
        let mut facts = facts.clone();
        let Some((_, PlayerFact::Boarded { arrival, place, .. })) = facts.last_mut() else {
            panic!("{facts:?}");
        };
        change(arrival, place);
        let load = Core::load(WITH_RIDE.clone(), with_log(&end, &facts).as_bytes());
        load.unwrap_or_else(|e| panic!("{e}")).0.state_hash()
    };
    assert_eq!(hash_with(&|_, _| {}), end.state_hash());
    assert_ne!(hash_with(&|arrival, _| arrival.0 += 1), end.state_hash());
    let moved = hash_with(&|_, place| place.coordinates[0] += 1.0);
    assert_ne!(moved, end.state_hash());
}

/// With no move in the log, the player's line says where they were when they boarded, and a ride
/// stays on its body. After the arrival the line is held to the place of that.
#[test]
fn a_load_holds_the_player_of_a_log_without_a_move_to_the_body_of_the_ride() {
    let mut core = with_ticket(&WITH_RIDE);
    board(&mut core);
    let riding = text(&core);
    let left = left(&core);
    wait(&mut core, left);
    for save in [riding, text(&core)] {
        // Without the move to the camp, which is the first fact.
        let mut unmoved: String = save
            .split_inclusive('\n')
            .filter(|line| !line.contains(r#""moved""#))
            .collect();
        for seq in 1..save.lines().count() {
            let (was, now) = (format!("\"seq\":{seq},"), format!("\"seq\":{},", seq - 1));
            unmoved = unmoved.replace(&was, &now);
        }
        assert!(!unmoved.contains(r#""moved""#), "{unmoved}");
        Core::load(WITH_RIDE.clone(), unmoved.as_bytes()).unwrap_or_else(|e| panic!("{e}"));

        let was = r#""kind":"player","state":{"position":{"body":"auth:/rim/lode/pebble""#;
        assert!(unmoved.contains(was), "{unmoved}");
        let elsewhere = unmoved.replace(was, &was.replace("auth:/rim/lode/pebble", OTHER_MOON));
        match Core::load(WITH_RIDE.clone(), elsewhere.as_bytes()).err() {
            Some(LoadError::Facts { what }) => assert_eq!(what, "place of the player"),
            other => panic!("{other:?}: {elsewhere}"),
        }
    }
}

/// The ride setting with the ship of its sample save too.
static RIDE_AND_SHIP: LazyLock<Setting> = LazyLock::new(|| {
    let packs: [(&str, &[(&str, &str)]); 3] = [
        (MANIFEST, &[("world.toml", PACK)]),
        (RIDE_MANIFEST, &[("ride.toml", RIDE_PACK)]),
        (SHIP_MANIFEST, &[("ship.toml", SHIP_PACK)]),
    ];
    setting_of_packs("ride-and-ship", &packs)
});

/// Loads `save` of [`RIDE_AND_SHIP`] with these facts behind it.
fn load_after(save: &str, facts: &[PlayerFact]) -> (String, Result<(), LoadError>) {
    let base = Core::load(RIDE_AND_SHIP.clone(), save.as_bytes())
        .unwrap()
        .0;
    let changed = with_facts_after(&base, save, facts);
    let loaded = Core::load(RIDE_AND_SHIP.clone(), changed.as_bytes()).map(drop);
    (changed, loaded)
}

/// R5 of #293, and what else the log shows that no game can have. A load asks neither the world
/// nor the packs whether a vehicle left at that time or where it went.
#[test]
fn a_load_refuses_a_ride_that_cannot_be() {
    // A ship that has flown and stands by the camp, the lamp carried, and a ticket.
    let mut core = Core::new_game(RIDE_AND_SHIP.clone(), 7).unwrap();
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, &ship);
    core.command(Command::TakeOff).unwrap();
    core.command(Command::Land { site: id(CAMP) }).unwrap();
    let parked = core.player().position.clone();
    fetch(&mut core, &id(LAMP));
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    buy(&mut core, LOOP, END).unwrap();
    go(&mut core, &parked);
    let (save, now) = (text(&core), core.time().0);
    let end = entity(&core, &id(END)).position;

    // A ride of ten hours, which is long enough for a sleep.
    let takes = 10 * HOUR;
    let boarded = PlayerFact::Boarded {
        line: id(LOOP),
        vehicle: 999,
        to: id(END),
        arrival: GameTime(now + takes),
        place: end.clone(),
    };
    let changed = |change: &dyn Fn(&mut PlayerFact)| {
        let mut fact = boarded.clone();
        change(&mut fact);
        fact
    };
    let wait = |units| waited(GameTime(units));
    let used = PlayerFact::Used {
        item: id(LAMP),
        feeds: true,
        waters: false,
        heals: 0,
    };
    let harmed = |health| PlayerFact::Endured {
        health,
        oxygen: 120,
        temperature: 0,
        radiation: 0,
        toxins: 0,
    };

    // What a game can have: the load takes each line, and the entity lines say less.
    for facts in [
        vec![boarded.clone()],
        vec![boarded.clone(), wait(takes - 1)],
        vec![boarded.clone(), wait(takes), PlayerFact::Arrived],
        vec![
            boarded.clone(),
            wait(takes),
            PlayerFact::Arrived,
            wait(HOUR),
        ],
        vec![boarded.clone(), used.clone()],
        vec![boarded.clone(), harmed(1_000_000)],
        // A death on the way, which makes no arrival.
        vec![harmed(1), boarded.clone(), wait(2 * takes)],
        // A sleep on the way, and one that ends just before the arrival.
        vec![boarded.clone(), wait(LEAST_SLEEP.0), PlayerFact::Slept],
        vec![
            boarded.clone(),
            wait(takes - 1),
            PlayerFact::Slept,
            wait(1),
            PlayerFact::Arrived,
        ],
    ] {
        let (changed, loaded) = load_after(&save, &facts);
        match loaded {
            Err(LoadError::Facts { what }) => assert_ne!(what, "arrival of the ride", "{facts:?}"),
            other => panic!("{facts:?}: {other:?}: {changed}"),
        }
    }

    let refused = |facts: &[PlayerFact], message: &str| {
        let (changed, loaded) = load_after(&save, facts);
        let last = changed.lines().count();
        match loaded {
            Err(LoadError::Line {
                line,
                message: found,
            }) => {
                assert!(
                    line == last && found == message,
                    "{facts:?}: {line}: {found}"
                );
            }
            other => panic!("{facts:?}: {other:?}"),
        }
    };
    // The boarding itself.
    for change in [
        (&|fact: &mut PlayerFact| {
            let PlayerFact::Boarded { arrival, .. } = fact else {
                unreachable!()
            };
            arrival.0 -= 10 * HOUR;
        }) as &dyn Fn(&mut PlayerFact),
        &|fact| {
            let PlayerFact::Boarded { vehicle, .. } = fact else {
                unreachable!()
            };
            *vehicle = 1_000;
        },
        &|fact| {
            let PlayerFact::Boarded { place, .. } = fact else {
                unreachable!()
            };
            place.body = id(OTHER_MOON);
        },
    ] {
        refused(&[changed(change)], CANNOT);
    }
    let centre = changed(&|fact| {
        let PlayerFact::Boarded { place, .. } = fact else {
            unreachable!()
        };
        place.coordinates = [0.0; 3];
    });
    refused(&[centre], &CommandError::NoSuchPlace.to_string());
    // A ride without a ticket for it.
    let no_ticket = CommandError::NoTicket.to_string();
    let other_line = changed(&|fact| {
        let PlayerFact::Boarded { line, .. } = fact else {
            unreachable!()
        };
        *line = id(HALT);
    });
    let other_stop = changed(&|fact| {
        let PlayerFact::Boarded { to, .. } = fact else {
            unreachable!()
        };
        *to = id(HALT);
    });
    refused(&[other_line], &no_ticket);
    refused(&[other_stop], &no_ticket);
    // The ticket is used up by the ride.
    let done = [
        boarded.clone(),
        wait(takes),
        PlayerFact::Arrived,
        changed(&|fact| {
            let PlayerFact::Boarded { arrival, .. } = fact else {
                unreachable!()
            };
            arrival.0 += 10 * HOUR;
        }),
    ];
    refused(&done, &no_ticket);

    // An arrival without a boarding, before its time and after it, and no other fact in its
    // place.
    let none = CommandError::NotRiding.to_string();
    refused(&[PlayerFact::Arrived], &none);
    for units in [takes - 1, takes + 1] {
        refused(&[boarded.clone(), wait(units), PlayerFact::Arrived], CANNOT);
    }
    refused(&[boarded.clone(), wait(takes), used.clone()], CANNOT);
    let dead = CommandError::Dead.to_string();
    refused(&[harmed(1), wait(HOUR), boarded.clone()], &dead);
    refused(
        &[harmed(1), boarded.clone(), wait(takes), PlayerFact::Arrived],
        &dead,
    );
    for units in [takes, 2 * takes] {
        let (changed, loaded) = load_after(&save, &[boarded.clone(), wait(units)]);
        let what = "arrival of the ride";
        assert_eq!(loaded, Err(LoadError::Facts { what }), "{changed}");
    }

    // A sleep on a ride has its wait behind the boarding, and ends before the arrival.
    let short = CommandError::SleepTooShort.to_string();
    for facts in [
        vec![boarded.clone(), PlayerFact::Slept],
        vec![boarded.clone(), wait(LEAST_SLEEP.0 - 1), PlayerFact::Slept],
        vec![wait(LEAST_SLEEP.0), boarded.clone(), PlayerFact::Slept],
    ] {
        refused(&facts, &short);
    }
    refused(&[boarded.clone(), wait(takes), PlayerFact::Slept], CANNOT);

    // What a rider cannot do, between the boarding and the arrival.
    let riding = CommandError::Riding.to_string();
    let market = id(MARKET);
    let coil = id(COIL);
    let hut = id(HUT);
    for facts in [
        vec![PlayerFact::Moved { to: camp.clone() }],
        vec![PlayerFact::Took { item: coil }],
        vec![PlayerFact::Dropped {
            item: id(LAMP),
            parent: hut,
            position: parked.clone(),
        }],
        vec![PlayerFact::Consulted { market }],
        vec![PlayerFact::Bought {
            line: id(LOOP),
            to: id(END),
            price: 12,
            balance: 476,
        }],
        vec![
            wait(SEQUENCE.0),
            PlayerFact::TookOff {
                to: higher(&parked, 1.5),
            },
        ],
        vec![boarded.clone()],
    ] {
        let mut facts = facts;
        facts.insert(0, boarded.clone());
        refused(&facts, &riding);
    }
    // Nor aboard the ship.
    core.command(Command::TakeOff).unwrap();
    let save = text(&core);
    let later = changed(&|fact| {
        let PlayerFact::Boarded { arrival, .. } = fact else {
            unreachable!()
        };
        arrival.0 += SEQUENCE.0;
    });
    let (_, loaded) = load_after(&save, &[later]);
    let aboard = CommandError::Aboard.to_string();
    assert!(
        matches!(&loaded, Err(LoadError::Line { message, .. }) if *message == aboard),
        "{loaded:?}"
    );
}

/// The facts of a game, as their times and kinds, numbered again.
fn numbered(facts: &[(u64, PlayerFact)]) -> Vec<Fact> {
    let facts = (0..).zip(facts.iter().cloned());
    facts
        .map(|(seq, (time, kind))| Fact::by_player(seq, GameTime(time), kind))
        .collect()
}

/// A replay makes each ride from the world, and refuses a log that says another one.
#[test]
fn a_replay_refuses_a_ride_that_cannot_be() {
    let mut core = with_ticket(&WITH_RIDE);
    wait(&mut core, 1);
    board(&mut core);
    let left = left(&core);
    wait(&mut core, left + HOUR);
    let facts: Vec<_> = core
        .facts()
        .iter()
        .map(|fact| match fact.kind() {
            FactKind::Player(kind) => (fact.time().0, kind.clone()),
            _ => panic!("{fact:?}"),
        })
        .collect();
    let replay = |facts: &[(u64, PlayerFact)]| {
        let replayed = Core::replay(WITH_RIDE.clone(), 7, &numbered(facts));
        replayed.map(|core| core.state_hash())
    };
    assert_eq!(replay(&facts), Ok(core.state_hash()));
    let at = |kind: &dyn Fn(&PlayerFact) -> bool| {
        facts.iter().position(|(_, found)| kind(found)).unwrap()
    };
    let boarding = at(&|kind| matches!(kind, PlayerFact::Boarded { .. }));
    let arrival = at(&|kind| matches!(kind, PlayerFact::Arrived));
    let refused = |facts: &[(u64, PlayerFact)], seq: usize| {
        let seq = seq as u64;
        assert_eq!(replay(facts), Err(ReplayError::Fact { seq }), "{facts:?}");
    };

    // Another vehicle, arrival or place than that of the departure then.
    for change in 0..3 {
        let mut other = facts.clone();
        let PlayerFact::Boarded {
            vehicle,
            arrival,
            place,
            ..
        } = &mut other[boarding].1
        else {
            unreachable!()
        };
        match change {
            0 => *vehicle += 1,
            1 => arrival.0 += 1,
            _ => place.coordinates[0] += 1.0,
        }
        refused(&other, boarding);
    }
    // No departure is at that time.
    let mut early = facts.clone();
    let PlayerFact::Waited { duration } = &mut early[boarding - 1].1 else {
        panic!("{early:?}");
    };
    duration.0 -= 1;
    early[boarding].0 -= 1;
    refused(&early, boarding);

    // The log ends where the arrival is due, or goes on without it.
    refused(&facts[..arrival], arrival);
    let mut without = facts.clone();
    without.remove(arrival);
    refused(&without, arrival);
    // An arrival before its time, and one with no ride.
    let mut before = facts[..=arrival].to_vec();
    let PlayerFact::Waited { duration } = &mut before[arrival - 1].1 else {
        panic!("{before:?}");
    };
    duration.0 -= 1;
    before[arrival].0 -= 1;
    refused(&before, arrival);
    // And one after its time, with a wait that passes the arrival.
    let late = [1, 24, HOUR].map(|late| {
        let mut after = facts[..=arrival].to_vec();
        let PlayerFact::Waited { duration } = &mut after[arrival - 1].1 else {
            panic!("{after:?}");
        };
        duration.0 += late;
        after[arrival].0 += late;
        replay(&after)
    });
    let seq = arrival as u64;
    assert_eq!(late, [1, 24, HOUR].map(|_| Err(ReplayError::Fact { seq })));
    refused(&[(0, PlayerFact::Arrived)], 0);
    // A sleep on the way without its wait.
    let mut slept = facts[..=boarding].to_vec();
    slept.push((slept[boarding].0, PlayerFact::Slept));
    refused(&slept, boarding + 1);
    // A move on the way.
    let mut moved = facts[..=boarding].to_vec();
    let to = core.player().position.clone();
    moved.push((moved[boarding].0, PlayerFact::Moved { to }));
    refused(&moved, boarding + 1);
}

/// A part of one fact of a log.
#[derive(Clone, Copy, Debug)]
enum Part {
    Time,
    Duration,
    Body,
    Coordinate(usize),
    Centre,
    Line,
    Stop,
    Vehicle,
    Arrival,
    Price,
    Balance,
}

fn parts(kind: &PlayerFact) -> Vec<Part> {
    use Part::*;
    let place = [Body, Coordinate(0), Coordinate(1), Coordinate(2), Centre];
    let mut parts = vec![Time];
    match kind {
        PlayerFact::Moved { .. } => parts.extend(place),
        PlayerFact::Waited { .. } => parts.push(Duration),
        PlayerFact::Bought { .. } => parts.extend([Line, Stop, Price, Balance]),
        PlayerFact::Boarded { .. } => {
            parts.extend([Line, Stop, Vehicle, Arrival]);
            parts.extend(place);
        }
        PlayerFact::Arrived => {}
        other => panic!("{other:?}"),
    }
    parts
}

/// Changes a part of a fact by `amount`, which picks another one where the part is no number.
fn change(time: &mut u64, kind: &mut PlayerFact, part: Part, amount: i64) {
    let number = |n: u32| {
        let n = i64::from(n).saturating_add(amount);
        n.clamp(0, u32::MAX.into()) as u32
    };
    let pick = |held: &mut PathId, others: &[&str]| {
        let found = amount.rem_euclid(others.len() as i64 + 1) as usize;
        if let Some(other) = others.get(found) {
            *held = id(other);
        }
    };
    let texts = [CAMP, HALT, END, LOOP];
    match (part, kind) {
        (Part::Time, _) => *time = time.saturating_add_signed(amount),
        // Bounded: a replay runs the ticks of every hour of a wait.
        (Part::Duration, PlayerFact::Waited { duration }) => {
            let found = duration.0.saturating_add_signed(amount);
            duration.0 = found.min(1_000 * HOUR);
        }
        (Part::Body, PlayerFact::Moved { to: place })
        | (Part::Body, PlayerFact::Boarded { place, .. }) => {
            pick(&mut place.body, &[OTHER_MOON]);
        }
        (Part::Coordinate(k), PlayerFact::Moved { to: place })
        | (Part::Coordinate(k), PlayerFact::Boarded { place, .. }) => {
            place.coordinates[k] += amount as f64;
        }
        (Part::Centre, PlayerFact::Moved { to: place })
        | (Part::Centre, PlayerFact::Boarded { place, .. }) => place.coordinates = [0.0; 3],
        (Part::Line, PlayerFact::Bought { line, .. })
        | (Part::Line, PlayerFact::Boarded { line, .. }) => pick(line, &texts),
        (Part::Stop, PlayerFact::Bought { to, .. })
        | (Part::Stop, PlayerFact::Boarded { to, .. }) => pick(to, &texts),
        (Part::Vehicle, PlayerFact::Boarded { vehicle, .. }) => *vehicle = number(*vehicle),
        (Part::Arrival, PlayerFact::Boarded { arrival, .. }) => {
            arrival.0 = arrival.0.saturating_add_signed(amount);
        }
        (Part::Price, PlayerFact::Bought { price, .. }) => *price = number(*price),
        (Part::Balance, PlayerFact::Bought { balance, .. }) => {
            *balance = balance.saturating_add_signed(amount);
        }
        (part, kind) => panic!("{part:?} of {kind:?}"),
    }
}

/// By how much a part of a fact is changed.
fn amounts() -> impl Strategy<Value = i64> {
    let hour = HOUR as i64;
    prop_oneof![
        -2..=2_i64,
        prop::sample::select(vec![24, -24, hour, -hour, 10 * hour, i64::MIN, i64::MAX]),
        -1_000 * hour..=1_000 * hour,
        // Around the most vehicles of a line.
        995..=1_000_i64,
        any::<i64>(),
    ]
}

/// The save of `core` with these facts in place of its own.
fn with_log(core: &Core, facts: &[(u64, PlayerFact)]) -> String {
    let saved = text(core);
    let (head, _) = saved.split_once("{\"fact\"").unwrap();
    let end = match facts.last() {
        Some((time, PlayerFact::Waited { duration })) => time.saturating_add(duration.0),
        Some((time, _)) => *time,
        None => 0,
    };
    let was = format!("\"time\":{},\"generators\"", core.time().0);
    assert!(head.contains(&was), "{head}");
    let mut found = head.replacen(&was, &format!("\"time\":{end},\"generators\""), 1);
    for (seq, (time, kind)) in facts.iter().enumerate() {
        found += &fact_line(seq, *time, kind);
        found += "\n";
    }
    found
}

proptest! {
    /// One fact of the log of two rides, or of a start of it, changed in one part. A replay has
    /// the world and asks it everything; a load has the log and the entity lines, here those of
    /// the game as it was. So both refuse the log, but for the changes named below.
    #[test]
    fn a_replay_and_a_load_agree_on_a_changed_log_of_two_rides(
        cut in any::<prop::sample::Index>(),
        which in any::<prop::sample::Index>(),
        part in any::<prop::sample::Index>(),
        amount in amounts(),
    ) {
        let full = two_rides_session();
        let first = full.facts().iter().position(|fact| {
            matches!(fact.kind(), FactKind::Player(PlayerFact::Arrived))
        });
        let first = first.expect("an arrival");
        // Each start of the log is a game, but for the one that ends with the arrival due.
        let cuts: Vec<_> = (0..full.facts().len()).filter(|&k| k + 1 != first).collect();
        let cut = cuts[cut.index(cuts.len())];
        let core = Core::replay(WITH_RIDE.clone(), 7, &full.facts()[..=cut]).unwrap();
        let facts: Vec<_> = core
            .facts()
            .iter()
            .map(|fact| match fact.kind() {
                FactKind::Player(kind) => (fact.time().0, kind.clone()),
                _ => panic!("{fact:?}"),
            })
            .collect();
        prop_assert_eq!(with_log(&core, &facts), text(&core));
        let after = |k: usize, kind: &dyn Fn(&PlayerFact) -> bool| {
            facts[k + 1..].iter().any(|(_, fact)| kind(fact))
        };
        let arrival = |kind: &PlayerFact| matches!(kind, PlayerFact::Arrived);
        let boarding = |kind: &PlayerFact| matches!(kind, PlayerFact::Boarded { .. });
        let purchase = |kind: &PlayerFact| matches!(kind, PlayerFact::Bought { .. });
        // The arrival of the ride under way, if the game is on one.
        let under_way = core.ride().map(|ride| ride.arrival.0);

        let at = which.index(facts.len());
        let parts = parts(&facts[at].1);
        let part = parts[part.index(parts.len())];
        let mut changed = facts.clone();
        let (time, kind) = &mut changed[at];
        change(time, kind, part, amount);
        // A longer or shorter wait moves the times behind it.
        if let (PlayerFact::Waited { duration: was }, PlayerFact::Waited { duration: now }) =
            (&facts[at].1, &changed[at].1)
        {
            let by = now.0 as i64 - was.0 as i64;
            for (time, _) in &mut changed[at + 1..] {
                *time = time.saturating_add_signed(by);
            }
        }
        let saved = with_log(&core, &changed);
        let loaded = Core::load(WITH_RIDE.clone(), saved.as_bytes());
        let replayed = Core::replay(WITH_RIDE.clone(), 7, &numbered(&changed));

        // Whatever replays is a game, and every save of a game loads.
        if let Ok(replayed) = &replayed {
            let again = Core::load(WITH_RIDE.clone(), &save(replayed));
            let again = again.unwrap_or_else(|e| panic!("{e}: {changed:?}"));
            prop_assert_eq!(again.0.state_hash(), replayed.state_hash());
        }

        let end = match changed.last() {
            Some((time, PlayerFact::Waited { duration })) => time + duration.0,
            Some((time, _)) => *time,
            None => 0,
        };
        // Whether the fact is the boarding of the ride under way.
        let riding = under_way.is_some() && boarding(&facts[at].1) && !after(at, &boarding);
        // Whether a load and a replay take the changed log. `None`: the world decides what the
        // replay says, and the load has no part in it.
        let (load, replay) = match (&changed[at].1, part) {
            _ if changed == facts => (true, Some(true)),
            // A load does not ask the world where a stop is. An arrival later in the log says
            // anew where the player is.
            (PlayerFact::Moved { .. }, Part::Coordinate(_)) => (after(at, &arrival), None),
            (PlayerFact::Moved { .. }, Part::Body) => (false, None),
            // Another ticket of the same price, if nothing after it names the ticket.
            (PlayerFact::Bought { .. }, Part::Line | Part::Stop) if !after(at, &boarding) => {
                (false, None)
            }
            // Nor what a vehicle is called.
            (PlayerFact::Boarded { vehicle, .. }, Part::Vehicle) => (*vehicle < 1_000, Some(false)),
            // Nor where the ride under way ends, or when.
            (PlayerFact::Boarded { .. }, Part::Coordinate(_)) if riding => (true, Some(false)),
            (PlayerFact::Boarded { arrival, .. }, Part::Arrival) if riding => {
                (arrival.0 > end, Some(false))
            }
            // Nor what the first fare was: a later purchase holds the balance after it.
            (PlayerFact::Bought { price, balance, .. }, Part::Price)
                if !facts[..at].iter().any(|(_, fact)| purchase(fact)) =>
            {
                let had = balance + u64::from(*price);
                (had <= u64::from(u32::MAX), Some(false))
            }
            // A wait before an arrival moves the arrival off its time.
            (PlayerFact::Waited { .. }, Part::Duration) if !after(at, &arrival) => {
                let in_time = under_way.is_none_or(|under_way| end < under_way);
                // Nor does a load ask when a vehicle leaves, so a wait before the boarding of
                // the ride under way can be another one.
                (in_time, Some(in_time && !after(at, &boarding)))
            }
            _ => (false, Some(false)),
        };
        let what = format!("{part:?} of fact {at} of {cut}, now {:?}", changed[at]);
        prop_assert_eq!(loaded.is_ok(), load, "load of {}: {:?}", what, loaded.err());
        if let Some(replay) = replay {
            let error = replayed.as_ref().err();
            prop_assert_eq!(replayed.is_ok(), replay, "replay of {}: {:?}", what, error);
        }
    }
}

/// ADR 0006, W6: a ride that a save has, in a world that has changed since, and what `Board`
/// refuses there.
#[test]
fn each_call_has_an_answer_on_a_ride_in_a_changed_world() {
    let ride = ride_session();
    let waiting = text(&with_ticket(&WITH_RIDE));
    let riding = text(&ride);
    let changed = |name: &str, records: &str| {
        let packs: [(&str, &[(&str, &str)]); 2] = [
            (MANIFEST, &[("world.toml", PACK)]),
            (RIDE_MANIFEST, &[("ride.toml", records)]),
        ];
        setting_of_packs(name, &packs)
    };
    let replaced = |from: &str, to: &str| {
        assert!(RIDE_PACK.contains(from), "{from}");
        RIDE_PACK.replace(from, to)
    };
    let stop = |site: &str| format!("    \"{site}\",\n");
    let line = id(LOOP);
    let end = entity(&ride, &id(END)).position;
    // The third stop is no longer on the line.
    let shorter = replaced(&stop(END), "");
    let without_line = RIDE_PACK.split("# From the camp").next().unwrap();
    let cases = [
        (
            "no-line",
            without_line.to_owned(),
            CommandError::NoSuchLine(line.clone()),
        ),
        ("shorter", shorter, CommandError::NoSuchStop(id(END))),
        (
            "no-seats",
            replaced("capacity = 1", "capacity = 0"),
            CommandError::NoSeats(line.clone()),
        ),
        // Vehicle 1 is gone, or runs another way.
        (
            "one-vehicle",
            replaced("vehicles = 2", "vehicles = 1"),
            CommandError::NoTicket,
        ),
        (
            "other-times",
            replaced("minutes = 30", "minutes = 7"),
            CommandError::NoTicket,
        ),
        (
            "no-gravity",
            replaced("gm = 1.0e7\n", "radius = 1_500.0\n"),
            CommandError::NoTicket,
        ),
    ];
    for (name, records, error) in cases {
        let setting = changed(&format!("ride-{name}"), &records);
        if error != CommandError::NoTicket {
            let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &waiting);
            assert_eq!(core.boarding(), Err(error.clone()), "{name}");
            assert_unchanged(&mut core, Command::Board, error);
        }
        let (mut core, _) = load_changed(&setting, GeneratorSet::standard(), &riding);
        let found = core.ride().unwrap();
        let kept = ride.ride().unwrap();
        assert_eq!(
            (found.line, found.vehicle, found.to, found.arrival),
            (kept.line, kept.vehicle, kept.to, kept.arrival),
            "{name}"
        );
        assert_eq!(found.position, core.player().position);
        // Without its way the player is where they boarded.
        if ["no-line", "one-vehicle"].contains(&name) {
            assert_eq!(found.position, entity(&ride, &id(CAMP)).position, "{name}");
        }
        assert_eq!(core.boarding(), Err(CommandError::Riding), "{name}");
        assert_unchanged(&mut core, Command::Board, CommandError::Riding);
        let travel = Command::Travel { to: id(END) };
        assert_unchanged(&mut core, travel, CommandError::Riding);
        assert_eq!(core.step(), Ok(vec![]), "{name}");
        core.nearby(10.0).unwrap();
        let left = left(&core);
        wait(&mut core, left);
        assert_eq!(core.ride(), None, "{name}");
        assert_at_the_end(&core, &end);
        assert_unchanged(&mut core, Command::Board, CommandError::NoTicket);
        load_changed(&setting, GeneratorSet::standard(), &text(&core));
    }
}

proptest! {
    /// The sample save with a ride, with up to three bytes changed, gives an error or a game,
    /// whose save loads, and which rides on.
    #[test]
    fn a_broken_save_with_a_ride_is_an_error_or_a_game(
        edits in vec((any::<prop::sample::Index>(), 0..4u8, any::<u8>()), 1..=3),
    ) {
        let load = |save: &[u8]| Core::load(WITH_RIDE.clone(), save).map(|(core, _)| core);
        let mut bytes = RIDE_GOLDEN.as_bytes().to_vec();
        for (at, edit, by) in edits {
            let at = at.index(bytes.len());
            let digit = b'0' + by % 10;
            match edit {
                0 => bytes[at] = by,
                1 => bytes[at] = digit,
                2 => _ = bytes.remove(at),
                _ => bytes.insert(at, digit),
            }
        }
        if let Ok(mut core) = load(&bytes) {
            let before = save(&core);
            let again = load(&before).unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(save(&again), before);
            _ = core.step();
            _ = core.command(Command::Wait { duration: GameTime(2 * HOUR) });
            let again = load(&save(&core)).unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(again.state_hash(), core.state_hash());
        }
    }
}

/// ADR 0006, W6: `Board` and the query of a ride on a body that has lost its regions.
#[test]
fn boarding_is_refused_where_the_world_has_no_regions() {
    let pack = around_the_ship();
    let whole = changed_ship("ride-whole", PACK, &pack);
    // A site has to be in a region, so the yard goes too.
    let kept: Vec<_> = pack.split("\n[[").filter(|r| !r.contains(YARD)).collect();
    let world = without_regions(OTHER_MOON);
    let bare = changed_ship("ride-bare", &world, &kept.join("\n[["));
    let mut core = Core::new_game(whole, 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    buy(&mut core, LOOP, HALT).unwrap();
    go(&mut core, &above_other_moon());
    let (mut core, _) = load_changed(&bare, GeneratorSet::standard(), &text(&core));
    let error = CommandError::NotAtStop(id(LOOP));
    assert_eq!(core.boarding(), Err(error.clone()));
    assert_unchanged(&mut core, Command::Board, error);
    assert_eq!(core.ride(), None);
}

// -- the ship: refit -----------------------------------------------------------------

/// The sample save of format 1 with refits of the ship, one of them before its first take-off.
const REFIT_GOLDEN: &str = include_str!("../../../golden/saves/v1-refit.jsonl");

/// [`SAMPLE`] with money for the player, a ship with one empty bay, module kinds, a gravity on
/// both moons and a settlement on each. The ship stands at the one on the first moon.
static WITH_REFIT: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-refit/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

const DOCK: &str = "auth:/rim/lode/pebble/r0-3-3/dock";

fn refit_command(bay: u32, module: &str) -> Command {
    let module = module.to_owned();
    Command::Refit { bay, module }
}

fn refit(core: &mut Core, bay: u32, module: &str) -> Result<Vec<Event>, CommandError> {
    core.command(refit_command(bay, module))
}

/// Puts the player at the place of the ship, if it stands.
fn beside(core: &mut Core) {
    let ship = core.ship().unwrap().unwrap();
    if !ship.aboard() {
        go(core, &ship.position);
    }
}

/// A game with the player beside the ship.
fn at_the_ship() -> Core {
    let mut core = Core::new_game(WITH_REFIT.clone(), 7).unwrap();
    beside(&mut core);
    core
}

/// From the ground at one of the two settlements to the ground at the other.
fn fly_over(core: &mut Core) {
    beside(core);
    let there = core.ship().unwrap().unwrap().site == Some(id(DOCK));
    core.command(Command::TakeOff).unwrap();
    let (moon, site) = if there {
        (OTHER_MOON, YARD)
    } else {
        (MOON, DOCK)
    };
    jump(core, moon).unwrap();
    land(core, site).unwrap();
}

/// Checks that the save loads and is written back with the same bytes, and that the load and a
/// replay of the log both give this game.
fn assert_refit_saved(core: &Core) {
    let saved = text(core);
    let load = Core::load(WITH_REFIT.clone(), saved.as_bytes());
    let (again, report) = load.unwrap_or_else(|e| panic!("{e}: {saved}"));
    assert_eq!(report.differences, []);
    assert_eq!(text(&again), saved);
    let replayed = Core::replay(WITH_REFIT.clone(), 7, again.facts());
    let replayed = replayed.unwrap_or_else(|e| panic!("{e}: {saved}"));
    for other in [again, replayed] {
        assert_eq!(other.state_hash(), core.state_hash(), "{saved}");
        assert_eq!(other.ship(), core.ship(), "{saved}");
        assert_eq!(other.money(), core.money(), "{saved}");
        assert_eq!(other.ticket(), core.ticket(), "{saved}");
        assert_eq!(other.player(), core.player(), "{saved}");
    }
}

fn modules(core: &Core) -> Vec<String> {
    core.ship().unwrap().unwrap().modules
}

/// R4 of Issue 299: the line of the ship has the fuel of the end, and the jump before the refit
/// had another.
#[test]
fn a_save_after_a_flight_and_then_a_refit_without_the_tank_loads() {
    let mut core = at_the_ship();
    fly_over(&mut core);
    assert_eq!(core.ship().unwrap().unwrap().fuel, 40);
    beside(&mut core);
    refit(&mut core, 1, "").unwrap();
    assert_eq!(core.ship().unwrap().unwrap().fuel, 0);
    assert_refit_saved(&core);
}

/// R4 of Issue 299: a refit is then the first fact of the ship and of money, and the line has
/// the ship where it was before the flight, aboard, or at another site.
#[test]
fn a_save_with_a_refit_before_the_first_take_off_loads() {
    let mut core = at_the_ship();
    refit(&mut core, 1, "drive").unwrap();
    assert_refit_saved(&core);
    core.command(Command::TakeOff).unwrap();
    assert_refit_saved(&core);
    jump(&mut core, OTHER_MOON).unwrap();
    assert_refit_saved(&core);
    land(&mut core, YARD).unwrap();
    assert_eq!(core.ship().unwrap().unwrap().site, Some(id(YARD)));
    assert_refit_saved(&core);
}

/// R4 of Issue 299.
#[test]
fn a_save_with_a_ship_without_modules_loads() {
    let mut core = at_the_ship();
    for bay in [2, 1, 0] {
        refit(&mut core, bay, "").unwrap();
    }
    assert!(modules(&core).is_empty());
    assert_refit_saved(&core);
    // And with a flight before, for which the modules had another list.
    let mut core = at_the_ship();
    fly_over(&mut core);
    beside(&mut core);
    for bay in [2, 1, 0] {
        refit(&mut core, bay, "").unwrap();
    }
    assert_refit_saved(&core);
}

/// R4 of Issue 299: each flight is with the fuel that the refit before it left.
#[test]
fn a_save_with_refits_and_flights_between_them_loads() {
    let mut core = at_the_ship();
    for (bay, module) in [(1, "drive"), (1, ""), (1, "heavy-engine"), (0, "tank")] {
        fly_over(&mut core);
        beside(&mut core);
        refit(&mut core, bay, module).unwrap();
        assert_refit_saved(&core);
    }
    fly_over(&mut core);
    assert_refit_saved(&core);
}

/// The ride setting with the ship, the settlements and the module kinds of the refit sample.
static RIDE_AND_REFIT: LazyLock<Setting> = LazyLock::new(|| {
    let packs: [(&str, &[(&str, &str)]); 3] = [
        (MANIFEST, &[("world.toml", PACK)]),
        (RIDE_MANIFEST, &[("ride.toml", RIDE_PACK)]),
        (REFIT_MANIFEST, &[("refit.toml", REFIT_PACK)]),
    ];
    setting_of_packs("ride-and-refit", &packs)
});

#[test]
fn a_ticket_stays_held_over_a_refit() {
    let setting = &*RIDE_AND_REFIT;
    let mut core = with_ticket(setting);
    let held = core.ticket();
    let money = core.money();
    assert!(held.is_some());
    beside(&mut core);
    refit(&mut core, 1, "").unwrap();
    assert_eq!((core.ticket(), core.money()), (held.clone(), money + 30));
    let saved = text(&core);
    let (again, _) = Core::load(setting.clone(), saved.as_bytes()).unwrap();
    assert_eq!((again.ticket(), text(&again)), (held, saved));
    let replayed = Core::replay(setting.clone(), 7, again.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// What a player can do with the ship, and between: refits of any bay with any kind, flights in
/// parts, waits, steps, and a save that the game goes on from.
fn act(core: &mut Core, act: u8, bay: u32, module: &str) {
    match act {
        // A refusal changes nothing, and most acts can be refused.
        0..=3 => {
            beside(core);
            _ = refit(core, bay, module);
        }
        4 => {
            beside(core);
            _ = core.command(Command::TakeOff);
        }
        5 => _ = jump(core, MOON).or_else(|_| jump(core, OTHER_MOON)),
        6 => _ = land(core, DOCK).or_else(|_| land(core, YARD)),
        7 => wait(core, u64::from(bay) * 100 + 1),
        8 => {
            for _ in 0..bay * 20 + 1 {
                core.set_move_input([0.0, 1.0], 0.0);
                core.set_flight_input(Input {
                    thrust: [0.0, 1.0, 0.0],
                    turn: [0.0, 0.0, 1.0],
                    assistance: true,
                });
                _ = core.step().unwrap();
            }
        }
        _ => {
            let load = Core::load(WITH_REFIT.clone(), &save(core));
            *core = load.unwrap_or_else(|e| panic!("{e}")).0;
        }
    }
}

/// Any module that a refit can name: each kind of the setting, none, and one that no pack has.
fn any_module() -> impl Strategy<Value = &'static str> {
    const NAMES: [&str; 7] = [
        "",
        "cockpit",
        "tank",
        "drive",
        "engine",
        "heavy-engine",
        "nothing",
    ];
    proptest::sample::select(&NAMES[..])
}

proptest! {
    /// A3 of Issue 299: save, load, save gives the same bytes after a refit, and a replay the
    /// same state hash, whatever is done between.
    #[test]
    fn a_game_with_refits_saves_loads_and_replays_the_same(
        acts in vec((0..10_u8, 0..5_u32, any_module()), 0..14),
    ) {
        let mut core = at_the_ship();
        for (which, bay, module) in acts {
            act(&mut core, which, bay, module);
            assert_refit_saved(&core);
        }
    }
}

/// The session that made `golden/saves/v1-refit.jsonl`: a new game, at the ship the tank changed
/// for a jump drive before the first take-off, a take-off, a jump to the other moon, a landing at
/// the yard there, and there the drive changed for a tank and the engine for the heavy one.
fn refit_session() -> Core {
    let mut core = at_the_ship();
    refit(&mut core, 1, "drive").unwrap();
    core.command(Command::TakeOff).unwrap();
    jump(&mut core, OTHER_MOON).unwrap();
    land(&mut core, YARD).unwrap();
    refit(&mut core, 1, "tank").unwrap();
    refit(&mut core, 2, "heavy-engine").unwrap();
    core
}

/// AGENTS.md, rule 7, for the fact of a refit, and R3 of Issue 299.
#[test]
fn the_sample_save_with_a_refit_loads_and_is_written_back() {
    let load = Core::load(WITH_REFIT.clone(), REFIT_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(REFIT_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(REFIT_GOLDEN));
    let ship = core.ship().unwrap().unwrap();
    assert_eq!(ship.site, Some(id(YARD)));
    assert_eq!(ship.modules, ["cockpit", "tank", "heavy-engine"]);
    // 1,000, less 200 - 30 for the drive, more 200 - 30 back, less 300 - 100 for the engine.
    assert_eq!((ship.fuel, core.money()), (40, 800));
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_refit() {
    let core = refit_session();
    assert_eq!(text(&core), written_now(REFIT_GOLDEN));
    let (loaded, _) = Core::load(WITH_REFIT.clone(), REFIT_GOLDEN.as_bytes()).unwrap();
    let replayed = Core::replay(WITH_REFIT.clone(), 7, loaded.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(REFIT_GOLDEN));
}

/// The `refitted` of a refit at the place of the ship of `core`, with these modules, a tank of
/// `fuel`, and `balance` left after `paid` and `returned`.
fn refitted(core: &Core, modules: &[&str], fuel: u32, money: (u32, u32, u64)) -> PlayerFact {
    let ship = core.ship().unwrap().unwrap();
    let (paid, returned, balance) = money;
    PlayerFact::Refitted {
        site: ship.site.expect("a landed ship"),
        position: ship.position,
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        fuel,
        paid,
        returned,
        balance,
    }
}

/// Loads `save` of [`WITH_REFIT`] with these facts behind it.
fn refit_load(save: &str, facts: &[PlayerFact]) -> (String, Option<LoadError>) {
    let load = Core::load(WITH_REFIT.clone(), save.as_bytes());
    let changed = with_facts_after(&load.unwrap().0, save, facts);
    let found = Core::load(WITH_REFIT.clone(), changed.as_bytes()).err();
    (changed, found)
}

/// Checks that the load refuses the last of these facts behind `save`, and says this.
fn assert_refit_refused(save: &str, facts: &[PlayerFact], message: &str) {
    let (changed, found) = refit_load(save, facts);
    let line = changed.lines().count();
    match found {
        Some(LoadError::Line {
            line: at,
            message: found,
        }) => assert!(at == line && found == message, "{facts:?}: {at}: {found}"),
        other => panic!("{facts:?}: {other:?}"),
    }
}

/// Checks that the load takes these facts behind `save` line by line, and only finds at the end
/// that the entity lines or the header say something else.
fn assert_refit_follows(save: &str, facts: &[PlayerFact]) {
    let found = refit_load(save, facts).1;
    assert!(
        matches!(found, Some(LoadError::Facts { .. })),
        "{facts:?}: {found:?}"
    );
}

/// R5 of Issue 299, behind a game that has flown, refitted and stands at the yard with 800.
#[test]
fn a_load_refuses_a_refit_that_cannot_be() {
    let core = refit_session();
    let save = text(&core);
    let modules = ["cockpit", "tank"];
    let good = refitted(&core, &modules, 40, (0, 300, 1_100));
    assert_refit_follows(&save, std::slice::from_ref(&good));

    // The balance is that before, plus what came back, less what was paid.
    for balance in [1_099, 1_101] {
        let wrong = refitted(&core, &modules, 40, (0, 300, balance));
        assert_refit_refused(&save, &[wrong], CANNOT);
    }
    let more_back = refitted(&core, &modules, 40, (0, 2_000, 1_100));
    assert_refit_refused(&save, &[more_back], CANNOT);
    // And not by wrapping round.
    let huge = refitted(&core, &modules, 40, (u32::MAX, 0, u64::MAX));
    assert_refit_refused(&save, &[huge], CANNOT);

    // Where the ship stands, at its site and its place.
    let PlayerFact::Refitted { site, position, .. } = good.clone() else {
        unreachable!();
    };
    let with = |at: &str, to: Position| match good.clone() {
        PlayerFact::Refitted {
            modules,
            fuel,
            paid,
            returned,
            balance,
            ..
        } => PlayerFact::Refitted {
            site: id(at),
            position: to,
            modules,
            fuel,
            paid,
            returned,
            balance,
        },
        _ => unreachable!(),
    };
    let beside = moved_by(&position, [1.0, 0.0, 0.0]);
    assert_refit_refused(&save, &[with(YARD, beside)], CANNOT);
    let other = "auth:/rim/lode/pebble-2/r0-3-3/barn";
    assert_refit_refused(&save, &[with(other, position.clone())], CANNOT);
    let dock = CommandError::NoSuchSite(id(DOCK)).to_string();
    assert_refit_refused(&save, &[with(DOCK, position.clone())], &dock);
    let centre = CommandError::NoSuchPlace.to_string();
    let middle = higher(&position, 0.0);
    assert_refit_refused(&save, &[with(site.as_str(), middle)], &centre);

    // From farther than 15 m.
    let moved = |to: Position| PlayerFact::Moved { to };
    let near = moved(moved_by(&position, [14.9, 0.0, 0.0]));
    assert_refit_follows(&save, &[near, good.clone()]);
    let far = moved(moved_by(&position, [15.1, 0.0, 0.0]));
    let message = CommandError::TooFarFromShip.to_string();
    assert_refit_refused(&save, &[far, good.clone()], &message);

    let bad = refitted(&core, &["a/b"], 40, (0, 0, 800));
    let name = "\"a/b\" is no plain name of at most 64 bytes";
    assert_refit_refused(&save, &[bad], name);

    let dying = PlayerFact::Endured {
        health: 1,
        oxygen: 120,
        temperature: 0,
        radiation: 0,
        toxins: 0,
    };
    let dead = CommandError::Dead.to_string();
    let hour = waited(GameTime(HOUR));
    assert_refit_refused(&save, &[dying, hour, good.clone()], &dead);

    // Aboard.
    let to = higher(&position, 1.5);
    let took_off = [waited(SEQUENCE), PlayerFact::TookOff { to }];
    let aboard = CommandError::Aboard.to_string();
    let facts = [&took_off[..], std::slice::from_ref(&good)].concat();
    assert_refit_refused(&save, &facts, &aboard);
}

/// A jump after a refit has not used fuel that the refit left without the wait for that. It can
/// have more: the tanks of changed packs can have filled since.
#[test]
fn a_load_refuses_a_jump_with_less_fuel_than_a_refit_left_and_no_wait_for_it() {
    let core = refit_session();
    let save = text(&core);
    let at = core.player().position.clone();
    let to = higher(&at, 1.5);
    let jumped = |fuel| {
        let there = Position {
            body: id(MOON),
            ..to.clone()
        };
        [
            refitted(&core, &["cockpit", "tank"], 7, (0, 330, 1_130)),
            waited(SEQUENCE),
            PlayerFact::TookOff { to: to.clone() },
            waited(GameTime(2 * HOUR)),
            PlayerFact::Jumped { to: there, fuel },
        ]
    };
    for fuel in [7, 8, 40] {
        assert_refit_follows(&save, &jumped(fuel));
    }
    assert_refit_refused(&save, &jumped(6), CANNOT);
}

/// Why more fuel follows (Issue 308): under packs that made the tank larger it fills faster. The
/// game is played under them from a save made before, and the load takes it under either packs,
/// as the log does not say what a tank holds. A replay has the packs, and refuses it.
#[test]
fn a_jump_with_more_fuel_than_a_refit_left_loads_where_changed_packs_filled_the_tank() {
    let mut core = at_the_ship();
    // So that the refit is not at the start of the game.
    wait(&mut core, GameTime::DAY.0);
    refit(&mut core, 0, "drive").unwrap();
    assert_eq!(core.ship().unwrap().unwrap().fuel, 40);
    let saved = text(&core);

    let larger = REFIT_PACK.replace("fuel_capacity = 40", "fuel_capacity = 1_000");
    assert_ne!(larger, REFIT_PACK);
    let packs: [(&str, &[(&str, &str)]); 2] = [
        (MANIFEST, &[("world.toml", PACK)]),
        (REFIT_MANIFEST, &[("refit.toml", &larger)]),
    ];
    let larger = setting_of_packs("larger-tank", &packs);
    let load = |setting: &Setting, save: &str| {
        let load = Core::load(setting.clone(), save.as_bytes());
        load.unwrap_or_else(|e| panic!("{e}: {save}")).0
    };
    let mut core = load(&larger, &saved);
    core.command(Command::TakeOff).unwrap();
    wait(&mut core, GameTime::DAY.0);
    jump(&mut core, OTHER_MOON).unwrap();
    let fuel = core.ship().unwrap().unwrap().fuel;
    // The tank fills from the refit: 24.5 hours of 10 days give 102 of 1000 units.
    assert_eq!(fuel, 40 + 102);

    let saved = text(&core);
    assert_eq!(text(&load(&larger, &saved)), saved);
    let small = load(&WITH_REFIT, &saved);
    assert_eq!(small.ship().unwrap().unwrap().fuel, fuel);
    assert!(Core::replay(WITH_REFIT.clone(), 7, small.facts()).is_err());
}

/// R5 of Issue 299: where a refit is the first fact of money, the player had before it no more
/// than a `player` record can give.
#[test]
fn a_load_holds_the_first_money_of_a_refit_to_what_a_record_can_give() {
    // A flight and back, so that the save has a line of the ship and none of money.
    let mut core = at_the_ship();
    core.command(Command::TakeOff).unwrap();
    land(&mut core, DOCK).unwrap();
    let save = text(&core);
    let most = u64::from(u32::MAX);
    // 30 is paid and 200 comes back.
    let with = |balance| refitted(&core, &["cockpit"], 0, (30, 200, balance));
    assert_refit_follows(&save, &[with(most + 170)]);
    assert_refit_refused(&save, &[with(most + 171)], CANNOT);
}

/// R4 of Issue 299: without a refit in the log too, once a jump or a landing has said what the
/// tanks hold, the next jump is held against it, whatever the ship's line says in the end.
#[test]
fn a_load_holds_a_jump_against_the_jump_or_the_landing_before_it() {
    let mut core = at_the_ship();
    let dock = core.ship().unwrap().unwrap().position;
    core.command(Command::TakeOff).unwrap();
    let save = text(&core);
    let up = core.player().position.clone();
    let jumped = |body: &str, fuel| PlayerFact::Jumped {
        to: Position {
            body: id(body),
            ..up.clone()
        },
        fuel,
    };
    let between = || waited(GameTime(2 * HOUR));

    let twice = [
        between(),
        jumped(OTHER_MOON, 39),
        between(),
        jumped(MOON, 40),
    ];
    assert_refit_refused(&save, &twice, CANNOT);

    let landed = PlayerFact::SetDown {
        site: id(DOCK),
        position: dock,
        fuel: 39,
    };
    let after_a_landing = |fuel| {
        [
            waited(SEQUENCE),
            landed.clone(),
            waited(SEQUENCE),
            PlayerFact::TookOff { to: up.clone() },
            between(),
            jumped(OTHER_MOON, fuel),
        ]
    };
    // The tank can have filled since the landing.
    assert_refit_follows(&save, &after_a_landing(40));
    // A unit that is gone took a jump between systems, which takes more than 12 hours.
    assert_refit_refused(&save, &after_a_landing(38), CANNOT);
}

/// R4 of Issue 299: a jump before the first refit of a log is not held against the fuel of the
/// ship's line, which the refit changed, and without a refit it is, at its own line.
#[test]
fn a_load_holds_a_jump_against_the_line_of_the_ship_only_without_a_refit() {
    let mut core = at_the_ship();
    core.command(Command::TakeOff).unwrap();
    jump(&mut core, OTHER_MOON).unwrap();
    let flown = text(&core);
    let line = 1 + flown.lines().position(|l| l.contains("jumped")).unwrap();
    let wrong = flown.replace(r#""fuel":40}}}}"#, r#""fuel":39}}}}"#);
    assert_ne!(wrong, flown);
    let load = Core::load(WITH_REFIT.clone(), wrong.as_bytes());
    let message = CANNOT.to_owned();
    assert_eq!(load.err(), Some(LoadError::Line { line, message }));
}

/// R4 of Issue 299: what the line of the ship has and no fact has said comes from the line, and
/// what a refit has said has to be in it.
#[test]
fn a_load_holds_the_line_of_a_refitted_ship_against_the_last_refit() {
    let save = text(&refit_session());
    let ship = save
        .lines()
        .find(|l| l.contains(r#""kind":"ship""#))
        .unwrap();
    let changed = |from: &str, to: &str| {
        assert!(ship.contains(from), "{ship}");
        let save = save.replace(ship, &ship.replace(from, to));
        Core::load(WITH_REFIT.clone(), save.as_bytes()).err()
    };
    let error = Some(LoadError::Facts { what: "ship" });
    assert_eq!(changed(r#""fuel":40"#, r#""fuel":39"#), error);
    assert_eq!(changed(r#""heavy-engine""#, r#""engine""#), error);
    assert_eq!(changed(YARD, DOCK), error);
}

/// R5 of Issue 299, where the log never says where the player was: they started beside the
/// ship, as the line of the player says.
#[test]
fn a_load_refuses_a_refit_far_from_where_the_player_started() {
    let near = REFIT_PACK.replace("position = [-20.0, 0.0]", "position = [0.0, 0.0]");
    let world = PACK.replace("position = [0.0, 0.0, -1.0]", "position = [1.0, 0.0, 0.0]");
    let packs: [(&str, &[(&str, &str)]); 2] = [
        (MANIFEST, &[("world.toml", &world)]),
        (REFIT_MANIFEST, &[("refit.toml", &near)]),
    ];
    let setting = setting_of_packs("refit-at-start", &packs);
    let core = Core::new_game(setting.clone(), 7).unwrap();
    let dock = entity(&core, &id(DOCK)).position;
    // The ship is at the centre of its settlement, and the player is to start there.
    let at = dock.coordinates.map(|x| format!("{x:?}")).join(", ");
    let world = PACK.replace("position = [0.0, 0.0, -1.0]", &format!("position = [{at}]"));
    let packs: [(&str, &[(&str, &str)]); 2] = [
        (MANIFEST, &[("world.toml", &world)]),
        (REFIT_MANIFEST, &[("refit.toml", &near)]),
    ];
    let setting = setting_of_packs("refit-by-the-start", &packs);
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    refit(&mut core, 1, "").unwrap();
    assert_eq!(core.facts().len(), 1, "no move before the refit");
    let saved = text(&core);
    let load = |save: &str| Core::load(setting.clone(), save.as_bytes()).err();
    assert_eq!(load(&saved), None);
    // The player's line, moved 20 m: no fact says that they were beside the ship.
    let player = saved.lines().nth(1).unwrap();
    let mut here = core.player().position.coordinates;
    let was = serde_json::to_string(&here).unwrap();
    here[2] += 20.0;
    let moved = player.replace(&was, &serde_json::to_string(&here).unwrap());
    assert_ne!(player, moved);
    let what = "place of the player";
    let far = saved.replace(player, &moved);
    assert_eq!(load(&far), Some(LoadError::Facts { what }));
}

/// R5 of Issue 299: a refit as the first fact has the player by the ship, so a take-off or a
/// boarding behind it, with no move between, is from that body.
#[test]
fn a_load_holds_a_take_off_and_a_boarding_to_the_body_of_a_refit() {
    let records = |ship_at: &str| {
        let ship = REFIT_PACK
            .replace(
                &format!("site = \"{DOCK}\""),
                &format!("site = \"{ship_at}\""),
            )
            .replace("position = [-20.0, 0.0]", "position = [0.0, 0.0]");
        assert_ne!(ship, REFIT_PACK);
        ship
    };
    // The ship is to stand at the stop, and the player is to start there, with no move in the log.
    let camp_record = format!("\n[[site]]\nid = \"{CAMP}\"\nkind = \"settlement\"\n");
    let records = format!("{}{camp_record}", records(CAMP));
    let setting_at = |name: &str, position: &str| {
        let world = PACK.replace("position = [0.0, 0.0, -1.0]", position);
        let packs: [(&str, &[(&str, &str)]); 3] = [
            (MANIFEST, &[("world.toml", &world)]),
            (RIDE_MANIFEST, &[("ride.toml", RIDE_PACK)]),
            (REFIT_MANIFEST, &[("refit.toml", &records)]),
        ];
        setting_of_packs(name, &packs)
    };
    let away = setting_at("refit-away-from-the-stop", "position = [0.0, 0.0, -1.0]");
    let camp = entity(&Core::new_game(away, 7).unwrap(), &id(CAMP)).position;
    let at = camp.coordinates.map(|x| format!("{x:?}")).join(", ");
    let setting = setting_at("refit-at-the-stop", &format!("position = [{at}]"));

    let mut flown = Core::new_game(setting.clone(), 7).unwrap();
    refit(&mut flown, 1, "").unwrap();
    wait(&mut flown, SEQUENCE.0);
    flown.command(Command::TakeOff).unwrap();
    let mut rode = Core::new_game(setting.clone(), 7).unwrap();
    refit(&mut rode, 1, "").unwrap();
    buy(&mut rode, LOOP, END).unwrap();
    board(&mut rode);
    for (core, facts, fact) in [(&flown, 3, "took_off"), (&rode, 4, "boarded")] {
        assert_eq!(core.facts().len(), facts, "no move before the refit");
        let saved = text(core);
        let load = |save: &str| Core::load(setting.clone(), save.as_bytes()).err();
        assert_eq!(load(&saved), None);
        // The same log with the place of the fact on the other moon.
        let line = saved.lines().last().unwrap();
        assert!(line.contains(fact), "{line}");
        let body = format!("\"body\":\"{MOON}\"");
        let elsewhere = line.replace(&body, &format!("\"body\":\"{OTHER_MOON}\""));
        assert_ne!(line, elsewhere);
        let found = load(&saved.replace(line, &elsewhere));
        let line = saved.lines().count();
        let message = "the fact cannot follow those before it".to_string();
        assert_eq!(found, Some(LoadError::Line { line, message }), "{fact}");
    }

    // The line of the player is held to that body too, on the ride and once it has ended.
    let load = |save: &str| Core::load(setting.clone(), save.as_bytes()).err();
    let moon = format!("\"body\":\"{MOON}\"");
    let elsewhere = format!("\"body\":\"{OTHER_MOON}\"");
    let riding = text(&rode);
    let to_the_end = left(&rode);
    wait(&mut rode, to_the_end);
    assert_eq!(rode.ride(), None);
    for save in [&riding, &text(&rode)] {
        assert_eq!(load(save), None);
        let player = save.lines().nth(1).unwrap();
        let moved = save.replace(player, &player.replace(&moon, &elsewhere));
        assert_ne!(*save, moved);
        let what = "place of the player";
        assert_eq!(load(&moved), Some(LoadError::Facts { what }));
    }
    // With the line and the boarding on the other moon, the boarding is refused where it is.
    let line = riding.lines().count();
    let message = "the fact cannot follow those before it".to_string();
    let both: String = riding
        .split_inclusive('\n')
        .enumerate()
        .map(|(at, text)| match at {
            1 => text.replace(&moon, &elsewhere),
            at if at + 1 == line => text.replace(&moon, &elsewhere),
            _ => text.to_owned(),
        })
        .collect();
    assert_eq!(load(&both), Some(LoadError::Line { line, message }));
}

/// What ADR 0006, D13 has a load ask of where the player is: each fact that needs them at a
/// place, behind each fact that says where they are. The logs are made by hand, on the entity
/// lines of a game, and a log that the load takes is taken line by line: what those lines say is
/// not compared.
#[test]
fn a_load_refuses_a_fact_where_the_log_does_not_have_the_player() {
    let setting = &*RIDE_AND_REFIT;
    let mut game = Core::new_game(setting.clone(), 7).unwrap();
    for item in [LAMP, COIL] {
        let at = entity(&game, &id(item)).position;
        go(&mut game, &at);
        take(&mut game, &id(item)).unwrap();
    }
    beside(&mut game);
    refit(&mut game, 1, "").unwrap();
    let entities: String = text(&game)
        .lines()
        .filter(|line| !line.starts_with("{\"fact\":"))
        .map(|line| format!("{line}\n"))
        .collect();
    let new = Core::new_game(setting.clone(), 7).unwrap();
    assert_eq!(game.time(), new.time(), "the header is that of a new game");

    let ship = game.ship().unwrap().unwrap();
    let (stands, fuel, balance) = (ship.position.clone(), ship.fuel, game.money());
    // A place on the body of the ship, and one on the other moon.
    let near = moved_by(&stands, [0.0, 0.0, 2.0]);
    let far = above_other_moon();
    let wait = |time: GameTime| PlayerFact::Waited { duration: time };
    let take_off = |to: &Position| PlayerFact::TookOff { to: to.clone() };
    let jumped = |to: &Position| PlayerFact::Jumped {
        to: to.clone(),
        fuel,
    };
    let set_down = |site: &str, position: &Position| PlayerFact::SetDown {
        site: id(site),
        position: position.clone(),
        fuel,
    };
    let refitted_at = |site: &str, position: &Position, modules: &[&str]| PlayerFact::Refitted {
        site: id(site),
        position: position.clone(),
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        fuel,
        paid: 0,
        returned: 0,
        balance,
    };
    let bought = PlayerFact::Bought {
        line: id(LOOP),
        to: id(END),
        price: 0,
        balance,
    };
    let boarded = |place: &Position, arrival: GameTime| PlayerFact::Boarded {
        line: id(LOOP),
        vehicle: 0,
        to: id(END),
        arrival,
        place: place.clone(),
    };
    let later = GameTime(100 * HOUR);
    let took = |item: &str| PlayerFact::Took { item: id(item) };
    let dropped = |item: &str, position: &Position| PlayerFact::Dropped {
        item: id(item),
        parent: id(CAMP),
        position: position.clone(),
    };
    let thrown = |position: &Position| PlayerFact::Threw {
        item: id(LAMP),
        parent: id(CAMP),
        position: position.clone(),
    };

    // What says where the player is, and where that is: on the body of the ship.
    let columns = [
        ("first", vec![], &near),
        ("move", vec![PlayerFact::Moved { to: near.clone() }], &near),
        ("drop", vec![took(COIL), dropped(COIL, &near)], &near),
        ("take-off", vec![wait(SEQUENCE), take_off(&near)], &near),
        (
            "jump",
            vec![
                wait(SEQUENCE),
                take_off(&far),
                wait(GameTime(2 * HOUR)),
                jumped(&near),
            ],
            &near,
        ),
        (
            "landing",
            vec![
                wait(SEQUENCE),
                take_off(&near),
                wait(SEQUENCE),
                set_down(DOCK, &stands),
            ],
            &stands,
        ),
        (
            "refit",
            vec![refitted_at(DOCK, &stands, &["cockpit"])],
            &near,
        ),
        (
            "arrival",
            vec![
                bought.clone(),
                boarded(&near, GameTime::HOUR),
                wait(GameTime::HOUR),
                PlayerFact::Arrived,
            ],
            &near,
        ),
    ];

    let cannot = "the fact cannot follow those before it".to_string();
    let aboard = CommandError::Aboard.to_string();
    let on_foot = CommandError::NotAboard.to_string();
    let too_far = CommandError::TooFarFromShip.to_string();
    let out_of_reach = CommandError::OutOfReach(id(LAMP)).to_string();
    let mut wrong = Vec::new();
    for (column, before, here) in &columns {
        let flies = matches!(*column, "take-off" | "jump");
        // What the load says of a fact that no game has here, or `None` where the log cannot
        // show that.
        let unless_aboard = |on_the_ground: Option<&String>| {
            if flies {
                Some(aboard.clone())
            } else {
                on_the_ground.filter(|_| *column != "first").cloned()
            }
        };
        let if_aboard = if flies { &cannot } else { &on_foot };
        // Each row: the fact; what is ahead of the column; the last facts of a log that no game
        // has and of one that a game can have; and what the load says of the first.
        let rows = [
            (
                "take-off",
                vec![],
                vec![wait(SEQUENCE), take_off(&far)],
                vec![wait(SEQUENCE), take_off(&near)],
                unless_aboard(Some(&cannot)),
            ),
            (
                "landing",
                vec![],
                vec![wait(SEQUENCE), set_down(YARD, &far)],
                vec![wait(SEQUENCE), set_down(DOCK, &stands)],
                Some(if_aboard.clone()),
            ),
            (
                "jump",
                vec![],
                vec![wait(GameTime(2 * HOUR)), jumped(&near)],
                vec![wait(GameTime(2 * HOUR)), jumped(&far)],
                Some(if_aboard.clone()),
            ),
            (
                "boarding",
                vec![],
                // Aboard, the purchase before it is refused already.
                if flies {
                    vec![boarded(&far, later)]
                } else {
                    vec![bought.clone(), boarded(&far, later)]
                },
                vec![bought.clone(), boarded(&near, later)],
                unless_aboard(Some(&cannot)),
            ),
            // A purchase holds no place.
            (
                "purchase",
                vec![],
                vec![bought.clone()],
                vec![bought.clone()],
                unless_aboard(None),
            ),
            (
                "refit",
                vec![],
                vec![refitted_at(YARD, &far, &["cockpit", "tank"])],
                vec![refitted_at(DOCK, &stands, &["cockpit", "tank"])],
                unless_aboard(Some(if matches!(*column, "landing" | "refit") {
                    &cannot
                } else {
                    &too_far
                })),
            ),
            (
                "drop",
                vec![took(LAMP)],
                vec![dropped(LAMP, &far)],
                vec![dropped(LAMP, here)],
                unless_aboard(Some(&cannot)),
            ),
            // A throw leaves the item where it landed, and a take needs the player by it.
            (
                "take",
                vec![took(LAMP)],
                vec![thrown(&far), took(LAMP)],
                vec![thrown(&near), took(LAMP)],
                unless_aboard(Some(&out_of_reach)),
            ),
            // An arrival is at the place of its boarding, which the row of that holds.
            (
                "arrival",
                vec![],
                vec![PlayerFact::Arrived],
                vec![],
                Some(CommandError::NotRiding.to_string()),
            ),
        ];
        for (row, first, bad, good, refused) in rows {
            let load = |facts: &[PlayerFact]| {
                let facts = [&first[..], before, facts].concat();
                let log = with_facts_after(&new, &entities, &facts);
                let found = Core::load(setting.clone(), log.as_bytes()).err();
                (log.lines().count(), found)
            };
            let taken = |facts: &[PlayerFact]| match load(facts).1 {
                None | Some(LoadError::Facts { .. }) => None,
                other => other,
            };
            let (line, found) = load(&bad);
            match &refused {
                Some(message) => {
                    let message = message.clone();
                    if found != Some(LoadError::Line { line, message }) {
                        wrong.push(format!("{row} after {column}: {found:?}"));
                    }
                }
                None if taken(&bad).is_some() => wrong.push(format!(
                    "{row} after {column}, which nothing shows: {found:?}"
                )),
                None => {}
            }
            // Where the fact is refused for what the player is, no log of it can be had.
            let never = refused
                .as_ref()
                .is_some_and(|message| [&aboard, &on_foot].contains(&message) || row == "arrival");
            if !never && let Some(found) = taken(&good) {
                wrong.push(format!("{row} after {column}, the good log: {found:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// How far a refit, with no move in the log, lets a drop and a take be from the ship.
#[test]
fn a_load_holds_a_drop_and_a_take_to_the_reach_of_the_ship_of_a_refit() {
    let setting = &*RIDE_AND_REFIT;
    let mut game = Core::new_game(setting.clone(), 7).unwrap();
    let at = entity(&game, &id(LAMP)).position;
    go(&mut game, &at);
    take(&mut game, &id(LAMP)).unwrap();
    beside(&mut game);
    refit(&mut game, 1, "").unwrap();
    let entities: String = text(&game)
        .lines()
        .filter(|line| !line.starts_with("{\"fact\":"))
        .map(|line| format!("{line}\n"))
        .collect();
    let new = Core::new_game(setting.clone(), 7).unwrap();
    let ship = game.ship().unwrap().unwrap();
    let refit_fact = refitted(&game, &["cockpit"], ship.fuel, (0, 0, game.money()));
    let item = id(LAMP);
    let took = PlayerFact::Took { item: item.clone() };
    let out_of_reach = CommandError::OutOfReach(item.clone()).to_string();
    let cannot = "the fact cannot follow those before it".to_string();
    // The ship reaches 15 m, and the player 3 m from where they are.
    for (metres, drops, takes) in [
        (14.9, true, true),
        (15.1, false, true),
        (17.9, false, true),
        (18.1, false, false),
    ] {
        let there = moved_by(&ship.position, [0.0, 0.0, metres]);
        let (parent, position) = (id(CAMP), there);
        let dropped = PlayerFact::Dropped {
            item: item.clone(),
            parent: parent.clone(),
            position: position.clone(),
        };
        let thrown = PlayerFact::Threw {
            item: item.clone(),
            parent,
            position,
        };
        for (facts, follows, message) in [
            (vec![refit_fact.clone(), dropped], drops, &cannot),
            (
                vec![thrown, refit_fact.clone(), took.clone()],
                takes,
                &out_of_reach,
            ),
        ] {
            let facts = [vec![took.clone()], facts].concat();
            let log = with_facts_after(&new, &entities, &facts);
            let found = Core::load(setting.clone(), log.as_bytes()).err();
            let line = log.lines().count();
            let message = message.clone();
            match found {
                None | Some(LoadError::Facts { .. }) => assert!(follows, "{metres} m: {facts:?}"),
                found => {
                    assert!(!follows, "{metres} m: {facts:?}: {found:?}");
                    assert_eq!(found, Some(LoadError::Line { line, message }), "{metres} m");
                }
            }
        }
    }
}

const REFIT_MANIFEST: &str = include_str!("fixtures/saves/v1-refit/pack/pack.toml");
const REFIT_PACK: &str = include_str!("fixtures/saves/v1-refit/pack/records/refit.toml");

/// R5 of Issue 299: a ride takes the player from the ship. So that the distance is not what
/// refuses it, the ship stands at the stop, which this setting makes a settlement.
#[test]
fn a_load_refuses_a_refit_on_a_ride() {
    let at_the_stop = REFIT_PACK
        .replace(&format!("site = \"{DOCK}\""), &format!("site = \"{CAMP}\""))
        .replace("position = [-20.0, 0.0]", "position = [0.0, 0.0]");
    assert_ne!(at_the_stop, REFIT_PACK);
    let camp_record = format!("\n[[site]]\nid = \"{CAMP}\"\nkind = \"settlement\"\n");
    let records = format!("{at_the_stop}{camp_record}");
    let packs: [(&str, &[(&str, &str)]); 3] = [
        (MANIFEST, &[("world.toml", PACK)]),
        (RIDE_MANIFEST, &[("ride.toml", RIDE_PACK)]),
        (REFIT_MANIFEST, &[("refit.toml", &records)]),
    ];
    let setting = setting_of_packs("refit-on-a-ride", &packs);
    let mut core = with_ticket(&setting);
    refit(&mut core, 1, "").unwrap();
    board(&mut core);
    // The command and the query refuse too.
    assert_eq!(core.refit_plan(0, ""), Err(CommandError::Riding));
    assert_unchanged(&mut core, refit_command(0, ""), CommandError::Riding);
    let save = text(&core);
    let fact = refitted(&core, &["cockpit"], 0, (0, 0, core.money()));
    let changed = with_facts_after(&core, &save, &[fact]);
    let found = Core::load(setting, changed.as_bytes()).err();
    let line = changed.lines().count();
    let message = CommandError::Riding.to_string();
    assert_eq!(found, Some(LoadError::Line { line, message }));
}

/// A replay applies `refitted` by the command that gives its modules, and refuses one that the
/// command does not give.
#[test]
fn a_replay_refuses_a_refit_that_the_command_does_not_give() {
    let core = refit_session();
    let facts = core.facts().to_vec();
    let at = facts.len() - 1;
    let FactKind::Player(PlayerFact::Refitted {
        site,
        position,
        modules,
        fuel,
        paid,
        returned,
        balance,
    }) = facts[at].kind().clone()
    else {
        panic!("{:?}", facts[at]);
    };
    let replay =
        |site: &PathId, position: &Position, modules: &[&str], numbers: (u32, u32, u32, u64)| {
            let (fuel, paid, returned, balance) = numbers;
            let kind = PlayerFact::Refitted {
                site: site.clone(),
                position: position.clone(),
                modules: modules.iter().map(|name| (*name).to_owned()).collect(),
                fuel,
                paid,
                returned,
                balance,
            };
            let mut changed = facts.clone();
            changed[at] = Fact::by_player(at as u64, facts[at].time(), kind);
            Core::replay(WITH_REFIT.clone(), 7, &changed).map(drop)
        };
    let names: Vec<&str> = modules.iter().map(String::as_str).collect();
    let numbers = (fuel, paid, returned, balance);
    assert_eq!(replay(&site, &position, &names, numbers), Ok(()));
    let wrong = Err(ReplayError::Fact { seq: at as u64 });
    for numbers in [
        (fuel + 1, paid, returned, balance),
        (fuel, paid + 1, returned, balance),
        (fuel, paid, returned + 1, balance),
        (fuel, paid, returned, balance + 1),
    ] {
        assert_eq!(replay(&site, &position, &names, numbers), wrong);
    }
    let elsewhere = moved_by(&position, [1.0, 0.0, 0.0]);
    assert_eq!(replay(&site, &elsewhere, &names, numbers), wrong);
    assert_eq!(replay(&id(DOCK), &position, &names, numbers), wrong);
    // What no single change makes of the list before, and what is as it was.
    for modules in [
        &["cockpit", "drive", "engine"][..],
        &["cockpit", "tank", "engine"],
        &["cockpit"],
        &["cockpit", "tank", "nothing"],
    ] {
        assert_eq!(
            replay(&site, &position, modules, numbers),
            wrong,
            "{modules:?}"
        );
    }
}

/// A refit changes one bay. Behind a refit the log has the modules that it left, so the load
/// holds the next one to them.
#[test]
fn a_load_holds_a_refit_to_one_bay_of_the_refit_before() {
    let mut core = at_the_ship();
    refit(&mut core, 1, "drive").unwrap();
    assert_eq!(modules(&core), ["cockpit", "drive", "engine"]);
    let save = text(&core);
    let fuel = core.ship().unwrap().unwrap().fuel;
    let next = |modules: &[&str]| refitted(&core, modules, fuel, (0, 0, core.money()));
    for good in [
        &["cockpit", "tank", "engine"][..],
        &["drive", "engine"],
        &["cockpit", "engine"],
        &["cockpit", "drive"],
        &["cockpit", "drive", "engine", "tank"],
    ] {
        assert_refit_follows(&save, &[next(good)]);
    }
    for bad in [
        &["cockpit", "drive", "engine"][..],
        &["cockpit", "tank", "heavy-engine"],
        &["cockpit"],
        &["cockpit", "drive", "engine", "tank", "tank"],
        &["cockpit", "tank", "drive", "engine"],
        &["cockpit", "engine", "drive"],
    ] {
        assert_refit_refused(&save, &[next(bad)], CANNOT);
    }
}

/// One value of a `refitted`, changed.
#[derive(Clone, Debug)]
enum RefitChange {
    Time { later: bool },
    Site,
    Position { by: f64 },
    Modules(Vec<&'static str>),
    Bay(prop::sample::Index, &'static str),
    Fuel,
    Paid,
    Returned,
    Balance,
}

fn any_change() -> impl Strategy<Value = RefitChange> {
    prop_oneof![
        any::<bool>().prop_map(|later| RefitChange::Time { later }),
        Just(RefitChange::Site),
        // Within reach of where the ship stands, and far from it.
        prop_oneof![Just(0.5), Just(1_000.0)].prop_map(|by| RefitChange::Position { by }),
        vec(any_module(), 0..6).prop_map(RefitChange::Modules),
        (any::<prop::sample::Index>(), any_module()).prop_map(|(at, m)| RefitChange::Bay(at, m)),
        Just(RefitChange::Fuel),
        Just(RefitChange::Paid),
        Just(RefitChange::Returned),
        Just(RefitChange::Balance),
    ]
}

/// Whether one refit can make `after` of `before`.
fn one_refit_apart(before: &[String], after: &[String]) -> bool {
    let differ = before.iter().zip(after).filter(|(a, b)| a != b).count();
    let without = |at: usize| {
        let mut rest = before.to_vec();
        rest.remove(at);
        rest
    };
    after.len() == before.len() && differ == 1
        || (0..before.len()).any(|at| without(at) == after)
        || after.len() == before.len() + 1 && after.starts_with(before)
}

proptest! {
    /// A replay and a load on a played log with one value of one `refitted` changed. The replay
    /// makes the fact again with the command and refuses every change. The load asks no world:
    /// it refuses at that fact what the facts show, and can take the other changes.
    #[test]
    fn a_load_and_a_replay_agree_on_a_changed_refit(
        acts in vec((0..10_u8, 0..5_u32, any_module()), 0..12),
        which in any::<prop::sample::Index>(),
        change in any_change(),
    ) {
        let mut core = at_the_ship();
        refit(&mut core, 1, "").unwrap();
        for (which, bay, module) in acts {
            act(&mut core, which, bay, module);
        }
        let facts = core.facts().to_vec();
        let refits: Vec<usize> = (0..facts.len())
            .filter(|at| {
                matches!(facts[*at].kind(), FactKind::Player(PlayerFact::Refitted { .. }))
            })
            .collect();
        let at = refits[which.index(refits.len())];

        let mut time = facts[at].time();
        let FactKind::Player(mut kind) = facts[at].kind().clone() else {
            unreachable!("a refit is a fact of the player");
        };
        let was = (time, kind.clone());
        let PlayerFact::Refitted { site, position, modules, fuel, paid, returned, balance } =
            &mut kind
        else {
            unreachable!("filtered");
        };
        let owned = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        match &change {
            RefitChange::Time { later } if *later || time.0 == 0 => time.0 += 1,
            RefitChange::Time { .. } => time.0 -= 1,
            RefitChange::Site => {
                let (region, _) = site.as_str().rsplit_once('/').unwrap();
                *site = id(&format!("{region}/elsewhere"));
            }
            RefitChange::Position { by } => position.coordinates[2] += by,
            RefitChange::Modules(names) => *modules = owned(names),
            RefitChange::Bay(bay, module) => {
                let bay = bay.index(modules.len() + 1);
                match (modules.get_mut(bay), *module) {
                    (Some(_), "") => _ = modules.remove(bay),
                    (Some(old), module) => module.clone_into(old),
                    (None, module) => modules.push(module.to_owned()),
                }
            }
            RefitChange::Fuel => *fuel += 1,
            RefitChange::Paid => *paid += 1,
            RefitChange::Returned => *returned += 1,
            RefitChange::Balance => *balance += 1,
        }
        prop_assume!((time, &kind) != (was.0, &was.1));

        let mut changed = facts.clone();
        changed[at] = Fact::by_player(at as u64, time, kind.clone());
        let replayed = Core::replay(WITH_REFIT.clone(), 7, &changed).map(drop);
        prop_assert_eq!(replayed, Err(ReplayError::Fact { seq: at as u64 }));

        // What the facts before this one show.
        let mut before = facts[..at].iter().filter_map(|fact| match fact.kind() {
            FactKind::Player(kind) => Some(kind),
            _ => None,
        });
        let fitted = before.clone().rev().find_map(|kind| match kind {
            PlayerFact::Refitted { modules, .. } => Some(modules),
            _ => None,
        });
        let stands = before.clone().any(|kind| {
            matches!(kind, PlayerFact::Refitted { .. } | PlayerFact::SetDown { .. })
        });
        let placed = stands || before.any(|kind| matches!(kind, PlayerFact::Moved { .. }));
        let PlayerFact::Refitted { modules, .. } = &kind else {
            unreachable!("as above");
        };
        let seen = match change {
            RefitChange::Time { .. } => true,
            // Where the ship stands, once the log has landed or refitted it. Far from there is
            // far from the player too.
            RefitChange::Site => stands,
            RefitChange::Position { by } => stands || placed && by > 15.0,
            // Names, and behind a refit the change of one bay. The bays, the kinds, their joints
            // and prices are the world's.
            RefitChange::Modules(_) | RefitChange::Bay(..) => {
                modules.iter().any(String::is_empty)
                    || fitted.is_some_and(|fitted| !one_refit_apart(fitted, modules))
            }
            // The money adds up: to that of a refit before, or to any that a record can give.
            RefitChange::Paid | RefitChange::Returned | RefitChange::Balance => fitted.is_some(),
            // What the tanks hold is the world's.
            RefitChange::Fuel => false,
        };

        let saved = text(&core);
        let first = saved.lines().position(|line| line.starts_with("{\"fact\"")).unwrap();
        let mut lines: Vec<String> = saved.lines().map(str::to_owned).collect();
        prop_assert_eq!(&lines[first + at], &fact_line(at, was.0 .0, &was.1));
        lines[first + at] = fact_line(at, time.0, &kind);
        let save = format!("{}\n", lines.join("\n"));
        let found = Core::load(WITH_REFIT.clone(), save.as_bytes()).err();
        if seen {
            let refused = matches!(found, Some(LoadError::Line { line, .. }) if line == first + at + 1);
            prop_assert!(refused, "{change:?}: {found:?}: {save}");
        }
        // A balance that no fact before shows is held to a later refit, or to the purse line.
        if matches!(change, RefitChange::Balance) {
            prop_assert!(found.is_some(), "{save}");
        }
    }
}

proptest! {
    /// Any change of the bytes of a save with refits gives an error or a game that can be played
    /// on and saved again.
    #[test]
    fn a_broken_save_with_a_refit_is_an_error_or_a_game(
        edits in vec((any::<prop::sample::Index>(), 0..4_u8, any::<u8>()), 1..4),
    ) {
        let mut bytes = REFIT_GOLDEN.as_bytes().to_vec();
        for (at, edit, by) in edits {
            let at = at.index(bytes.len());
            let digit = b'0' + by % 10;
            match edit {
                0 => bytes[at] = by,
                1 => bytes[at] = digit,
                2 => _ = bytes.remove(at),
                _ => bytes.insert(at, digit),
            }
        }
        if let Ok((mut core, _)) = Core::load(WITH_REFIT.clone(), &bytes) {
            let load = |core: &Core| {
                let load = Core::load(WITH_REFIT.clone(), &save(core));
                load.unwrap_or_else(|error| panic!("{error}")).0
            };
            prop_assert_eq!(save(&load(&core)), save(&core));
            _ = refit(&mut core, 1, "");
            _ = core.step();
            prop_assert_eq!(load(&core).state_hash(), core.state_hash());
        }
    }
}

// The fuel of a jump or of a landing against the log before it (Issue 308, R4).

#[test]
fn a_load_holds_the_fuel_that_a_jump_used_against_the_wait_for_it() {
    let mut core = at_the_ship();
    let dock = core.ship().unwrap().unwrap().position;
    core.command(Command::TakeOff).unwrap();
    let save = text(&core);
    let up = core.player().position.clone();
    let landed = |fuel| PlayerFact::SetDown {
        site: id(DOCK),
        position: dock.clone(),
        fuel,
    };
    let jumps = |wait: u64, fuel| {
        [
            waited(SEQUENCE),
            landed(39),
            waited(SEQUENCE),
            PlayerFact::TookOff { to: up.clone() },
            waited(GameTime(wait)),
            PlayerFact::Jumped {
                to: Position {
                    body: id(OTHER_MOON),
                    ..up.clone()
                },
                fuel,
            },
        ]
    };
    // A jump that takes k units is more than k - 1 light years long, which takes this long.
    for (used, least) in [(1, 12 * HOUR), (5, 36 * HOUR), (39, 240 * HOUR)] {
        assert_refit_follows(&save, &jumps(least, 39 - used));
        assert_refit_refused(&save, &jumps(least - 1, 39 - used), CANNOT);
    }
    // None taken, and more than before: the tank can have filled.
    for fuel in [39, 40, u32::MAX] {
        assert_refit_follows(&save, &jumps(2 * HOUR, fuel));
    }
}

#[test]
fn a_load_refuses_more_fuel_without_time_and_a_landing_that_took_fuel() {
    let mut core = at_the_ship();
    let dock = core.ship().unwrap().unwrap().position;
    core.command(Command::TakeOff).unwrap();
    let save = text(&core);
    let up = core.player().position.clone();
    let jumped = |body: &str, fuel| PlayerFact::Jumped {
        to: Position {
            body: id(body),
            ..up.clone()
        },
        fuel,
    };
    let twice = |wait: u64, then| {
        [
            waited(GameTime(2 * HOUR)),
            jumped(OTHER_MOON, 39),
            waited(GameTime(wait)),
            jumped(MOON, then),
        ]
    };
    assert_refit_refused(&save, &twice(2 * HOUR, 40), CANNOT);
    assert_refit_follows(&save, &twice(2 * HOUR + 1, 41));
    let landed = |fuel| PlayerFact::SetDown {
        site: id(DOCK),
        position: dock.clone(),
        fuel,
    };
    let lands = |fuel| {
        [
            waited(SEQUENCE),
            landed(39),
            waited(SEQUENCE),
            PlayerFact::TookOff { to: up.clone() },
            waited(SEQUENCE),
            landed(fuel),
        ]
    };
    assert_refit_follows(&save, &lands(39));
    assert_refit_follows(&save, &lands(40));
    assert_refit_refused(&save, &lands(38), CANNOT);
}

/// The ship's line, which has 40, is not held against a jump that left 39 once a landing behind it
/// holds the fuel.
#[test]
fn a_load_holds_the_ships_line_against_a_jump_only_until_a_landing_holds_the_fuel() {
    let mut core = at_the_ship();
    core.command(Command::TakeOff).unwrap();
    let save = text(&core);
    let over = Position {
        body: id(OTHER_MOON),
        ..core.player().position.clone()
    };
    let jumped = [
        waited(GameTime(2 * HOUR)),
        PlayerFact::Jumped {
            to: over.clone(),
            fuel: 39,
        },
    ];
    assert_refit_refused(&save, &jumped, CANNOT);
    let landed = [
        waited(SEQUENCE),
        PlayerFact::SetDown {
            site: id(YARD),
            position: over,
            fuel: 39,
        },
    ];
    assert_refit_follows(&save, &[jumped, landed].concat());
}

/// [`SAMPLE`] with a ship with a jump drive, a system of packs on the map and generated systems:
/// the packs of the sample save with generated systems, and one more.
static WITH_FAR: LazyLock<Setting> = LazyLock::new(|| {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-far/setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

const NEAR_STAR: &str = "gen:/rim/s8-8/star";

/// The session that made `golden/saves/v1-far.jsonl`: a new game, a take-off, a jump to the star
/// of a generated system, a wait of 30 hours there, a jump back to the other moon, a landing at
/// its yard, a take-off, a jump inside Lode and a wait of an hour.
fn far_session() -> Core {
    let mut core = Core::new_game(WITH_FAR.clone(), 7).unwrap();
    take_off(&mut core);
    jump(&mut core, NEAR_STAR).unwrap();
    wait(&mut core, 30 * HOUR);
    jump(&mut core, OTHER_MOON).unwrap();
    land(&mut core, YARD).unwrap();
    take_off(&mut core);
    jump(&mut core, MOON).unwrap();
    wait(&mut core, HOUR);
    core
}

/// The sample save of format 1 with a jump between systems.
const FAR_GOLDEN: &str = include_str!("../../../golden/saves/v1-far.jsonl");

/// A3 of Issue 308, and AGENTS.md, rule 7.
#[test]
fn the_sample_save_with_a_jump_between_systems_loads_and_is_written_back() {
    let load = Core::load(WITH_FAR.clone(), FAR_GOLDEN.as_bytes());
    let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, with_added(FAR_GOLDEN, vec![]));
    assert_eq!(text(&core), written_now(FAR_GOLDEN));
    let jumps = core.facts().iter().filter_map(|fact| match fact.kind() {
        FactKind::Player(PlayerFact::Jumped { to, fuel }) => Some((to.body.clone(), *fuel)),
        _ => None,
    });
    let expected = [(id(NEAR_STAR), 37), (id(OTHER_MOON), 37), (id(MOON), 37)];
    assert_eq!(jumps.collect::<Vec<_>>(), expected);
}

/// As `the_session_makes_the_sample_save`.
#[test]
fn the_session_makes_the_sample_save_with_a_jump_between_systems() {
    let core = far_session();
    assert_eq!(text(&core), written_now(FAR_GOLDEN));
    let replayed = Core::replay(WITH_FAR.clone(), 7, core.facts()).unwrap();
    assert_eq!(text(&replayed), written_now(FAR_GOLDEN));
}

/// A3: the game that loads is the game that was saved, in the system that the ship jumped to,
/// with the tank as it fills.
#[test]
fn a_game_saved_in_another_system_loads_there_and_fills_on_as_the_one_played() {
    let mut core = Core::new_game(WITH_FAR.clone(), 7).unwrap();
    take_off(&mut core);
    jump(&mut core, NEAR_STAR).unwrap();
    wait(&mut core, 5 * HOUR);
    let saved = text(&core);
    let load = Core::load(WITH_FAR.clone(), saved.as_bytes());
    let (mut loaded, report) = load.unwrap_or_else(|e| panic!("{e}: {saved}"));
    assert_eq!(report.differences, []);
    assert_eq!(text(&loaded), saved);
    assert_eq!(loaded.player().position.body, id(NEAR_STAR));
    for units in [0, 60 * HOUR] {
        wait(&mut core, units);
        wait(&mut loaded, units);
        assert_eq!(loaded.ship().unwrap(), core.ship().unwrap());
        assert_eq!(loaded.state_hash(), core.state_hash());
    }
}

/// A change of one fact of a played log, by a number.
fn changed(kind: &PlayerFact, what: usize, by: u64) -> PlayerFact {
    let bodies = [MOON, OTHER_MOON, NEAR_STAR, "auth:/rim/lode/ember"];
    let mut kind = kind.clone();
    let small = u32::try_from(by % 41).unwrap();
    let scaled = |position: &mut Position| {
        position.coordinates = position.coordinates.map(|x| x * (1.0 + by as f64 * 1.0e-9));
    };
    match &mut kind {
        PlayerFact::Waited { duration } => {
            let by = by % (4 * GameTime::DAY.0);
            duration.0 = if what.is_multiple_of(2) {
                duration.0.saturating_sub(by)
            } else {
                duration.0 + by
            };
        }
        PlayerFact::Jumped { to, fuel } => match what % 4 {
            0 => *fuel = fuel.saturating_sub(small),
            1 => *fuel += small,
            2 => to.body = id(bodies[(by % 4) as usize]),
            _ => scaled(to),
        },
        PlayerFact::SetDown { position, fuel, .. } => match what % 4 {
            0 => *fuel = fuel.saturating_sub(small),
            1 => *fuel += small,
            2 => position.body = id(bodies[(by % 4) as usize]),
            _ => scaled(position),
        },
        PlayerFact::TookOff { to } => match what % 2 {
            0 => to.body = id(bodies[(by % 4) as usize]),
            _ => scaled(to),
        },
        _ => {}
    }
    kind
}

/// R4: where the load refuses a changed log, the replay refuses it too, so that no log replays
/// that cannot be loaded, and the log as it was played does both.
#[test]
fn a_replay_refuses_what_a_load_refuses_of_a_changed_log_of_jumps() {
    let core = far_session();
    let saved = text(&core);
    assert!(Core::load(WITH_FAR.clone(), saved.as_bytes()).is_ok());
    let facts = core.facts().to_vec();
    assert!(Core::replay(WITH_FAR.clone(), 7, &facts).is_ok());
    let lines: Vec<_> = saved.lines().collect();
    let change = (
        0..facts.len(),
        0..8_usize,
        1..u64::from(u32::MAX),
        any::<bool>(),
    );
    proptest!(ProptestConfig::with_cases(512), |((at, what, by, of_time) in change)| {
        let fact = &facts[at];
        let FactKind::Player(kind) = fact.kind() else {
            panic!("the session has no fact of the world: {fact:?}")
        };
        let (time, kind) = if of_time {
            let by = by % (4 * GameTime::DAY.0);
            let time = if what.is_multiple_of(2) {
                fact.time().0.saturating_sub(by)
            } else {
                fact.time().0 + by
            };
            (GameTime(time), kind.clone())
        } else {
            (fact.time(), changed(kind, what, by))
        };
        let was = format!("{{\"fact\":{{\"seq\":{at},");
        let line = fact_line(at, time.0, &kind);
        let mut log = lines.clone();
        let found = log.iter_mut().find(|l| l.starts_with(&was)).unwrap();
        *found = &line;
        let changed_save = log.join("\n") + "\n";
        let mut changed_log = facts.clone();
        changed_log[at] = Fact::by_player(fact.seq(), time, kind);
        let loaded = Core::load(WITH_FAR.clone(), changed_save.as_bytes()).map(drop);
        if let Err(LoadError::Line { .. }) = loaded {
            let replayed = Core::replay(WITH_FAR.clone(), 7, &changed_log).map(drop);
            prop_assert!(replayed.is_err(), "{:?} {:?}", loaded, changed_log[at]);
        }
    });
}

/// Kills, herds and the dead (ADR 0022, "Attack and hunting"; ADR 0006).
mod kill {
    use std::f64::consts::FRAC_PI_2;

    use palimpsest_core::generators::SiteKind;

    use super::*;

    const KILL_GOLDEN: &str = include_str!("../../../golden/saves/v1-kill.jsonl");

    const GUN: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/stud-driver";
    const PICK: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/pick";
    const GRAZER: &str = "auth:/rim/lode/pebble/grazer";

    /// The setting of the sample save `golden/saves/v1-kill.jsonl`.
    static WITH_KILL: LazyLock<Setting> = LazyLock::new(|| {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let setting = Setting::load(&fixtures.join("saves/v1-kill/setting.toml"));
        setting.unwrap_or_else(|e| panic!("{e}"))
    });

    /// [`WITH_KILL`] with these in place of texts of the records of its pack, and these records
    /// behind them.
    fn changed(changes: &[(&str, &str)], more: &str) -> Setting {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-kill");
        let mut text = include_str!("fixtures/saves/v1-kill/pack/records/world.toml").to_owned();
        for (old, new) in changes {
            assert_eq!(text.matches(old).count(), 1, "{old}");
            text = text.replace(old, new);
        }
        text += more;
        let path = fixtures.join("setting.toml");
        let setting = Setting::load_with_text(&path, "kill", "records/world.toml", &text);
        setting.unwrap_or_else(|e| panic!("{e}"))
    }

    /// The records of another sample pack from its record of this type on.
    fn records_from(records: &str, of: &str) -> String {
        let at = records.find(of).unwrap_or_else(|| panic!("no {of}"));
        format!("\n{}", &records[at..])
    }

    fn game_of(setting: &Setting) -> Core {
        Core::new_game(setting.clone(), 7).unwrap()
    }

    fn apart(a: &Position, b: &Position) -> f64 {
        let off = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
        off.iter().map(|x| x * x).sum::<f64>().sqrt()
    }

    /// The animal that is nearest to the player.
    fn grazer(core: &Core) -> Entity {
        let here = &core.player().position;
        let near = core.nearby(300.0).unwrap().into_iter();
        let animals = near.filter(|one| one.kind == EntityKind::Animal);
        animals
            .min_by(|a, b| apart(&a.position, here).total_cmp(&apart(&b.position, here)))
            .expect("an animal")
    }

    /// Attacks straight down, and takes the step.
    fn strike(core: &mut Core, weapon: Option<&str>) -> Vec<Event> {
        core.attack(weapon.map(id), 0.0, -FRAC_PI_2).unwrap();
        core.step().unwrap()
    }

    /// Goes to the nearest animal and attacks it.
    fn hunt(core: &mut Core, weapon: Option<&str>) -> (Entity, Vec<Event>) {
        let animal = grazer(core);
        go(core, &animal.position);
        let events = strike(core, weapon);
        (animal, events)
    }

    /// Goes to a resident of a generated settlement of the moon.
    fn to_a_resident(core: &mut Core) -> Option<Entity> {
        for face in 0..6 {
            for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))) {
                let region = id(&format!("gen:/rim/lode/pebble/r{face}-{i}-{j}"));
                for site in core.contents(&region).unwrap() {
                    if site.kind != EntityKind::Site(SiteKind::Settlement) {
                        continue;
                    }
                    go(core, &site.position);
                    let mut found = core.nearby(100.0).unwrap().into_iter();
                    if let Some(resident) = found.find(|one| one.kind == EntityKind::Resident) {
                        go(core, &resident.position);
                        return Some(resident);
                    }
                }
            }
        }
        None
    }

    /// The session that made `golden/saves/v1-kill.jsonl`: both weapons and the lamp taken, a
    /// grazer killed with the pick and one with the stud driver, a resident killed, and an hour's
    /// wait.
    fn kill_session() -> Core {
        let mut core = game_of(&WITH_KILL);
        for item in [GUN, PICK, LAMP] {
            fetch(&mut core, &id(item));
        }
        for weapon in [PICK, GUN] {
            let (target, events) = hunt(&mut core, Some(weapon));
            assert_eq!(events, [Event::Killed { target: target.id }]);
        }
        let resident = to_a_resident(&mut core).expect("a resident");
        let target = resident.id;
        assert_eq!(strike(&mut core, Some(PICK)), [Event::Killed { target }]);
        wait(&mut core, HOUR);
        core
    }

    /// The facts `killed` of a log, each with its place in it.
    fn kills(core: &Core) -> Vec<(usize, PlayerFact)> {
        let facts = core.facts().iter().enumerate();
        let kills = facts.filter_map(|(at, fact)| match fact.kind() {
            FactKind::Player(kind @ PlayerFact::Killed { .. }) => Some((at, kind.clone())),
            _ => None,
        });
        kills.collect()
    }

    fn target_of(kill: &PlayerFact) -> (&PathId, Option<u64>) {
        let PlayerFact::Killed { target, left, .. } = kill else {
            panic!("{kill:?}");
        };
        (target, *left)
    }

    /// A load compares the lines of the herds and of the dead with the facts, and not with the
    /// world.
    #[test]
    fn the_herd_of_a_species_that_is_gone_stays_in_the_save() {
        let other = [("pebble/grazer\"", "pebble/other\"")];
        let loaded = Core::load(changed(&other, ""), KILL_GOLDEN.as_bytes());
        let (core, report) = loaded.unwrap();
        let [Difference::PackContent { id, .. }] = &report.differences[..] else {
            panic!("{report:?}");
        };
        assert_eq!(id, "kill");
        let kept = text(&core);
        for kind in ["herd", "dead"] {
            assert_eq!(lines_of(&kept, kind), lines_of(KILL_GOLDEN, kind), "{kind}");
            assert_eq!(lines_of(&kept, kind).len(), 1, "{kind}");
        }
    }

    /// The lines of a save that are of this kind.
    fn lines_of(save: &str, kind: &str) -> Vec<String> {
        let kind = format!("\"kind\":\"{kind}\"");
        let of_the_kind = save.lines().filter(|line| line.contains(&kind));
        of_the_kind.map(str::to_owned).collect()
    }

    /// The resident whom the sample save has dead.
    const DEAD: &str = "gen:/rim/lode/pebble/r0-0-2/site-0/resident-1";

    /// A `resident` generator of another version, which swaps the home and the work of each
    /// resident and moves the start of their shift.
    struct OtherResidents;

    impl Generator for OtherResidents {
        fn name(&self) -> &'static str {
            "resident"
        }

        fn version(&self) -> u32 {
            2
        }

        fn generate(
            &self,
            world_seed: u64,
            parent: &PathId,
            params: &Params,
        ) -> Result<Content, GenerateError> {
            let made = GeneratorSet::standard().generate(world_seed, parent, params)?;
            let Content::Resident(mut residents) = made else {
                panic!("{made:?}");
            };
            for one in &mut residents {
                std::mem::swap(&mut one.home, &mut one.work);
                // Another start between 5 and 14, so that the shift still ends on its day.
                one.shift_start = 5 + (one.shift_start + 2) % 10;
            }
            Ok(Content::Resident(residents))
        }
    }

    /// C7 of ADR 0022: a dead resident is known by their ID alone.
    #[test]
    fn a_dead_id_stays_dead_with_another_resident_generator() {
        let dead = id(DEAD);
        let load = |save: &str| {
            let mut other = GeneratorSet::standard();
            other.insert(Box::new(OtherResidents));
            Core::load_with(WITH_KILL.clone(), other, save.as_bytes()).unwrap()
        };
        // With that generator too the ID stands for somebody.
        let (whole, _) = load(&text(&game_of(&WITH_KILL)));
        assert!(whole.entity(&dead).unwrap().is_some());

        let (core, report) = load(KILL_GOLDEN);
        let line = Difference::Generator {
            name: "resident".to_owned(),
            saved: Some(1),
            here: Some(2),
        };
        assert_eq!(report.differences, with_added(KILL_GOLDEN, vec![line]));
        assert_eq!(core.entity(&dead), Ok(None));
        let kept = text(&core);
        assert_eq!(lines_of(&kept, "dead"), lines_of(KILL_GOLDEN, "dead"));
    }

    /// C7 and C8 of ADR 0022, where the ID of a dead resident stands for nobody.
    #[test]
    fn a_dead_id_that_stands_for_nobody_stays_in_the_save_and_stays_dead() {
        let dead = id(DEAD);
        let none = "\n[[generator_params]]\nid = \"resident\"\nparams.residents = 0\n";
        let nobody = changed(&[], none);
        let (core, report) = Core::load(nobody.clone(), KILL_GOLDEN.as_bytes()).unwrap();
        let [Difference::PackContent { id, .. }] = &report.differences[..] else {
            panic!("{report:?}");
        };
        assert_eq!(id, "kill");
        let kept = text(&core);
        assert_eq!(lines_of(&kept, "dead"), lines_of(KILL_GOLDEN, "dead"));
        // With the residents back, this one is still dead.
        let (back, _) = Core::load(WITH_KILL.clone(), kept.as_bytes()).unwrap();
        assert_eq!(back.entity(&dead), Ok(None));
        // And a replay finds nobody to kill.
        let (at, _) = kills(&core)[2];
        let replayed = Core::replay(nobody, 7, core.facts());
        let seq = at as u64;
        assert_eq!(replayed.err(), Some(ReplayError::Fact { seq }));
    }

    /// The line that the save must have of the resident with this ID: what the `resident`
    /// generator gives for them, from the buildings of their site.
    fn dead_line(core: &Core, resident: &PathId) -> String {
        let site = id(resident.as_str().rsplit_once('/').unwrap().0);
        let made = core.contents(&site).unwrap().into_iter();
        let buildings = made.filter_map(|one| match one.kind {
            EntityKind::Building(kind) => Some((one.id, kind)),
            _ => None,
        });
        let params = Params::Resident {
            buildings: buildings.collect(),
            params: WITH_KILL.generator_params().resident.clone(),
        };
        let made = GeneratorSet::standard().generate(7, &site, &params);
        let Ok(Content::Resident(residents)) = made else {
            panic!("{made:?}");
        };
        let one = residents.into_iter().find(|one| one.id == *resident);
        let one = one.expect("the resident");
        format!(
            r#"{{"entity":{{"id":"{resident}","kind":"dead","state":{{"home":"{}","work":"{}","shift_start":{},"shift_length":{}}}}}}}"#,
            one.home, one.work, one.shift_start, one.shift_length
        )
    }

    /// A game in which the player has just killed a resident, and the line that its save must
    /// have of them.
    fn after_a_murder() -> (Core, String) {
        let mut core = game_of(&WITH_KILL);
        fetch(&mut core, &id(PICK));
        let target = to_a_resident(&mut core).expect("a resident").id;
        let line = dead_line(&core, &target);
        let killed = Event::Killed { target };
        assert_eq!(strike(&mut core, Some(PICK)), [killed]);
        (core, line)
    }

    /// R4 of Issue 310 and `VISION.md`, "Touch, promotion and history": a kill is a touch, so the
    /// save takes a copy of all that the resident was.
    #[test]
    fn a_kill_writes_the_whole_state_of_the_resident_it_kills() {
        let (core, line) = after_a_murder();
        let saved = text(&core);
        assert_eq!(lines_of(&saved, "dead"), [line]);
        let (again, report) = Core::load(WITH_KILL.clone(), saved.as_bytes()).unwrap();
        assert_eq!(report.differences, []);
        assert_eq!(text(&again), saved);
    }

    /// "So that no change of a generator or a pack can change it."
    #[test]
    fn no_generator_and_no_pack_changes_what_the_save_holds_of_a_dead_resident() {
        let (core, line) = after_a_murder();
        let saved = text(&core);
        let mut other = GeneratorSet::standard();
        other.insert(Box::new(OtherResidents));
        let (swapped, _) = Core::load_with(WITH_KILL.clone(), other, saved.as_bytes()).unwrap();
        let none = "\n[[generator_params]]\nid = \"resident\"\nparams.residents = 0\n";
        let (emptied, _) = Core::load(changed(&[], none), saved.as_bytes()).unwrap();
        for core in [swapped, emptied] {
            assert_eq!(lines_of(&text(&core), "dead"), [line.as_str()]);
        }
    }

    /// C7 of ADR 0022: the state is in no fact, so a replay takes it from the world that it is
    /// given, and after a change of a generator or a pack that can be another one.
    #[test]
    fn a_replay_in_a_changed_world_can_write_another_state_of_a_dead_resident() {
        let mut core = game_of(&WITH_KILL);
        fetch(&mut core, &id(PICK));
        to_a_resident(&mut core).expect("a resident");
        // Another world leaves this one where they are, and gives them another place of work.
        let target = id("gen:/rim/lode/pebble/r0-0-2/site-0/resident-3");
        let there = core
            .entity(&target)
            .unwrap()
            .expect("the resident")
            .position;
        go(&mut core, &there);
        let line = dead_line(&core, &target);
        assert_eq!(strike(&mut core, Some(PICK)), [Event::Killed { target }]);
        assert_eq!(lines_of(&text(&core), "dead"), [line.as_str()]);
        // With every slot of a settlement filled, residents have more buildings to be from.
        let full = "\n[[generator_params]]\nid = \"site\"\nparams.building_chance = 1.0\n";
        let again = Core::replay(changed(&[], full), 7, core.facts()).unwrap();
        let other = lines_of(&text(&again), "dead");
        assert_eq!(other.len(), 1);
        assert_ne!(other[0], line);
    }

    #[test]
    fn the_sample_save_with_a_kill_loads_and_holds_the_session() {
        let load = Core::load(WITH_KILL.clone(), KILL_GOLDEN.as_bytes());
        let (core, report) = load.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(report.differences, with_added(KILL_GOLDEN, vec![]));
        assert_eq!(text(&core), written_now(KILL_GOLDEN));
        for kind in ["\"killed\":", "\"kind\":\"herd\"", "\"kind\":\"dead\""] {
            assert!(KILL_GOLDEN.contains(kind), "{kind}");
        }

        let [(_, picked), (_, shot), (_, murdered)] = &kills(&core)[..] else {
            panic!("{:?}", core.facts());
        };
        let (first, left) = target_of(picked);
        let (second, fewer) = target_of(shot);
        assert_eq!(fewer, left.map(|left| left - 1));
        let (resident, none) = target_of(murdered);
        assert_eq!(none, None);
        assert!(resident.slot().starts_with("resident-"), "{resident}");
        for target in [first, second, resident] {
            assert_eq!(core.entity(target), Ok(None), "{target}");
        }
        // Two fewer than in the same game without a kill.
        let region = id("gen:/rim/lode/pebble/r0-3-3");
        let mut whole = game_of(&WITH_KILL);
        wait(&mut whole, core.time().0);
        let [natural, now] = [&whole, &core].map(|c| c.population(&region, &id(GRAZER)).unwrap());
        assert_eq!(now, natural - 2);
        assert_eq!(fewer, Some(now));
    }

    #[test]
    fn the_session_makes_the_sample_save_with_a_kill() {
        let core = kill_session();
        assert_eq!(text(&core), written_now(KILL_GOLDEN));
        let replayed = Core::replay(WITH_KILL.clone(), 7, core.facts()).unwrap();
        assert_eq!(text(&replayed), written_now(KILL_GOLDEN));
        assert_eq!(replayed.state_hash(), core.state_hash());
    }

    /// A4 of Issue 310.
    #[test]
    fn a_save_in_the_middle_of_a_fight_loads_with_every_target_whole() {
        let mut core = game_of(&WITH_KILL);
        let (target, events) = hunt(&mut core, None);
        let hit = [Event::Hit {
            target: target.id.clone(),
        }];
        assert_eq!(events, hit);
        for _ in 0..4 {
            assert_eq!(strike(&mut core, None), hit);
        }
        // One more blow would kill it.
        let saved = text(&core);
        assert!(
            !saved.contains("killed") && !saved.contains("herd"),
            "{saved}"
        );
        let (mut again, _) = Core::load(WITH_KILL.clone(), saved.as_bytes()).unwrap();
        assert_eq!(text(&again), saved);
        assert_eq!(again.state_hash(), core.state_hash());
        for _ in 0..5 {
            assert_eq!(strike(&mut again, None), hit);
        }
        let killed = [Event::Killed { target: target.id }];
        assert_eq!(strike(&mut again, None), killed);
        assert_eq!(strike(&mut core, None), killed);
    }

    fn act(core: &mut Core, act: u8) {
        match act {
            0 => drop(hunt(core, Some(PICK))),
            1 => drop(hunt(core, Some(GUN))),
            2 => drop(hunt(core, None)),
            3 => wait(core, 200 * HOUR),
            4 => {
                if to_a_resident(core).is_some() {
                    strike(core, Some(PICK));
                }
            }
            5 => drop(strike(core, None)),
            _ => unreachable!(),
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// A3 of Issue 310.
        #[test]
        fn a_game_with_kills_saves_loads_and_replays_the_same(acts in vec(0..6_u8, 0..12)) {
            let mut core = game_of(&WITH_KILL);
            for item in [GUN, PICK] {
                fetch(&mut core, &id(item));
            }
            for one in acts {
                act(&mut core, one);
            }
            let saved = text(&core);
            let (again, report) = Core::load(WITH_KILL.clone(), saved.as_bytes()).unwrap();
            prop_assert_eq!(report.differences, vec![]);
            prop_assert_eq!(&text(&again), &saved);
            prop_assert_eq!(again.state_hash(), core.state_hash());
            // The log of the save has the steps that the game has not committed.
            let replayed = Core::replay(WITH_KILL.clone(), 7, again.facts());
            let replayed = replayed.unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(&text(&replayed), &saved);
            prop_assert_eq!(replayed.state_hash(), core.state_hash());
        }
    }

    /// A3 of Issue 310 for a target on its way: a replay asks where they were at the time of the
    /// kill.
    #[test]
    fn a_game_with_the_kill_of_a_walking_resident_replays_the_same() {
        let mut core = game_of(&WITH_KILL);
        fetch(&mut core, &id(PICK));
        let resident = to_a_resident(&mut core).expect("a resident").id;
        let site = id(resident.as_str().rsplit_once('/').unwrap().0);
        // Directly in the site is who walks between home and work.
        let walker = loop {
            let mut inside = core.contents(&site).unwrap().into_iter();
            if let Some(found) = inside.find(|one| one.kind == EntityKind::Resident) {
                break found;
            }
            assert!(core.time().0 < 2 * GameTime::DAY.0, "nobody walks");
            wait(&mut core, 60 * GameTime::SECOND.0);
        };
        go(&mut core, &walker.position);
        let target = walker.id;
        assert_eq!(strike(&mut core, Some(PICK)), [Event::Killed { target }]);
        let saved = text(&core);
        assert_eq!(lines_of(&saved, "dead").len(), 1);
        let (loaded, _) = Core::load(WITH_KILL.clone(), saved.as_bytes()).unwrap();
        let again = Core::replay(WITH_KILL.clone(), 7, loaded.facts()).unwrap();
        assert_eq!(text(&again), saved);
        assert_eq!(again.state_hash(), core.state_hash());
    }

    const RATION: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/ration";

    /// A setting for the two tests below, with what their commands need: a ration, the line of
    /// the ride, the ship with its modules, the news of a market and two anomalies. The pick
    /// reaches any grazer near, and takes six blows.
    fn with_what_commands_need() -> Setting {
        let ride = include_str!("fixtures/saves/v1-ride/pack/records/ride.toml");
        let refit = include_str!("fixtures/saves/v1-refit/pack/records/refit.toml");
        let news = include_str!("fixtures/saves/v1-narrator/pack/records/news.toml");
        let ration = format!(
            "\n[[item_kind]]\nid = \"ration\"\nname = \"Ration\"\nfeeds = true\n\
             \n[[item]]\nid = \"{RATION}\"\nkind = \"ration\"\nposition = [1.0, -1.0]\n"
        );
        let anomalies: String = [("a", "b"), ("b", "a")]
            .map(|(one, other)| {
                let at = "auth:/rim/lode/pebble/r0-3-3/anomaly";
                format!(
                    "\n[[site]]\nid = \"{at}-{one}\"\nname = \"Anomaly\"\nkind = \"anomaly\"\n\
                     position = [0.3, 0.3]\nleads_to = \"{at}-{other}\"\n"
                )
            })
            .concat();
        let more = records_from(ride, "[[player]]")
            + &records_from(refit, "[[site]]")
            + &records_from(news, "[[market]]")
            + &ration
            + &anomalies;
        let long = ("damage = 1_000\nreach = 2.5", "damage = 10\nreach = 300.0");
        // The ship takes off in 1 m/s^2.
        changed(&[long, ("gm = 1.0e7", "gm = 2.25e6")], &more)
    }

    /// C4 of ADR 0022: a command that moves the player or passes time ends a fight, and with it an
    /// attack that no step has resolved. A jump and a landing are given only aboard, where the
    /// take-off has ended the fight already, so they are not here.
    #[test]
    fn a_command_that_moves_the_player_or_passes_time_drops_the_attack_to_come() {
        let setting = with_what_commands_need();
        let camp = entity(&game_of(&setting), &id(CAMP)).position;
        let anomaly = id("auth:/rim/lode/pebble/r0-3-3/anomaly-a");
        let anomaly = entity(&game_of(&setting), &anomaly).position;
        let duration = GameTime(GameTime::HOUR.0);
        for command in [
            Command::Wait { duration },
            Command::Sleep {
                duration: GameTime(8 * GameTime::HOUR.0),
            },
            Command::Teleport { to: camp.clone() },
            Command::UseAnomaly,
            Command::TakeOff,
            Command::Board,
        ] {
            let mut core = game_of(&setting);
            fetch(&mut core, &id(PICK));
            let at = match command {
                Command::TakeOff => core.ship().unwrap().unwrap().position,
                Command::UseAnomaly => anomaly.clone(),
                _ => camp.clone(),
            };
            go(&mut core, &at);
            if command == Command::Board {
                let to = id(END);
                let line = id(LOOP);
                core.command(Command::BuyTicket { line, to }).unwrap();
            }
            core.attack(Some(id(PICK)), 0.0, -FRAC_PI_2).unwrap();
            core.command(command.clone()).unwrap();
            let events = core.step().unwrap();
            let fought = |e: &Event| matches!(e, Event::Hit { .. } | Event::Killed { .. });
            assert!(!events.iter().any(fought), "{command:?}: {events:?}");
        }
    }

    /// C4 of ADR 0022: a use, a consult, a ticket and a refit neither move the player nor pass
    /// time.
    #[test]
    fn a_use_a_consult_a_ticket_and_a_refit_end_no_wound() {
        let setting = with_what_commands_need();
        for command in [
            Command::Use { item: id(RATION) },
            Command::ConsultNarrator { market: id(MARKET) },
            Command::BuyTicket {
                line: id(LOOP),
                to: id(END),
            },
            refit_command(1, "drive"),
        ] {
            let mut core = game_of(&setting);
            for item in [PICK, RATION] {
                fetch(&mut core, &id(item));
            }
            let at = match command {
                Command::Refit { .. } => core.ship().unwrap().unwrap().position,
                _ => entity(&core, &id(CAMP)).position,
            };
            go(&mut core, &at);
            let first = strike(&mut core, Some(PICK));
            let [Event::Hit { target }] = &first[..] else {
                panic!("{first:?}");
            };
            let hit = [Event::Hit {
                target: target.clone(),
            }];
            for _ in 0..2 {
                assert_eq!(strike(&mut core, Some(PICK)), hit);
            }
            core.command(command.clone()).unwrap();
            for _ in 0..2 {
                assert_eq!(strike(&mut core, Some(PICK)), hit, "{command:?}");
            }
            let target = target.clone();
            let killed = [Event::Killed { target }];
            assert_eq!(strike(&mut core, Some(PICK)), killed, "{command:?}");
        }
    }

    /// The header of the sample at the start of a game, and its line of the player.
    fn start_of_a_log() -> String {
        let mut lines = KILL_GOLDEN.lines();
        let header = lines.next().unwrap();
        let (before, after) = header.split_once("\"time\":").unwrap();
        let (_, after) = after.split_once(',').unwrap();
        let player = lines.find(|line| line.contains("\"kind\":\"player\""));
        format!("{before}\"time\":0,{after}\n{}\n", player.unwrap())
    }

    fn fact_line(seq: usize, time: u64, kind: &str) -> String {
        format!(r#"{{"fact":{{"seq":{seq},"time":{time},"cause":"player","kind":{kind}}}}}"#)
    }

    /// A line of a dead resident under this ID, with a home and a work that one can have.
    fn state_line(id: &str) -> String {
        let site = id.rsplit_once('/').unwrap().0;
        format!(
            r#"{{"entity":{{"id":"{id}","kind":"dead","state":{{"home":"{site}/house-0","work":"{site}/store-0","shift_start":8,"shift_length":8}}}}}}"#
        ) + "\n"
    }

    /// A save with these entity lines behind that of the player, and whose log has these facts,
    /// each with its time.
    fn with_lines(lines: &str, facts: &[(u64, String)]) -> String {
        let facts = facts.iter().enumerate();
        let facts = facts.map(|(seq, (time, kind))| fact_line(seq, *time, kind) + "\n");
        start_of_a_log() + lines + &facts.collect::<String>()
    }

    /// [`with_lines`] with the line of [`RESIDENT`] where a fact names them: a load takes a copy
    /// of it for their kill.
    fn with_log(facts: &[(u64, String)]) -> String {
        let named = facts.iter().any(|(_, kind)| kind.contains(RESIDENT));
        let lines = if named {
            state_line(RESIDENT)
        } else {
            String::new()
        };
        with_lines(&lines, facts)
    }

    /// A `killed` with these in place of what follows its target.
    fn killed(target: &str, rest: &str) -> String {
        format!(
            r#"{{"killed":{{"target":"{target}","position":{{"body":"auth:/rim/lode/pebble","coordinates":[1500.0,0.0,0.0]}},{rest}}}}}"#
        )
    }

    fn animal(k: &str, left: u64) -> String {
        let target = format!("gen:/rim/lode/pebble/r0-3-3/herd-grazer/{k}");
        killed(&target, &format!(r#""ranged":false,"left":{left}"#))
    }

    const RESIDENT: &str = "gen:/rim/lode/pebble/r0-0-0/site-0/resident-1";

    fn wait_of(units: u64) -> String {
        format!(r#"{{"waited":{{"duration":{units}}}}}"#)
    }

    fn load_kill(save: &str) -> Option<LoadError> {
        Core::load(WITH_KILL.clone(), save.as_bytes()).err()
    }

    /// The last of the facts of this save is refused for this.
    fn refused_in(save: &str, message: &str) {
        match load_kill(save) {
            Some(LoadError::Line {
                line,
                message: found,
            }) => {
                assert_eq!(line, save.lines().count(), "{found}");
                assert!(found.contains(message), "{found}");
            }
            other => panic!("{other:?}: {save}"),
        }
    }

    /// The last of the facts is refused for this.
    fn refused(facts: &[(u64, String)], message: &str) {
        refused_in(&with_log(facts), message);
    }

    /// All of the facts can follow each other: the load gets as far as the lines, which do not
    /// have the kills.
    fn good(facts: &[(u64, String)], what: &'static str) {
        let error = load_kill(&with_log(facts));
        assert_eq!(error, Some(LoadError::Facts { what }), "{facts:?}");
    }

    const NO_KILL: &str = "no game can have killed";

    /// The player kills from a metre above the animal, so that its place is not theirs, and
    /// then drops an item where they are.
    #[test]
    fn a_load_takes_the_place_of_a_target_for_no_place_of_the_player() {
        let mut core = game_of(&WITH_KILL);
        for item in [PICK, LAMP] {
            fetch(&mut core, &id(item));
        }
        let mut above = grazer(&core).position;
        let off = above.coordinates;
        let length = off.iter().map(|x| x * x).sum::<f64>().sqrt();
        above.coordinates = off.map(|x| x * (1.0 + 1.0 / length));
        go(&mut core, &above);
        let events = strike(&mut core, Some(PICK));
        assert!(matches!(events[..], [Event::Killed { .. }]), "{events:?}");
        core.command(Command::Drop { item: id(LAMP) }).unwrap();
        let saved = core.save().unwrap();
        let (loaded, _) = Core::load(WITH_KILL.clone(), &saved).unwrap();
        assert_eq!(loaded.state_hash(), core.state_hash());
    }

    #[test]
    fn a_load_refuses_a_second_kill_of_one_target() {
        let second = [
            (0, animal("1", 5)),
            (0, wait_of(1_000)),
            (1_000, animal("1", 4)),
        ];
        refused(&second, NO_KILL);
        let resident = killed(RESIDENT, r#""ranged":false"#);
        refused(&[(0, resident.clone()), (0, resident.clone())], NO_KILL);
        assert_eq!(load_kill(&with_log(&[(0, resident)])), None);
        good(&[(0, animal("1", 5)), (0, animal("2", 4))], "herds");
    }

    #[test]
    fn a_load_refuses_a_kill_in_a_herd_at_zero() {
        let facts = [
            (0, animal("1", 0)),
            (0, wait_of(1_000)),
            (1_000, animal("2", 0)),
        ];
        refused(&facts, NO_KILL);
    }

    #[test]
    fn a_load_refuses_a_count_that_is_not_one_less_at_the_same_time() {
        for left in [3, 5] {
            refused(&[(0, animal("1", 5)), (0, animal("2", left))], NO_KILL);
        }
    }

    /// The most that a herd of any world grows back in a unit of time is 2^56 animals in 360
    /// days.
    #[test]
    fn a_load_refuses_a_count_above_what_any_herd_grows_back() {
        let after = |units: u64, left: u64| {
            [
                (0, animal("1", 5)),
                (0, wait_of(units)),
                (units, animal("2", left)),
            ]
        };
        let most = (1_u64 << 56) / (360 * GameTime::DAY.0);
        good(&after(1, 5 + most - 1), "time");
        refused(&after(1, 5 + most), NO_KILL);
        // Nor does any herd hold more than 2^56, however long it grows, also where what has
        // grown is past any u64.
        for long in [400 * GameTime::DAY.0, 1 << 62] {
            good(&after(long, (1 << 56) - 1), "time");
            refused(&after(long, 1 << 56), NO_KILL);
        }
        // A season can take any number.
        good(&after(1, 0), "time");
        refused(&[(0, animal("1", 1 << 56))], NO_KILL);
        good(&[(0, animal("1", (1 << 56) - 1))], "herds");
    }

    /// C6: a herd regrows by its mean count, 2^56 at most, which only a body far larger than any
    /// real moon comes to.
    #[test]
    fn a_hunted_herd_regrows_by_a_mean_of_2_to_the_56_at_most() {
        let giant = "\n[[body]]\nid = \"auth:/rim/lode/giant\"\nname = \"Giant\"\nkind = \"moon\"\n\
                     radius = 1.0e11\nregion_grid = 5\nenvironment.pressure = 60_000.0\n\
                     environment.oxygen = 0.21\nenvironment.temperature = 285.0\n\
                     environment.radiation = 0.0\nenvironment.toxicity = 0.0\n\
                     \n[[species]]\nid = \"auth:/rim/lode/giant/grazer\"\n\
                     body_plan = \"quadruped\"\nsize = 1.2\ndiet = \"plants\"\n\
                     behaviour = \"herd\"\nspeed = 0.0\ndensity = 1.0e4\nbiomes = [\
                     \"equatorial-lowland\", \"equatorial-highland\", \"temperate-lowland\", \
                     \"temperate-highland\", \"polar-lowland\", \"polar-highland\"]\n\
                     proportions = [0.4, 0.5, 0.3]\ncolour = 0\n";
        // The default waves are too short for such a body.
        let long = "\n[[generator_params]]\nid = \"terrain\"\nparams.wavelength = 1.0e9\n";
        let setting = changed(&[], &format!("{giant}{long}"));
        // A save of a herd that a kill left with one animal.
        let region = "gen:/rim/lode/giant/r0-0-0";
        let herd = format!(
            "{{\"entity\":{{\"id\":\"{region}/herd-grazer\",\"kind\":\"herd\",\
             \"state\":{{\"count\":1,\"time\":0}}}}}}\n"
        );
        let target = format!("{region}/herd-grazer/0");
        let kill = killed(&target, r#""ranged":false,"left":1"#);
        let save = with_lines(&herd, &[(0, kill)]);
        let (mut core, _) = Core::load(setting, save.as_bytes()).unwrap();
        wait(&mut core, 1);
        let count = core.population(&id(region), &id("auth:/rim/lode/giant/grazer"));
        assert_eq!(count.unwrap(), 1 + (1 << 56) / (360 * GameTime::DAY.0));
    }

    #[test]
    fn a_load_refuses_a_kill_of_a_target_at_the_centre_of_a_body() {
        let at_the_centre = animal("1", 5).replace("[1500.0,0.0,0.0]", "[0.0,0.0,0.0]");
        refused(
            &[(0, at_the_centre)],
            "a position has three finite coordinates",
        );
    }

    #[test]
    fn a_load_refuses_a_weapon_that_is_not_carried_and_a_shot_without_one() {
        let with = |rest: &str| {
            let target = "gen:/rim/lode/pebble/r0-3-3/herd-grazer/1";
            [(0, killed(target, rest))]
        };
        let rest = format!(r#""weapon":"{PICK}","ranged":false,"left":5"#);
        refused(&with(&rest), "the player does not carry");
        refused(&with(r#""ranged":true,"left":5"#), NO_KILL);
    }

    #[test]
    fn a_load_refuses_a_count_for_what_is_no_animal_and_none_for_one() {
        // With a line of a dead resident under its ID too, an animal is none.
        let animal_without = "gen:/rim/lode/pebble/r0-3-3/herd-grazer/1";
        let fact = [(0, killed(animal_without, r#""ranged":false"#))];
        refused_in(&with_lines(&state_line(animal_without), &fact), NO_KILL);
        for target in [
            RESIDENT,
            // No number of an animal, and no herd.
            "gen:/rim/lode/pebble/r0-3-3/herd-grazer/01",
            "gen:/rim/lode/pebble/r0-3-3/site-0/1",
            "auth:/rim/lode/pebble/r0-3-3/herd-grazer/1",
        ] {
            refused(
                &[(0, killed(target, r#""ranged":false,"left":5"#))],
                NO_KILL,
            );
        }
    }

    fn with_line_of(save: &str, part: &str, by: &str) -> String {
        let old = save.lines().find(|line| line.contains(part)).expect(part);
        let new = if by.is_empty() {
            String::new()
        } else {
            format!("{by}\n")
        };
        save.replacen(&format!("{old}\n"), &new, 1)
    }

    #[test]
    fn a_load_refuses_herds_and_dead_that_the_facts_do_not_lead_to() {
        let save = KILL_GOLDEN;
        let line = |part: &str| save.lines().find(|line| line.contains(part)).expect(part);
        let herd = line("\"kind\":\"herd\"");
        let dead = line("\"kind\":\"dead\"");
        let facts = |what| Some(LoadError::Facts { what });
        assert_eq!(load_kill(&with_line_of(save, herd, "")), facts("herds"));
        let (before, after) = herd.split_once("\"count\":").unwrap();
        let (count, after) = after.split_once(',').unwrap();
        let count: u64 = count.parse().unwrap();
        let more = format!("{before}\"count\":{},{after}", count + 1);
        assert_eq!(load_kill(&with_line_of(save, herd, &more)), facts("herds"));
        // The state of a kill of a resident is that of their line: without one under their ID
        // there is nothing to copy, as for a take of an item without a line.
        let other = dead.replace("/resident-1\"", "/resident-91\"");
        for by in ["", &other] {
            let save = with_line_of(save, dead, by);
            let error = load_kill(&save);
            assert!(
                matches!(&error, Some(LoadError::Line { message, .. }) if message.contains(NO_KILL)),
                "{error:?}"
            );
        }
        // Nobody killed the resident of a second line.
        let both = format!("{dead}\n{other}");
        assert_eq!(
            load_kill(&with_line_of(save, dead, &both)),
            facts("the dead")
        );
    }

    /// What a load refuses the line of a dead resident with, which holds this under this ID.
    fn load_dead(target: &str, state: &str) -> (usize, String) {
        let line = format!(r#"{{"entity":{{"id":"{target}","kind":"dead","state":{state}}}}}"#);
        let save = with_lines(&format!("{line}\n"), &[]);
        match load_kill(&save) {
            Some(LoadError::Line { line, message }) => (line, message),
            other => panic!("{other:?}: {save}"),
        }
    }

    const SITE: &str = "gen:/rim/lode/pebble/r0-0-0/site-0";

    fn resident_state(home: &str, work: &str, start: u64, length: u64) -> String {
        format!(
            r#"{{"home":"{home}","work":"{work}","shift_start":{start},"shift_length":{length}}}"#
        )
    }

    /// A shift starts in the day and ends on it.
    #[test]
    fn a_load_refuses_a_shift_outside_the_day() {
        let (home, work) = (format!("{SITE}/house-0"), format!("{SITE}/store-0"));
        for (start, length) in [(24, 0), (25, 1), (14, 11), (1, u64::from(u32::MAX))] {
            let state = resident_state(&home, &work, start, length);
            let (line, message) = load_dead(RESIDENT, &state);
            let refused = format!("no resident has the state of {RESIDENT}");
            assert_eq!((line, message), (3, refused), "{state}");
        }
        // One that takes the day up to its end is in it: the facts have no kill for the line.
        let state = resident_state(&home, &work, 23, 1);
        let line = format!(r#"{{"entity":{{"id":"{RESIDENT}","kind":"dead","state":{state}}}}}"#);
        let save = with_lines(&format!("{line}\n"), &[]);
        assert_eq!(
            load_kill(&save),
            Some(LoadError::Facts { what: "the dead" })
        );
    }

    /// A resident, their home and their work are in one generated site.
    #[test]
    fn a_load_refuses_a_resident_of_no_generated_site() {
        let (home, work) = (format!("{SITE}/house-0"), format!("{SITE}/store-0"));
        let other = "gen:/rim/lode/pebble/r0-0-0/site-1/house-0";
        // Behind the ID of the player, as the order of the lines wants.
        let authored = "auth:/rim/village/site-0";
        // The paths of the resident's own site, in the authored layer.
        let [of_a_pack, its_work] = [&home, &work].map(|id| id.replacen("gen:", "auth:", 1));
        for (target, home, work) in [
            (RESIDENT, of_a_pack.as_str(), work.as_str()),
            (RESIDENT, home.as_str(), its_work.as_str()),
            (RESIDENT, other, work.as_str()),
            (RESIDENT, home.as_str(), other),
            (RESIDENT, SITE, work.as_str()),
            (
                &format!("{authored}/resident-1"),
                &format!("{authored}/house-0"),
                &format!("{authored}/store-0"),
            ),
        ] {
            let state = resident_state(home, work, 8, 8);
            let (_, message) = load_dead(target, &state);
            let refused = format!("no resident has the state of {target}");
            assert_eq!(message, refused, "{state}");
        }
    }

    #[test]
    fn a_load_refuses_a_home_or_a_work_that_is_no_id_and_a_state_of_other_fields() {
        let (home, work) = (format!("{SITE}/house-0"), format!("{SITE}/store-0"));
        let whole = resident_state(&home, &work, 8, 8);
        for state in [
            resident_state("house-0", &work, 8, 8),
            resident_state(&home, "gen:/Store", 8, 8),
            whole.replace(",\"shift_length\":8", ""),
            whole.replace("\"shift_start\":8", "\"shift_start\":-1"),
            whole.replace('}', ",\"name\":\"x\"}"),
            "{}".to_owned(),
        ] {
            let (line, message) = load_dead(RESIDENT, &state);
            assert_eq!(line, 3, "{message}: {state}");
        }
    }

    #[test]
    fn a_load_refuses_a_herd_line_of_other_fields() {
        let line = r#"{"entity":{"id":"gen:/rim/lode/pebble/r0-3-3/herd-grazer","kind":"herd","state":{"count":5,"time":0}}}"#;
        let save = |line: &str| with_lines(&format!("{line}\n"), &[(0, animal("1", 5))]);
        assert_eq!(load_kill(&save(line)), None);
        let other = save(&line.replace("\"time\":0", "\"time\":0,\"name\":\"x\""));
        let Some(LoadError::Line { line, message }) = load_kill(&other) else {
            panic!("{other}");
        };
        assert_eq!(line, 3, "{message}");
    }

    /// A load takes the state as the line has it, as it does the kind of a taken item.
    #[test]
    fn the_state_hash_covers_the_state_of_a_dead_resident() {
        let hash = |save: &str| {
            let (core, _) = Core::load(WITH_KILL.clone(), save.as_bytes()).unwrap();
            core.state_hash()
        };
        let replayed = Core::replay(WITH_KILL.clone(), 7, kill_session().facts()).unwrap();
        assert_eq!(replayed.state_hash(), hash(KILL_GOLDEN));
        for (old, new) in [
            ("/house-8\"", "/house-7\""),
            ("/workshop-1\"", "/workshop-2\""),
            ("\"shift_start\":6", "\"shift_start\":5"),
            ("\"shift_length\":7", "\"shift_length\":6"),
        ] {
            assert_eq!(KILL_GOLDEN.matches(old).count(), 1, "{old}");
            let other = KILL_GOLDEN.replace(old, new);
            assert_ne!(hash(&other), hash(KILL_GOLDEN), "{old}");
        }
    }

    /// The game of `core` has no kill: a save with one appended to its log is refused for this,
    /// and so is a replay.
    fn refuses_a_kill(core: &Core, setting: &Setting, kill: &PlayerFact, message: &str) {
        let seq = core.facts().len();
        let kind = serde_json::to_string(kill).unwrap();
        let mut save = text(core);
        let line = save.lines().count() + 1;
        save += &(fact_line(seq, core.time().0, &kind) + "\n");
        match Core::load(setting.clone(), save.as_bytes()).err() {
            Some(LoadError::Line {
                line: at,
                message: found,
            }) => assert_eq!((at, found.as_str()), (line, message)),
            other => panic!("{other:?}"),
        }
        let mut facts = core.facts().to_vec();
        facts.push(Fact::by_player(seq as u64, core.time(), kill.clone()));
        let replay = Core::replay(setting.clone(), 7, &facts).map(drop);
        assert_eq!(replay, Err(ReplayError::Fact { seq: seq as u64 }));
    }

    /// The `killed` that a blow at the nearest animal would write, were it to kill.
    fn kill_of(core: &Core) -> PlayerFact {
        let animal = grazer(core);
        let region = animal.parent.as_str().rsplit_once('/').unwrap().0;
        let herds = core.herds(&id(region)).unwrap();
        let herd = herds.iter().find(|herd| herd.id == animal.parent).unwrap();
        PlayerFact::Killed {
            target: animal.id,
            weapon: None,
            ranged: false,
            position: animal.position,
            left: Some(herd.count - 1),
        }
    }

    /// The kill itself is one that the world has: what refuses it is how the player is.
    #[test]
    fn a_load_and_a_replay_refuse_a_kill_by_the_dead_the_aboard_and_the_riding() {
        let vacuum = changed(
            &[
                (
                    "environment.pressure = 60_000.0",
                    "environment.pressure = 0.0",
                ),
                ("environment.oxygen = 0.21", "environment.oxygen = 0.0"),
            ],
            "",
        );
        let mut core = game_of(&vacuum);
        wait(&mut core, 30 * GameTime::DAY.0);
        assert!(core.condition().dead);
        refuses_a_kill(&core, &vacuum, &kill_of(&core), "the player is dead");

        let records = include_str!("fixtures/saves/v1-ship/pack/records/ship.toml");
        // The ship lifts off a lighter moon only.
        let light = [("gm = 1.0e7", "gm = 2.25e6")];
        let flying = changed(&light, &records_from(records, "[[ship]]"));
        let mut core = game_of(&flying);
        let ship = core.ship().unwrap().unwrap().position;
        go(&mut core, &ship);
        core.command(Command::TakeOff).unwrap();
        refuses_a_kill(
            &core,
            &flying,
            &kill_of(&core),
            "the player is aboard the ship",
        );

        let records = include_str!("fixtures/saves/v1-ride/pack/records/ride.toml");
        let riding = changed(&[], &records_from(records, "[[player]]"));
        let mut core = game_of(&riding);
        let camp = entity(&core, &id(CAMP)).position;
        go(&mut core, &camp);
        buy(&mut core, LOOP, END).unwrap();
        core.command(Command::Board).unwrap();
        let riding_error = CommandError::Riding.to_string();
        refuses_a_kill(&core, &riding, &kill_of(&core), &riding_error);
    }

    /// What a replay gives for the log of the session with its fact `at` changed, and nothing
    /// behind it.
    fn replay_of(core: &Core, at: usize, kind: PlayerFact) -> Result<(), ReplayError> {
        let mut facts = core.facts()[..=at].to_vec();
        facts[at] = Fact::by_player(at as u64, facts[at].time(), kind);
        Core::replay(WITH_KILL.clone(), 7, &facts).map(drop)
    }

    #[test]
    fn a_replay_refuses_a_kill_that_the_world_does_not_have() {
        let core = kill_session();
        let kills = kills(&core);
        let [(at, animal), _, (third, resident)] = &kills[..] else {
            panic!("{kills:?}");
        };
        let refused = |at: usize| Err(ReplayError::Fact { seq: at as u64 });
        let PlayerFact::Killed {
            target,
            weapon,
            ranged,
            position,
            left,
        } = animal.clone()
        else {
            panic!("{animal:?}");
        };
        let kill = |target: &PathId, weapon: &Option<PathId>, ranged, position: &Position, left| {
            PlayerFact::Killed {
                target: target.clone(),
                weapon: weapon.clone(),
                ranged,
                position: position.clone(),
                left,
            }
        };
        let good = kill(&target, &weapon, ranged, &position, left);
        assert_eq!(replay_of(&core, *at, good), Ok(()));

        let mut moved = position.clone();
        moved.coordinates[0] += 1.0;
        let nobody = target.as_str().rsplit_once('/').unwrap().0;
        let nobody = id(&format!("{nobody}/999999"));
        let lamp = Some(id(LAMP));
        let gun = Some(id(GUN));
        let fewer = left.map(|left| left - 1);
        for (what, changed) in [
            ("a count", kill(&target, &weapon, ranged, &position, fewer)),
            ("no count", kill(&target, &weapon, ranged, &position, None)),
            ("nobody", kill(&nobody, &weapon, ranged, &position, left)),
            ("no weapon", kill(&target, &lamp, ranged, &position, left)),
            ("not ranged", kill(&target, &gun, false, &position, left)),
            ("ranged", kill(&target, &weapon, true, &position, left)),
        ] {
            assert_eq!(replay_of(&core, *at, changed), refused(*at), "{what}");
        }

        // N1 of ADR 0022: an animal that acts dies elsewhere than where it roams, so its place is
        // not compared.
        let elsewhere = kill(&target, &weapon, ranged, &moved, left);
        assert_eq!(replay_of(&core, *at, elsewhere), Ok(()));

        // A site is there too, and is nobody.
        let site = entity(&core, &id(CAMP));
        let camp = kill(&site.id, &None, false, &site.position, None);
        assert_eq!(replay_of(&core, *at, camp), refused(*at));

        // The resident with a count.
        let PlayerFact::Killed {
            target,
            weapon,
            position,
            ..
        } = resident.clone()
        else {
            panic!("{resident:?}");
        };
        let counted = kill(&target, &weapon, false, &position, Some(5));
        assert_eq!(replay_of(&core, *third, counted), refused(*third));
        // Nor the resident at another place.
        let mut moved = position.clone();
        moved.coordinates[0] += 1.0;
        let elsewhere = kill(&target, &weapon, false, &moved, None);
        assert_eq!(replay_of(&core, *third, elsewhere), refused(*third));
    }

    #[test]
    fn a_replay_refuses_a_second_kill_and_a_weapon_that_is_not_carried() {
        let mut core = kill_session();
        let (_, first) = kills(&core)[0].clone();
        let replay = |core: &Core, kill: PlayerFact| {
            let mut facts = core.facts().to_vec();
            let seq = facts.len() as u64;
            facts.push(Fact::by_player(seq, core.time(), kill));
            let refused = Err(ReplayError::Fact { seq });
            assert_eq!(
                Core::replay(WITH_KILL.clone(), 7, &facts).map(drop),
                refused
            );
        };
        replay(&core, first);

        // The pick lies on the ground, and the world has all else that the kill says.
        put(&mut core, &id(PICK)).unwrap();
        let PlayerFact::Killed {
            target,
            position,
            left,
            ..
        } = kill_of(&core)
        else {
            unreachable!();
        };
        let weapon = Some(id(PICK));
        let kill = PlayerFact::Killed {
            target,
            weapon,
            ranged: false,
            position,
            left,
        };
        replay(&core, kill);
    }
}

/// Animals that act near the player and hurt them (ADR 0022, "Animals near the player"), in the
/// setting of `fixtures/fight/`.
mod fight {
    use std::path::Path;

    use palimpsest_core::{
        command::{Command, Core, Event},
        fact::{Cause, FactKind, PlayerFact},
        lookup::{Entity, EntityKind},
        setting::Setting,
    };

    fn setting() -> Setting {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fight");
        let setting = Setting::load(&fixtures.join("setting.toml"));
        setting.unwrap_or_else(|error| panic!("{error}"))
    }

    fn animals(core: &Core) -> Vec<Entity> {
        let mut near = core.nearby(300.0).unwrap();
        near.retain(|one| one.kind == EntityKind::Animal);
        near
    }

    /// N1 and N6: a save in the middle of a fight has the hits as facts of the player's play,
    /// and nothing of the animals that act.
    #[test]
    fn a_save_in_the_middle_of_a_fight_has_the_hits_and_no_acting_animal() {
        let mut core = Core::new_game(setting(), 7).unwrap();
        let hunter = loop {
            let found = animals(&core).into_iter();
            let mut hunters = found.filter(|one| one.parent.slot() == "herd-stalker");
            if let Some(hunter) = hunters.next() {
                break hunter;
            }
            let mut to = core.player().position.clone();
            to.coordinates[1] += 400.0;
            let to = core.ground(&to).unwrap().unwrap();
            core.command(Command::Teleport { to }).unwrap();
        };
        let mut to = hunter.position.clone();
        to.coordinates[1] += 10.0;
        let to = core.ground(&to).unwrap().unwrap();
        core.command(Command::Teleport { to }).unwrap();
        let mut hits = 0;
        for _ in 0..3_000 {
            let events = core.step().unwrap();
            hits += events
                .iter()
                .filter(|one| matches!(one, Event::Hurt { .. }))
                .count();
            if hits == 2 {
                break;
            }
        }
        assert_eq!(hits, 2);
        let health = core.condition().health;
        assert_eq!(health, 60);
        let endured: Vec<_> = (core.facts().iter())
            .filter(|fact| matches!(fact.kind(), FactKind::Player(PlayerFact::Endured { .. })))
            .collect();
        assert!(!endured.is_empty());
        assert!(endured.iter().all(|fact| *fact.cause() == Cause::Player));

        let saved = core.save().unwrap();
        let (loaded, report) = Core::load(setting(), &saved).unwrap();
        assert_eq!(report.differences, []);
        assert_eq!(loaded.save().unwrap(), saved);
        let replayed = Core::replay(setting(), 7, core.facts()).unwrap();
        for game in [&loaded, &replayed] {
            assert_eq!(game.condition().health, health);
            assert_eq!(game.facts(), core.facts());
            assert_eq!(game.state_hash(), core.state_hash());
        }
        // The played game has animals elsewhere than they roam; the two others do not.
        assert_ne!(animals(&core), animals(&loaded));
        assert_eq!(animals(&loaded), animals(&replayed));
    }
}
