//! The core through its public API, the way the client drives it: commands, facts,
//! queries and replay. The rules are in `docs/adr/0005-core-api-facts-and-state.md`.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process,
    rc::Rc,
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, MOST_WAIT, NewGameError, ReplayError},
    environment::Environment,
    fact::{Cause, ChangedMarket, Fact, FactKind, MacroFact, PlayerFact, Position},
    flight::{self, Attractor, Input, Motion, arrival_radius},
    frame::Frame,
    galaxy_map::{LIGHT_YEAR, LightYears, MapError},
    generators::{
        Biome, BiomeKind, BodyKind, Building, BuildingKind, Cell as SystemCell, Content,
        GenerateError, Generator, GeneratorSet, Item, Params, RegionParams, Resident, Site,
        SiteKind, SystemBody, Terrain, Wildlife,
    },
    jump,
    lookup::{Entity, EntityKind, LookupError},
    narrator::FakeProvider,
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    save::{Difference, LoadError},
    setting::Setting,
    ship::{FlightState, ShipState},
    sky::{self, SkyError, sky},
    transport::LineKind,
    trip::TripError,
};
use proptest::{collection::vec, prelude::*};
use toml::Value;

const PLANET: &str = "auth:/corrowan/dassery/tannerow";
/// The site that the demo pack has in place of a generated one.
const AUTHORED: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";

static DEMO: LazyLock<Setting> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Setting::load(&root.join("settings/demo/setting.toml")).unwrap_or_else(|e| panic!("{e}"))
});

/// The market of the demo.
const MARKET: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/market";
const HOUR: u64 = 3_600 * GameTime::SECOND.0;

/// The demo with this text for its file with the market, and with no market that supplies its
/// line: these texts need not have the demo's market. So it is a copy of the pack, as a text for
/// one file cannot change both.
fn demo_with(market: &str) -> Setting {
    static COPIES: AtomicUsize = AtomicUsize::new(0);
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
    let copy = COPIES.fetch_add(1, Ordering::Relaxed);
    let name = format!("core-api-{}-{copy}", process::id());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    // A process that was killed can have left one, and its ID can come back.
    let _ = fs::remove_dir_all(&dir);
    for pack in ["demo", "demo-addon"] {
        fs::create_dir_all(dir.join(pack).join("records")).unwrap();
        let toml = Path::new(pack).join("pack.toml");
        fs::copy(packs.join(&toml), dir.join(&toml)).unwrap();
        for entry in fs::read_dir(packs.join(pack).join("records")).unwrap() {
            let entry = entry.unwrap();
            let to = dir.join(pack).join("records").join(entry.file_name());
            fs::copy(entry.path(), to).unwrap();
        }
    }
    let records = dir.join("demo/records");
    let lines = fs::read_to_string(records.join("transport.toml")).unwrap();
    let unsupplied: Vec<_> = lines
        .lines()
        .filter(|line| !line.starts_with("supplied_by"))
        .collect();
    assert_eq!(unsupplied.len() + 1, lines.lines().count());
    fs::write(records.join("transport.toml"), unsupplied.join("\n")).unwrap();
    fs::write(records.join("market.toml"), market).unwrap();
    let text = "id = 'demo'\npacks = ['demo', 'demo-addon']";
    fs::write(dir.join("setting.toml"), text).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// The demo without its market, for tests of what the player leaves in the log.
static QUIET: LazyLock<Setting> = LazyLock::new(|| demo_with(""));

/// The record of a market with this ID. The numbers are its stock, target stock, capacity,
/// production and consumption, and its base, least and largest price.
fn market_text(id: &str, numbers: [u32; 8]) -> String {
    let [stock, target, capacity, made, used, base, min, max] = numbers;
    format!(
        "[[market]]
        id = '{id}'
        good = 'ration-pack'
        stock = {stock}
        target_stock = {target}
        capacity = {capacity}
        production_per_tick = {made}
        consumption_per_tick = {used}
        base_price = {base}
        min_price = {min}
        max_price = {max}
"
    )
}

/// The demo with a market that no tick changes.
static AT_REST: LazyLock<Setting> = LazyLock::new(|| {
    demo_with(&market_text(
        MARKET,
        [4_000, 5_000, 10_000, 9, 9, 1_200, 300, 10_000],
    ))
});

/// A moon so small that a site can lie in two regions, and every slot has a site.
const SMALL: &str = "
[[realm]]
id = 'auth:/rim'
name = 'Rim'
[[system]]
id = 'auth:/rim/lode'
name = 'Lode'
[[body]]
id = 'auth:/rim/lode/pebble'
name = 'Pebble'
kind = 'moon'
radius = 1_500.0
region_grid = 5
[[player]]
id = 'auth:/rim/player'
body = 'auth:/rim/lode/pebble'
position = [0.0, 0.0, -1.0]
[[site]]
id = 'auth:/rim/lode/pebble/r0-3-3/site-1'
name = 'Camp'
kind = 'ruin'
position = [0.5, 0.5]
[[building]]
id = 'auth:/rim/lode/pebble/r0-3-3/site-1/hut'
kind = 'ruin'
position = [3.0, -2.0]
footprint = [6.0, 6.0]
# Far outside its region.
[[item]]
id = 'auth:/rim/lode/pebble/r0-3-3/site-1/coil'
kind = 'wire'
position = [900.0, 200.0]
# On another body, in the region with the same name.
[[body]]
id = 'auth:/rim/lode/pebble-2'
name = 'Pebble 2'
kind = 'moon'
radius = 1_500.0
region_grid = 5
[[site]]
id = 'auth:/rim/lode/pebble-2/r0-3-3/site-2'
name = 'Other camp'
kind = 'cave'
position = [0.5, 0.5]
[[item_kind]]
id = 'wire'
name = 'Wire'
[[generator_params]]
id = 'terrain'
params.amplitude = 200.0
params.wavelength = 2_000.0
params.octaves = 4
[[generator_params]]
id = 'region'
params.settlement = 0.2
params.ruin = 0.4
params.cave = 0.3
params.wild = 0.1
";

/// A setting with one pack, which has these records. `name` is the name of a directory
/// for it, one for each test. Runs of this binary can overlap, so the name also holds
/// the process ID. The directory is removed once the setting is loaded.
fn setting_of(name: &str, records: &str) -> Setting {
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("core-api-{name}-{}", process::id()));
    // A process that was killed can have left one, and its ID can come back.
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    fs::write(dir.join("setting.toml"), "id = 'scratch'\npacks = ['pack']").unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'pack'\nversion = '1.0.0'").unwrap();
    fs::write(dir.join("pack/records/a.toml"), records).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// Issue 280, R1 and A3.
#[test]
fn a_setting_with_one_more_item_kind_lists_one_more_kind() {
    use BuildingKind::{House, Ruin as Fallen, Shelter, Store, Workshop};
    use SiteKind::{Anomaly, Cave, Ruin, Settlement, Wild};
    let listed = |items: &[&str]| {
        let sites = [Settlement, Ruin, Cave, Wild, Anomaly].map(EntityKind::Site);
        let buildings = [House, Workshop, Store, Fallen, Shelter].map(EntityKind::Building);
        let items = items
            .iter()
            .map(|item| EntityKind::Item((*item).to_owned()));
        let mut all: Vec<_> = sites.into_iter().chain(buildings).collect();
        all.push(EntityKind::Container);
        all.extend(items);
        all.push(EntityKind::Resident);
        // The vehicles of the generated lines, which every setting lists.
        let generated = [LineKind::Tram, LineKind::Train, LineKind::Bus];
        all.extend(generated.map(EntityKind::Vehicle));
        all
    };
    assert_eq!(setting_of("kinds", SMALL).entity_kinds(), listed(&["wire"]));
    let more = format!("{SMALL}[[item_kind]]\nid = 'rope'\nname = 'Rope'\n");
    let found = setting_of("more-kinds", &more).entity_kinds();
    assert_eq!(found, listed(&["rope", "wire"]));
}

/// Issue 277 on R1 of issue 280: a setting with a line has its vehicles.
#[test]
fn a_setting_with_a_line_lists_the_kind_of_its_vehicles() {
    let records = "[[site]]
id = 'auth:/rim/lode/pebble/r0-1-1/a'
name = 'A'
kind = 'wild'
position = [0.5, 0.5]
[[line]]
id = 'auth:/rim/lode/pebble/ferry'
name = 'Ferry'
kind = 'ferry'
stops = ['auth:/rim/lode/pebble/r0-1-1/a', 'auth:/rim/lode/pebble/r0-3-3/site-1']
minutes = 1
vehicles = 2
capacity = 1
fare = 1
";
    let without = setting_of("no-line", SMALL).entity_kinds();
    let with = setting_of("line", &format!("{SMALL}{records}")).entity_kinds();
    let vehicle = EntityKind::Vehicle(LineKind::Ferry);
    assert_eq!(with, [without, vec![vehicle]].concat());
}

/// Issue 304: animals are a kind of a setting where something can live: on a body of a pack with
/// an environment and regions, or in a realm with generated systems.
#[test]
fn a_setting_where_something_can_live_lists_animals() {
    let animals = |name: &str, records: &str| {
        let kinds = setting_of(name, records).entity_kinds();
        kinds.contains(&EntityKind::Animal)
    };
    assert!(!animals("no-life", SMALL));
    let grid = SMALL.replace("name = 'Rim'\n", "name = 'Rim'\nsystem_grid = 2\n");
    assert!(animals("grid-life", &grid));
    let air = "environment = { pressure = 0.0, oxygen = 0.0, temperature = 0.0, \
               radiation = 0.0, toxicity = 0.0 }";
    let body = SMALL.replacen("region_grid", &format!("{air}\nregion_grid"), 1);
    assert!(animals("body-life", &body));
}

#[test]
fn a_directory_left_by_an_earlier_process_does_not_reach_a_test() {
    let name = format!("core-api-leftover-{}", process::id());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    fs::write(dir.join("pack/records/b.toml"), "not a record").unwrap();
    setting_of("leftover", SMALL);
    // Still there, it was not where `setting_of` builds, and nothing was tested.
    assert!(!dir.exists());
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn new_game(setting: &Setting, seed: u64) -> Core {
    Core::new_game(setting.clone(), seed).unwrap_or_else(|error| panic!("{error}"))
}

fn at(body: &str, coordinates: [f64; 3]) -> Position {
    Position {
        body: id(body),
        coordinates,
    }
}

fn teleport(core: &mut Core, to: &Position) {
    let events = core.command(Command::Teleport { to: to.clone() });
    assert_eq!(events, Ok(vec![Event::PlayerMoved { to: to.clone() }]));
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    let now = GameTime(core.time().0 + units);
    let events = core.command(Command::Wait { duration });
    assert_eq!(events, Ok(vec![Event::TimePassed { now }]));
}

fn moved(to: &Position) -> PlayerFact {
    PlayerFact::Moved { to: to.clone() }
}

fn waited(units: u64) -> PlayerFact {
    let duration = GameTime(units);
    PlayerFact::Waited { duration }
}

/// Checks the whole fact log: these facts of the player, each with its time.
fn assert_log(core: &Core, expected: &[(u64, PlayerFact)]) {
    let fact = |(seq, (time, kind)): (u64, &(_, _))| {
        Fact::by_player(seq, GameTime(*time), Clone::clone(kind))
    };
    let expected: Vec<_> = (0..).zip(expected).map(fact).collect();
    assert_eq!(core.facts(), expected);
}

fn entity(core: &Core, id: &PathId) -> Option<Entity> {
    core.entity(id).unwrap()
}

/// Everything that a caller can read of the state.
fn state(core: &Core) -> (String, GameTime, Position, Vec<Fact>) {
    let player = core.player().position.clone();
    (
        core.state_hash(),
        core.time(),
        player,
        core.facts().to_vec(),
    )
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|k| a[k] - b[k]);
    (x * x + y * y + z * z).sqrt()
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    v.map(|x| x / distance(v, [0.0; 3]))
}

// -- the world, worked out by the tests from the generators and the records ----

fn terrain(setting: &Setting, seed: u64, body: &PathId) -> Terrain {
    let params = Params::Terrain {
        body: setting.body(body.as_str()).unwrap(),
        params: setting.generator_params().terrain.clone(),
    };
    match GeneratorSet::standard().generate(seed, body, &params) {
        Ok(Content::Terrain(terrain)) => terrain,
        other => panic!("{other:?}"),
    }
}

/// What the `region` generator alone puts in a region, whatever the packs have there.
fn generated_sites(setting: &Setting, seed: u64, body: &PathId, region: Region) -> Vec<Site> {
    let params = Params::Region {
        body: setting.body(body.as_str()).unwrap(),
        params: setting.generator_params().region.clone(),
    };
    let parent = body.child(&region.slot()).unwrap();
    match GeneratorSet::standard().generate(seed, &parent, &params) {
        Ok(Content::Region(sites)) => sites,
        other => panic!("{other:?}"),
    }
}

/// What the `site` generator makes for `site`, in the world or not.
fn generated_buildings(
    setting: &Setting,
    seed: u64,
    site: &PathId,
    kind: SiteKind,
) -> Vec<Building> {
    let params = Params::Site {
        kind,
        params: setting.generator_params().site.clone(),
    };
    match GeneratorSet::standard().generate(seed, site, &params) {
        Ok(Content::Site(buildings)) => buildings,
        other => panic!("{other:?}"),
    }
}

/// Everything in these buildings, with its place in the site.
fn contents(buildings: &[Building]) -> Vec<(PathId, EntityKind, [f64; 2])> {
    let mut found = Vec::new();
    for building in buildings {
        let kind = EntityKind::Building(building.kind);
        found.push((building.id.clone(), kind, building.position));
        let lockers = building.containers.iter();
        found.extend(lockers.map(|c| (c.id.clone(), EntityKind::Container, c.position)));
        let inside = building.containers.iter().flat_map(|c| &c.items);
        let item = |i: &Item| (i.id.clone(), EntityKind::Item(i.kind.clone()), i.position);
        found.extend(building.items.iter().chain(inside).map(item));
    }
    found
}

/// The residents of a settlement with these buildings, as the `resident` generator gives them.
fn generated_residents(
    setting: &Setting,
    seed: u64,
    site: &PathId,
    buildings: &[Building],
) -> Vec<Resident> {
    let params = Params::Resident {
        buildings: buildings.iter().map(|b| (b.id.clone(), b.kind)).collect(),
        params: setting.generator_params().resident.clone(),
    };
    match GeneratorSet::standard().generate(seed, site, &params) {
        Ok(Content::Resident(residents)) => residents,
        other => panic!("{other:?}"),
    }
}

/// The local hour in the direction `up` of a body, and how many game seconds an hour lasts
/// (`docs/adr/0009-lazy-resident-schedules.md`, S1).
fn local_hour(setting: &Setting, body: &PathId, up: [f64; 3], time: GameTime) -> (f64, f64) {
    let axes = sky::orientation(setting, body, time);
    let from_star = sky::position(setting, body, time).map(|at| at.position);
    match (axes, from_star) {
        (Ok(axes), Ok(from_star)) if from_star != [0.0; 3] => {
            let star = axes.map(|axis| -(0..3).map(|k| axis[k] * from_star[k]).sum::<f64>());
            let longitude = |way: [f64; 3]| way[1].atan2(way[0]).to_degrees();
            let hour = 12.0 + (longitude(up) - longitude(star)) / 15.0;
            let record = setting.record(RecordType::Body, body.as_str()).unwrap();
            let period = record.get("rotation_period").and_then(Value::as_float);
            (hour.rem_euclid(24.0), period.unwrap() / 24.0)
        }
        _ => ((time.0 as f64 / 216_000.0).rem_euclid(24.0), 3_600.0),
    }
}

/// What a resident is directly in at a local hour, and their place in the site: S2 and S3 of
/// the same document.
fn scheduled(
    site: &PathId,
    buildings: &[Building],
    resident: &Resident,
    (hour, seconds): (f64, f64),
) -> (PathId, [f64; 2]) {
    let (home, work) = home_and_work(buildings, resident);
    let start = f64::from(resident.shift_start);
    let end = start + f64::from(resident.shift_length);
    let away = (hour - start).min(end - hour) * seconds;
    let part = away * 4.0 / 24.0 / way(home, work);
    if part <= 0.0 {
        (resident.home.clone(), home)
    } else if part >= 1.0 {
        (resident.work.clone(), work)
    } else {
        (site.clone(), between(home, work, part))
    }
}

/// Where in the site the two buildings of a resident are.
fn home_and_work(buildings: &[Building], resident: &Resident) -> ([f64; 2], [f64; 2]) {
    let place = |id: &PathId| buildings.iter().find(|b| b.id == *id).unwrap().position;
    (place(&resident.home), place(&resident.work))
}

/// How many metres are between two places in a site.
fn way(home: [f64; 2], work: [f64; 2]) -> f64 {
    (work[0] - home[0]).hypot(work[1] - home[1])
}

/// The place this part of the way from the first to the second.
fn between(home: [f64; 2], work: [f64; 2], part: f64) -> [f64; 2] {
    [0, 1].map(|k| home[k] + (work[k] - home[k]) * part)
}

/// The residents of a site at a game time, with their places in it.
fn residents_at(
    setting: &Setting,
    seed: u64,
    body: &PathId,
    site: &Site,
    buildings: &[Building],
    time: GameTime,
) -> Vec<(PathId, EntityKind, [f64; 2])> {
    if site.kind != SiteKind::Settlement {
        return Vec::new();
    }
    let hour = local_hour(setting, body, site.direction, time);
    let residents = generated_residents(setting, seed, &site.id, buildings);
    let found = residents.into_iter().map(|resident| {
        let (_, place) = scheduled(&site.id, buildings, &resident, hour);
        (resident.id, EntityKind::Resident, place)
    });
    found.collect()
}

/// Where a place in a site is: on the plane that touches the reference sphere at the
/// centre of the site, then straight up or down to the ground.
fn placed(
    setting: &Setting,
    terrain: &Terrain,
    body: &PathId,
    site: &Site,
    place: [f64; 2],
) -> Position {
    let radius = setting.body(body.as_str()).unwrap().radius;
    let up = site.direction;
    // A step along `i` of the region, by the definition of a cube-sphere.
    let one = 1.try_into().unwrap();
    let axis = usize::from(Region::at(up, one).face / 2);
    let mut step = up.map(|x| x / up[axis].abs());
    step[(axis + 1) % 3] += 1e-6;
    let step = unit(step);
    let first = unit([0, 1, 2].map(|k| step[k] - up[k]));
    // Seen from above, the second axis is a quarter turn to the left of the first.
    let second = [0, 1, 2].map(|k| {
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        up[a] * first[b] - up[b] * first[a]
    });
    let point = |k: usize| up[k] * radius + first[k] * place[0] + second[k] * place[1];
    let direction = unit([0, 1, 2].map(point));
    let ground = radius + terrain.height(direction);
    Position {
        body: body.clone(),
        coordinates: direction.map(|x| x * ground),
    }
}

/// Checks that the core has exactly this entity, to a millimetre.
fn assert_entity(found: &Entity, id: &PathId, kind: &EntityKind, position: &Position) {
    assert_eq!((&found.id, &found.kind), (id, kind));
    assert_eq!(found.position.body, position.body);
    let off = distance(found.position.coordinates, position.coordinates);
    assert!(off < 1e-3, "{id} is {off} m away");
}

const FAR: Region = Region {
    face: 2,
    i: 300,
    j: 1500,
};
const HOME: Region = Region {
    face: 2,
    i: 1100,
    j: 960,
};

// -- a new game ----------------------------------------------------------------

#[test]
fn a_new_game_starts_on_the_ground_at_the_authored_site() {
    for seed in [0, 7, u64::MAX] {
        let core = new_game(&DEMO, seed);
        assert_eq!(core.time(), GameTime(0));
        assert_eq!(core.facts(), []);
        let player = core.player();
        assert_eq!(player.id, id("auth:/corrowan/player"));
        assert_eq!(player.position.body, id(PLANET));

        // The record says -189247, 3888720, 228133, and the seed how high that is.
        let direction = unit([-189_247.0, 3_888_720.0, 228_133.0]);
        let height = terrain(&DEMO, seed, &id(PLANET)).height(direction);
        let start = direction.map(|x| x * (3_900_000.0 + height));
        assert!(distance(player.position.coordinates, start) < 1e-3);

        let region = core.region(&player.position).unwrap();
        assert_eq!(region, id("gen:/corrowan/dassery/tannerow/r2-1100-960"));
        let site = entity(&core, &id(AUTHORED)).unwrap();
        assert!(distance(player.position.coordinates, site.position.coordinates) < 1.0);
    }
}

#[test]
fn only_the_direction_of_the_start_counts() {
    let start = |name, position| {
        let records = SMALL.replace("[0.0, 0.0, -1.0]", position);
        let core = new_game(&setting_of(name, &records), 7);
        core.player().position.coordinates
    };
    let expected = start("start", "[1.0, 2.0, -3.0]");
    for (name, position) in [
        ("start-far", "[1.0e300, 2.0e300, -3.0e300]"),
        ("start-near", "[1.0e-300, 2.0e-300, -3.0e-300]"),
    ] {
        assert!(distance(start(name, position), expected) < 1e-3);
    }
}

#[test]
fn a_setting_without_a_player_starts_no_game() {
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs");
    let setting = Setting::load(&packs.join("merge/setting.toml")).unwrap();
    let error = Core::new_game(setting.clone(), 7).err();
    assert_eq!(error, Some(NewGameError::NoPlayer));
    let error = Core::replay(setting, 7, &[]).err();
    assert_eq!(error, Some(ReplayError::NewGame(NewGameError::NoPlayer)));
}

#[test]
fn a_game_does_not_start_on_ground_that_no_number_reaches() {
    let huge = SMALL
        .replace("radius = 1_500.0", "radius = 1.7e308")
        .replace("amplitude = 200.0", "amplitude = 1.7e308")
        .replace("wavelength = 2_000.0", "wavelength = 1.0e308");
    let setting = setting_of("huge", &huge);
    let mut refused = 0;
    for seed in 0..100 {
        match Core::new_game(setting.clone(), seed) {
            Ok(core) => {
                let coordinates = core.player().position.coordinates;
                assert!(coordinates.iter().all(|x| x.is_finite()));
                core.state_hash();
            }
            Err(error) => {
                assert_eq!(error, NewGameError::NoGround);
                refused += 1;
            }
        }
    }
    assert!(refused > 0);
}

// -- commands and facts ---------------------------------------------------------

#[test]
fn after_a_command_the_log_holds_what_it_did_as_a_fact_of_the_player() {
    let mut core = new_game(&QUIET, 7);
    let (there, moon) = (
        at(PLANET, [0.0, 0.0, 4.0e6]),
        at("auth:/corrowan/dassery/pellerby", [1.2e6, -5.0, 0.5]),
    );
    wait(&mut core, 90);
    assert_log(&core, &[(0, waited(90))]);
    assert_eq!(*core.facts()[0].cause(), Cause::Player);
    teleport(&mut core, &there);
    assert_log(&core, &[(0, waited(90)), (90, moved(&there))]);
    wait(&mut core, 0);
    let log = |units| [(0, waited(90)), (90, moved(&there)), (90, waited(units))];
    assert_log(&core, &log(0));
    wait(&mut core, GameTime::DAY.0);
    assert_log(&core, &log(5_184_000));
    teleport(&mut core, &moon);
    let log = [(0, waited(5_184_090)), (5_184_090, moved(&moon))];
    assert_log(&core, &log);

    assert_eq!(core.time(), GameTime(90 + 60 * 86_400));
    assert_eq!(core.player().position, moon);
}

#[test]
fn a_move_right_after_a_move_replaces_it() {
    let mut core = new_game(&DEMO, 7);
    let places = [1.0, 2.0, 3.0, 4.0].map(|x| at(PLANET, [x * 1.0e6, 0.0, 0.0]));
    teleport(&mut core, &places[0]);
    teleport(&mut core, &places[1]);
    assert_eq!(core.player().position, places[1]);
    assert_log(&core, &[(0, moved(&places[1]))]);

    // A wait in between stays, and the place before it does not.
    wait(&mut core, 5);
    teleport(&mut core, &places[2]);
    assert_log(&core, &[(0, waited(5)), (5, moved(&places[2]))]);
    teleport(&mut core, &places[3]);
    assert_log(&core, &[(0, waited(5)), (5, moved(&places[3]))]);
}

/// VISION.md, A3, when time passes between the visits.
#[test]
fn a_hundred_visits_with_waits_leave_three_facts() {
    let mut core = new_game(&DEMO, 7);
    let place = |x: u32| at(PLANET, [f64::from(x) * 1.0e5, 1.0e6, 0.0]);
    for x in 1..=100 {
        teleport(&mut core, &place(x));
        wait(&mut core, 1);
    }
    let log = [(0, waited(99)), (99, moved(&place(100))), (99, waited(1))];
    assert_log(&core, &log);
}

#[test]
fn waits_in_a_row_are_one_fact() {
    let mut core = new_game(&DEMO, 7);
    for _ in 0..1_000 {
        wait(&mut core, 1);
    }
    assert_log(&core, &[(0, waited(1_000))]);
    wait(&mut core, 0);
    assert_log(&core, &[(0, waited(1_000))]);
}

#[test]
fn a_command_that_fails_changes_nothing() {
    let mut core = new_game(&DEMO, 7);
    teleport(&mut core, &at(PLANET, [0.0, 4.0e6, 0.0]));
    wait(&mut core, 1);
    let before = state(&core);
    let place = [0.0, 0.0, 1.0e6];
    let to = |body, coordinates| Command::Teleport {
        to: at(body, coordinates),
    };
    let nowhere = |body| CommandError::NoSuchBody(id(body));
    let star = "auth:/corrowan/dassery/dassery-prime";
    let generated = "gen:/corrowan/dassery/tannerow";
    for (command, error) in [
        (
            to("auth:/corrowan/gone", place),
            nowhere("auth:/corrowan/gone"),
        ),
        // A star has no regions, and a pack made the planet.
        (to(star, place), nowhere(star)),
        (to(generated, place), nowhere(generated)),
        (to(PLANET, [0.0, -0.0, 0.0]), CommandError::NoSuchPlace),
        (to(PLANET, [f64::NAN, 1.0, 1.0]), CommandError::NoSuchPlace),
        (
            to(PLANET, [1.0, 1.0, f64::INFINITY]),
            CommandError::NoSuchPlace,
        ),
        (
            Command::Wait {
                duration: GameTime(u64::MAX),
            },
            CommandError::EndOfTime,
        ),
    ] {
        assert_eq!(core.command(command.clone()), Err(error), "{command:?}");
        assert_eq!(state(&core), before, "{command:?}");
    }
    // The longest wait, and one that is longer by a unit.
    let month = 30 * 86_400 * 60;
    assert_eq!(MOST_WAIT, GameTime(month));
    let longer = Command::Wait {
        duration: GameTime(month + 1),
    };
    assert_eq!(core.command(longer), Err(CommandError::WaitTooLong));
    assert_eq!(state(&core), before);
    assert_eq!((core.macro_ticks(), core.market_visits()), (0, 0));
    wait(&mut core, month);
    assert_eq!(core.time(), GameTime(month + 1));
    assert_eq!((core.macro_ticks(), core.market_visits()), (720, 720));
}

/// P5 of issue 32.
#[test]
fn a_wait_past_the_end_of_time_is_refused_as_that_and_not_as_too_long() {
    let mut core = new_game(&DEMO, 7);
    let forever = Command::Wait {
        duration: GameTime(u64::MAX),
    };
    // From the start it ends exactly at the end of time.
    let error = Err(CommandError::WaitTooLong);
    assert_eq!(core.command(forever.clone()), error);
    wait(&mut core, 1);
    assert_eq!(core.command(forever), Err(CommandError::EndOfTime));
    assert_log(&core, &[(0, waited(1))]);
}

#[test]
fn an_error_says_what_is_wrong() {
    let shown = [
        CommandError::NoSuchBody(id(PLANET)).to_string(),
        CommandError::NoSuchPlace.to_string(),
        CommandError::EndOfTime.to_string(),
        CommandError::WaitTooLong.to_string(),
        NewGameError::NoPlayer.to_string(),
        NewGameError::NoGround.to_string(),
        ReplayError::NewGame(NewGameError::NoPlayer).to_string(),
        ReplayError::Fact { seq: 3 }.to_string(),
        LookupError::TooWide.to_string(),
    ];
    let expected = [
        "no body with regions has the ID auth:/corrowan/dassery/tannerow",
        "a position has three finite coordinates that are not all zero",
        "the clock cannot count so far",
        "a wait is at most 30 standard days",
        "no pack of the setting has a player",
        "the player cannot stand on the ground of its body",
        "no pack of the setting has a player",
        "fact 3 cannot follow the facts before it in this game",
        "the radius reaches more than 1000 regions",
    ];
    assert_eq!(shown, expected);
}

#[test]
fn the_state_hash_covers_all_state() {
    let hash_after = |seed, commands: &[Command]| {
        let mut core = new_game(&DEMO, seed);
        for command in commands {
            core.command(command.clone()).unwrap();
        }
        core.state_hash()
    };
    let moon = "auth:/corrowan/dassery/pellerby";
    let to = |body, coordinates| Command::Teleport {
        to: at(body, coordinates),
    };
    let wait = Command::Wait {
        duration: GameTime(1),
    };
    let there = [1.0e6, 2.0e6, 3.0e6];
    let hashes = [
        hash_after(7, &[to(PLANET, there)]),
        hash_after(8, &[to(PLANET, there)]),
        hash_after(7, &[to(PLANET, there), wait]),
        hash_after(7, &[to(moon, there)]),
        hash_after(7, &[to(PLANET, [1.5e6, 2.0e6, 3.0e6])]),
        hash_after(7, &[to(PLANET, [1.0e6, 2.5e6, 3.0e6])]),
        hash_after(7, &[to(PLANET, [1.0e6, 2.0e6, 3.5e6])]),
    ];
    assert_eq!(hash_after(7, &[to(PLANET, there)]), hashes[0]);
    assert_eq!(BTreeSet::from(hashes).len(), 7);

    // The player's ID too, which only another pack changes.
    let other = SMALL.replace("auth:/rim/player", "auth:/rim/other");
    let hash = |records| new_game(&setting_of("hash", records), 7).state_hash();
    assert_ne!(hash(SMALL), hash(&other));
}

// -- replay ---------------------------------------------------------------------

fn replay(setting: &Setting, seed: u64, facts: &[Fact]) -> Result<Core, ReplayError> {
    Core::replay(setting.clone(), seed, facts)
}

#[test]
fn a_log_that_no_game_can_have_is_not_replayed() {
    let waited = |seq, time, units| Fact::by_player(seq, GameTime(time), waited(units));
    let moved =
        |seq, time, body, x| Fact::by_player(seq, GameTime(time), moved(&at(body, [x, 0.0, 0.0])));
    let good = [waited(0, 0, 5), moved(1, 5, PLANET, 4.0e6), waited(2, 5, 1)];
    let core = replay(&DEMO, 7, &good).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!((core.facts(), core.time()), (&good[..], GameTime(6)));

    let after = |before: usize, fact| [&good[..before], &[fact]].concat();
    for (facts, seq) in [
        // A fact is missing, at the start and later.
        (good[1..].to_vec(), 0),
        (after(1, good[2].clone()), 1),
        (after(1, moved(2, 5, PLANET, 1.0)), 1),
        // Too early, and too late.
        (after(1, moved(1, 4, PLANET, 1.0)), 1),
        (after(1, moved(1, 6, PLANET, 1.0)), 1),
        (after(2, waited(2, 4, 1)), 2),
        (after(2, waited(2, 6, 1)), 2),
        // The second of two moves replaces the first, also with a wait in between.
        (vec![moved(0, 0, PLANET, 1.0), moved(1, 0, PLANET, 2.0)], 1),
        (
            vec![
                moved(0, 0, PLANET, 1.0),
                waited(1, 0, 5),
                moved(2, 5, PLANET, 2.0),
            ],
            2,
        ),
        // Two waits in a row are one.
        (after(1, waited(1, 5, 1)), 1),
        // The last fact is what a game makes, but in the place of the one before it.
        (vec![moved(0, 0, PLANET, 1.0), moved(0, 0, PLANET, 2.0)], 1),
        (vec![waited(0, 0, 0), waited(0, 0, 5)], 1),
        (
            vec![
                moved(0, 0, PLANET, 1.0),
                waited(1, 0, 5),
                moved(1, 5, PLANET, 2.0),
            ],
            2,
        ),
        (after(1, moved(1, 5, "auth:/corrowan/gone", 1.0)), 1),
        (after(1, moved(1, 5, PLANET, f64::NAN)), 1),
        (after(2, waited(2, 5, u64::MAX)), 2),
    ] {
        let error = replay(&DEMO, 7, &facts).err();
        assert_eq!(error, Some(ReplayError::Fact { seq }), "{facts:?}");
    }
}

/// D9 of issue 32: the limit is one of the command, and not of the fact.
#[test]
fn waits_that_are_one_fact_longer_than_the_limit_are_replayed() {
    for setting in [&QUIET, &AT_REST] {
        let core = game_from(setting, 100 * GameTime::DAY.0);
        assert_log(&core, &[(0, waited(100 * GameTime::DAY.0))]);
        assert_eq!(core.macro_ticks(), 2_400);
        let again = replay(setting, 7, core.facts()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(state(&again), state(&core));
        assert_eq!(again.macro_ticks(), 2_400);
    }
}

fn any_command() -> impl Strategy<Value = Command> {
    let body = prop_oneof![
        4 => Just(PLANET),
        4 => Just("auth:/corrowan/dassery/pellerby"),
        1 => Just("auth:/corrowan/dassery/dassery-prime"),
    ];
    let coordinates = prop_oneof![
        8 => [-5.0e6..5.0e6, -5.0e6..5.0e6, -5.0e6..5.0e6],
        1 => Just([0.0; 3]),
    ];
    let teleport = (body, coordinates).prop_map(|(body, coordinates)| Command::Teleport {
        to: at(body, coordinates),
    });
    let wait = prop_oneof![8 => 0..10_000_000u64, 1 => any::<u64>()].prop_map(|units| {
        let duration = GameTime(units);
        Command::Wait { duration }
    });
    prop_oneof![teleport, wait]
}

/// ADR 0005, D13, for a player who touched nothing and met no harm: the log is at most a wait, a
/// move and a wait, and what they say is so. The move is `last_move`, the last one that there was.
fn tail_rule(core: &Core, last_move: &Option<(GameTime, Position)>) -> Result<(), TestCaseError> {
    prop_assert!(core.facts().len() <= 3, "{:?}", core.facts());
    let (mut now, mut moves, mut after_wait) = (0, Vec::new(), false);
    for (seq, fact) in (0..).zip(core.facts()) {
        prop_assert_eq!((fact.seq(), fact.time()), (seq, GameTime(now)));
        match fact.kind() {
            FactKind::Player(PlayerFact::Waited { duration }) => {
                prop_assert!(!after_wait, "{:?}", core.facts());
                after_wait = true;
                now += duration.0;
            }
            FactKind::Player(PlayerFact::Moved { to }) => {
                after_wait = false;
                moves.push((fact.time(), to.clone()));
            }
            other => panic!("{other:?}"),
        }
    }
    prop_assert_eq!(GameTime(now), core.time());
    prop_assert_eq!(&moves, &Vec::from_iter(last_move.clone()));
    if let Some((_, to)) = last_move {
        prop_assert_eq!(to, &core.player().position);
    }
    Ok(())
}

proptest! {
    /// "Replay" of `docs/verification.md`.
    #[test]
    fn replaying_the_log_gives_the_same_state(
        seed: u64,
        commands in vec(any_command(), 0..=200),
    ) {
        let mut core = new_game(&QUIET, seed);
        for command in commands {
            let before = state(&core);
            if core.command(command).is_err() {
                prop_assert_eq!(state(&core), before);
            }
        }
        let again = replay(&QUIET, seed, core.facts());
        let again = again.unwrap_or_else(|error| panic!("{error}"));
        prop_assert_eq!(state(&again), state(&core));
        prop_assert_eq!(again.player(), core.player());
    }

    /// "Invariants" of `docs/verification.md`: a player who touches nothing, and meets no harm,
    /// leaves at most a wait, a move and a wait, and what they say is so.
    #[test]
    fn moves_and_waits_leave_at_most_three_facts(
        seed: u64,
        commands in vec(any_command(), 0..=200),
    ) {
        let mut core = new_game(&QUIET, seed);
        let mut last_move = None;
        for command in commands {
            let done = core.command(command.clone());
            if let (Command::Teleport { to }, Ok(_)) = (command, done) {
                last_move = Some((core.time(), to));
            }

            tail_rule(&core, &last_move)?;
        }
    }

    /// "Split waits" of `docs/verification.md`.
    #[test]
    fn two_waits_are_as_long_as_one(
        seed: u64,
        (a, b) in (0..=MOST_WAIT.0).prop_flat_map(|all| (0..=all).prop_map(move |a| (a, all - a))),
    ) {
        let (mut split, mut whole) = (new_game(&DEMO, seed), new_game(&DEMO, seed));
        wait(&mut split, a);
        wait(&mut split, b);
        wait(&mut whole, a + b);
        prop_assert_eq!(split.time(), GameTime(a + b));
        prop_assert_eq!(split.time(), whole.time());
        prop_assert_eq!(split.state_hash(), whole.state_hash());
        prop_assert_eq!(market(&split), market(&whole));
    }
}

// -- what is where ----------------------------------------------------------------

#[test]
fn a_position_is_in_the_region_that_its_direction_points_at() {
    let core = new_game(&DEMO, 7);
    let grid = DEMO.body(PLANET).unwrap().region_grid;
    for region in [
        HOME,
        FAR,
        Region {
            face: 5,
            i: 0,
            j: 2047,
        },
    ] {
        let direction = region.direction(grid, [0.5, 0.5]);
        // Whatever its height, also where the square of a length is no number.
        for length in [1e-300, 1.0, 3.9e6, 1e300] {
            let position = at(PLANET, direction.map(|x| x * length));
            let slot = id(PLANET).child(&region.slot()).unwrap();
            assert_eq!(core.region(&position), Some(slot), "{length}");
        }
    }
    for nowhere in [
        at(PLANET, [0.0; 3]),
        at(PLANET, [1.0, f64::NAN, 1.0]),
        at("auth:/corrowan/dassery/dassery-prime", [1.0; 3]),
        at("auth:/corrowan/dassery/gone", [1.0; 3]),
    ] {
        assert_eq!(core.region(&nowhere), None, "{nowhere:?}");
    }
}

/// VISION.md, State model: what is generated is what the generators give.
#[test]
fn a_generated_region_has_what_the_generators_put_there() {
    let planet = id(PLANET);
    let mut kinds = BTreeSet::new();
    for seed in 0..12 {
        let mut core = new_game(&DEMO, seed);
        // Another time of the day for each, because the residents move.
        wait(&mut core, seed * 10_000 * GameTime::SECOND.0);
        let terrain = terrain(&DEMO, seed, &planet);
        for site in generated_sites(&DEMO, seed, &planet, FAR) {
            let kind = EntityKind::Site(site.kind);
            let here = placed(&DEMO, &terrain, &planet, &site, [0.0, 0.0]);
            teleport(&mut core, &here);
            let region = core.region(&here).unwrap();
            assert_eq!(region, planet.child(&FAR.slot()).unwrap());

            let mut expected = vec![(site.id.clone(), kind, here)];
            let buildings = generated_buildings(&DEMO, seed, &site.id, site.kind);
            let residents = residents_at(&DEMO, seed, &planet, &site, &buildings, core.time());
            for (id, kind, place) in contents(&buildings).into_iter().chain(residents) {
                kinds.insert(format!("{kind:?}"));
                let position = placed(&DEMO, &terrain, &planet, &site, place);
                expected.push((id, kind, position));
            }
            // In the order of the IDs. Sites are far apart, so this is one site.
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            let near = core.nearby(100.0).unwrap();
            assert_eq!(near.len(), expected.len());
            for (found, (id, kind, position)) in near.iter().zip(&expected) {
                assert_entity(found, id, kind, position);
                assert_eq!(entity(&core, id).as_ref(), Some(found));
            }
        }
    }
    // Five kinds of building, a container, six kinds of item, and the residents.
    assert_eq!(kinds.len(), 5 + 1 + 6 + 1, "{kinds:?}");
}

#[test]
fn the_authored_site_has_what_the_packs_put_there() {
    let mut core = new_game(&DEMO, 7);
    teleport(&mut core, &at(PLANET, [0.0, 0.0, 4.0e6]));
    assert_eq!(core.nearby(500.0).unwrap(), []);

    let site = entity(&core, &id(AUTHORED)).unwrap();
    teleport(&mut core, &site.position);
    let item = |kind: &str| EntityKind::Item(kind.to_owned());
    let expected = [
        ("", EntityKind::Site(SiteKind::Settlement), [0.0, 0.0]),
        (
            "/bunkhouse",
            EntityKind::Building(BuildingKind::House),
            [-14.0, 6.0],
        ),
        ("/bunkhouse/breaker-bar", item("breaker-bar"), [-18.5, 9.0]),
        ("/bunkhouse/flask", item("water-flask"), [-11.0, 8.5]),
        ("/bunkhouse/lamp", item("hand-lamp"), [-17.5, 4.0]),
        (
            "/crane-shed",
            EntityKind::Building(BuildingKind::Workshop),
            [12.0, 5.0],
        ),
        (
            "/crane-shed/rivet-driver",
            item("rivet-driver"),
            [15.5, -1.0],
        ),
        ("/crane-shed/spool", item("cable-spool"), [10.0, 0.5]),
        ("/crane-shed/suit", item("pressure-suit"), [15.0, 10.0]),
        ("/dropped-kit", item("patch-kit"), [1.5, 1.0]),
        (
            "/supply-counter",
            EntityKind::Building(BuildingKind::Store),
            [0.0, -16.0],
        ),
        ("/supply-counter/rations", item("ration-pack"), [2.0, -15.0]),
    ];
    let set = GeneratorSet::standard();
    let sites = DEMO.sites(&set, 7, &id(PLANET), HOME).unwrap().unwrap();
    let authored = sites.iter().find(|site| site.id == id(AUTHORED)).unwrap();
    let terrain = terrain(&DEMO, 7, &id(PLANET));
    let near = core.nearby(100.0).unwrap();
    // And the ship of the demo, and the vehicle of the demo's line that is at the centre of the
    // site at the start (ADR 0021). Their IDs come after those of the site, in this order.
    assert_eq!(near.len(), expected.len() + 2, "{near:?}");
    let (ship, vehicle) = (&near[expected.len()], &near[expected.len() + 1]);
    let stands = placed(&DEMO, &terrain, &id(PLANET), authored, [0.0, 40.0]);
    assert_entity(ship, &id(WREN), &EntityKind::Ship, &stands);
    for (found, (under, kind, place)) in near.iter().zip(expected) {
        let id_of = id(&format!("{AUTHORED}{under}"));
        let position = placed(&DEMO, &terrain, &id(PLANET), authored, place);
        assert_entity(found, &id_of, &kind, &position);
        assert_eq!(entity(&core, &id_of).as_ref(), Some(found));
    }
    let id_of = id("gen:/corrowan/dassery/tannerow/margin-line/vehicle-0");
    let centre = placed(&DEMO, &terrain, &id(PLANET), authored, [0.0, 0.0]);
    let kind = EntityKind::Vehicle(LineKind::Train);
    assert_entity(vehicle, &id_of, &kind, &centre);
    assert_eq!(entity(&core, &id_of).as_ref(), Some(vehicle));
}

#[test]
fn a_query_changes_nothing() {
    let mut core = new_game(&DEMO, 7);
    let start = core.player().position.clone();
    teleport(&mut core, &start);
    let before = state(&core);
    for _ in 0..3 {
        let near = core.nearby(3_000.0).unwrap();
        assert!(!near.is_empty());
        for found in near {
            assert_eq!(entity(&core, &found.id), Some(found.clone()));
            assert!(core.region(&found.position).is_some());
        }
        assert_eq!(state(&core), before);
    }
}

type Entities = BTreeMap<PathId, (EntityKind, Position)>;

/// Every entity of the small moon at the start of the game, worked out from all of its regions.
fn whole_moon(setting: &Setting, seed: u64) -> Entities {
    let moon = id("auth:/rim/lode/pebble");
    let (set, terrain) = (GeneratorSet::standard(), terrain(setting, seed, &moon));
    let mut all = BTreeMap::new();
    let cells = (0..6).flat_map(|face| (0..5).flat_map(move |i| (0..5).map(move |j| (face, i, j))));
    for (face, i, j) in cells {
        let region = Region { face, i, j };
        for site in setting.sites(&set, seed, &moon, region).unwrap().unwrap() {
            let inside = if site.id.layer() == Layer::Gen {
                let buildings = generated_buildings(setting, seed, &site.id, site.kind);
                let start = GameTime(0);
                let residents = residents_at(setting, seed, &moon, &site, &buildings, start);
                contents(&buildings).into_iter().chain(residents).collect()
            } else {
                let under = |slot: &str| id(&format!("{}/{slot}", site.id));
                vec![
                    (
                        under("hut"),
                        EntityKind::Building(BuildingKind::Ruin),
                        [3.0, -2.0],
                    ),
                    (
                        under("coil"),
                        EntityKind::Item("wire".into()),
                        [900.0, 200.0],
                    ),
                ]
            };
            let kind = EntityKind::Site(site.kind);
            let inside = [(site.id.clone(), kind, [0.0, 0.0])]
                .into_iter()
                .chain(inside);
            for (id, kind, place) in inside {
                let position = placed(setting, &terrain, &moon, &site, place);
                assert!(all.insert(id, (kind, position)).is_none());
            }
        }
    }
    all
}

static MOON: LazyLock<(Setting, Entities)> = LazyLock::new(|| {
    let setting = setting_of("small", SMALL);
    let all = whole_moon(&setting, 7);
    (setting, all)
});

proptest! {
    /// Against every entity of the moon: `nearby` leaves none out, whatever region or
    /// face it is in and however high the player is.
    #[test]
    fn nearby_gives_all_that_is_within_the_radius(
        direction in [-1.0..1.0, -1.0..1.0, -1.0..1.0],
        up in prop_oneof![3 => 1_300.0..1_700.0, 1 => 0.001..5_000.0],
        radius in prop_oneof![9 => 0.0..400.0, 1 => 0.0..4_000.0],
    ) {
        prop_assume!(distance(direction, [0.0; 3]) > 1e-3);
        let (setting, all) = &*MOON;
        let mut core = new_game(setting, 7);
        let here = unit(direction).map(|x| x * up);
        teleport(&mut core, &at("auth:/rim/lode/pebble", here));
        let near = core.nearby(radius).unwrap();
        let near: Vec<_> = near.iter().map(|entity| &entity.id).collect();
        let within = all.iter().filter(|(_, (_, p))| distance(p.coordinates, here) <= radius);
        let mut within: Vec<_> = within.map(|(id, _)| id.clone()).collect();
        // The vehicles of the generated lines of the moon are not in `all`: they move.
        let moon = id("auth:/rim/lode/pebble");
        for port in core.ports(&moon).unwrap() {
            let slot = port.id.slot().strip_prefix("port-").unwrap();
            let line = moon.child(&format!("line-{slot}")).unwrap();
            let Some(found) = core.line(&line) else {
                continue;
            };
            for number in 0..found.vehicles {
                let place = core.vehicle(&line, number, core.time()).unwrap().unwrap();
                if place.position.is_some_and(|p| distance(p.coordinates, here) <= radius) {
                    within.push(line.child(&format!("vehicle-{number}")).unwrap());
                }
            }
        }
        within.sort();
        prop_assert_eq!(near, within.iter().collect::<Vec<_>>());
    }
}

#[test]
fn nearby_gives_what_lies_in_another_region_than_its_site() {
    // Regions of about 24 m, so a settlement lies in several.
    let small = SMALL.replace("region_grid = 5", "region_grid = 100");
    let setting = setting_of("crossing", &small);
    let moon = id("auth:/rim/lode/pebble");
    let mut core = new_game(&setting, 7);
    let mut crossing = 0;
    for (i, j) in (30..40).flat_map(|i| (30..40).map(move |j| (i, j))) {
        let region = Region { face: 0, i, j };
        for site in generated_sites(&setting, 7, &moon, region) {
            // One thing that is far enough along `i` to be in another region.
            let buildings = generated_buildings(&setting, 7, &site.id, site.kind);
            let mut inside = contents(&buildings).into_iter();
            let Some((id, _, _)) = inside.find(|(_, _, place)| place[0].abs() > 42.0) else {
                continue;
            };
            let found = entity(&core, &id).unwrap();
            assert_ne!(
                core.region(&found.position),
                Some(moon.child(&region.slot()).unwrap())
            );
            teleport(&mut core, &found.position);
            assert!(core.nearby(0.1).unwrap().contains(&found), "{id}");
            crossing += 1;
        }
    }
    assert!(crossing > 20, "{crossing}");
}

#[test]
fn every_entity_of_a_moon_is_found_by_its_id() {
    let (setting, all) = &*MOON;
    let core = new_game(setting, 7);
    // One of each kind of thing in a site at least, and all of the authored ones.
    let some = all.iter().enumerate();
    let some = some.filter(|(k, (id, _))| k % 97 == 0 || id.layer() == Layer::Auth);
    for (_, (id, (kind, position))) in some {
        assert_entity(&entity(&core, id).unwrap(), id, kind, position);
    }
}

#[test]
fn a_radius_that_is_no_distance_or_reaches_too_far_is_answered() {
    let core = new_game(&DEMO, 7);
    for radius in [-1.0, -0.001, f64::NAN, f64::NEG_INFINITY] {
        assert_eq!(core.nearby(radius).unwrap(), []);
    }
    assert!(!core.nearby(20_000.0).unwrap().is_empty());
    for radius in [100_000.0, 1.0e7, f64::MAX, f64::INFINITY] {
        assert_eq!(core.nearby(radius).err(), Some(LookupError::TooWide));
    }
    // Far from the planet nothing is near, also where a square is no number.
    let mut core = core;
    for far in [1.0e9, 1.0e300] {
        teleport(&mut core, &at(PLANET, [far, far, 0.0]));
        assert_eq!(core.nearby(1.0e6).unwrap(), []);
    }
}

// -- one entity at a path (ADR 0003, D2) ---------------------------------------------

/// The first of the seeds 0 to 999 with this.
fn seed_with(what: impl Fn(u64) -> bool) -> u64 {
    let seed = (0..1_000).find(|seed| what(*seed));
    seed.expect("none of the first 1,000 seeds does")
}

fn slots(sites: &[Site]) -> Vec<&str> {
    sites.iter().map(|site| site.id.slot()).collect()
}

/// The IDs of what the `site` generator makes in a settlement with this ID.
fn ids_under(seed: u64, site: &PathId) -> Vec<PathId> {
    let buildings = generated_buildings(&DEMO, seed, site, SiteKind::Settlement);
    let ids: Vec<_> = contents(&buildings).into_iter().map(|c| c.0).collect();
    assert!(!ids.is_empty());
    ids
}

#[test]
fn nothing_generated_is_at_or_under_the_path_of_an_authored_site() {
    let planet = id(PLANET);
    let seed =
        seed_with(|seed| slots(&generated_sites(&DEMO, seed, &planet, HOME)).contains(&"site-0"));
    let mut core = new_game(&DEMO, seed);
    let site = entity(&core, &id(AUTHORED)).unwrap();
    teleport(&mut core, &site.position);
    // The whole region: the generated site would be in another place than the authored.
    let near = core.nearby(5_000.0).unwrap();
    let near: Vec<_> = near.iter().map(|entity| entity.id.as_str()).collect();
    for under in ["", "/bunkhouse", "/bunkhouse/lamp", "/dropped-kit"] {
        assert!(near.contains(&&*format!("{AUTHORED}{under}")), "{near:?}");
    }
    let replaced = "gen:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    assert!(!near.iter().any(|id| id.starts_with(replaced)), "{near:?}");
    assert_eq!(entity(&core, &id(replaced)), None);
    // Both the generated and the authored site give a generator the same child IDs.
    for parent in [replaced, AUTHORED] {
        for id in ids_under(seed, &id(parent)) {
            assert_eq!(entity(&core, &id), None, "{id}");
        }
    }
}

#[test]
fn nothing_is_under_a_site_that_is_not_there() {
    let planet = id(PLANET);
    let seed =
        seed_with(|seed| !slots(&generated_sites(&DEMO, seed, &planet, FAR)).contains(&"site-2"));
    let core = new_game(&DEMO, seed);
    let site = planet.child(&FAR.slot()).unwrap().child("site-2").unwrap();
    assert_eq!(entity(&core, &site), None);
    for id in ids_under(seed, &site) {
        assert_eq!(entity(&core, &id), None, "{id}");
    }
}

#[test]
fn an_id_of_no_site_and_nothing_in_a_site_gives_nothing() {
    let planet = id(PLANET);
    let settlement = |seed: u64| {
        let sites = generated_sites(&DEMO, seed, &planet, FAR);
        sites.into_iter().find(|s| s.kind == SiteKind::Settlement)
    };
    let seed = seed_with(|seed| settlement(seed).is_some());
    let site = settlement(seed).unwrap().id;
    let core = new_game(&DEMO, seed);
    let house = site.child("house-1").unwrap();
    assert!(entity(&core, &site).is_some() && entity(&core, &house).is_some());

    // Under a parent that is not in the world, the generators would still answer.
    let elsewhere = |from: &str, to: &str| id(&house.as_str().replace(from, to));
    for nothing in [
        // The other layer.
        id(&format!("auth:/{}", site.path())),
        id(&format!("auth:/{}", house.path())),
        id(&AUTHORED.replace("auth", "gen")),
        id(&format!("{}/bunkhouse", AUTHORED.replace("auth", "gen"))),
        // A body that no pack has, one without regions, and a region off the grid.
        elsewhere("tannerow", "gone"),
        elsewhere("tannerow", "dassery-prime"),
        elsewhere("r2-300-1500", "r2-300-2048"),
        elsewhere("r2-300-1500", "r2-300-01500"),
        elsewhere("house-1", "house-9"),
        elsewhere("house-1", "house-1/nothing"),
        // These exist, but are no site and in no site.
        id("auth:/corrowan"),
        id(PLANET),
        planet.child(&FAR.slot()).unwrap(),
        id("auth:/corrowan/player"),
    ] {
        assert_eq!(entity(&core, &nothing), None, "{nothing}");
    }
}

proptest! {
    /// "Invariants" of `docs/verification.md`.
    #[test]
    fn one_entity_is_at_a_path_and_its_parent_is_in_the_world(
        seed: u64,
        home: bool,
        i in 0..2_048u32,
        j in 0..2_048u32,
        face in 0..6u8,
    ) {
        let region = if home { HOME } else { Region { face, i, j } };
        let mut core = new_game(&DEMO, seed);
        let set = GeneratorSet::standard();
        let sites = DEMO.sites(&set, seed, &id(PLANET), region).unwrap().unwrap();
        for (k, site) in sites.iter().enumerate() {
            let found = entity(&core, &site.id).unwrap();
            teleport(&mut core, &found.position);
            // From one of the sites, the whole region.
            let near = core.nearby(if k == 0 { 3_000.0 } else { 100.0 }).unwrap();
            prop_assert!(near.contains(&found));
            let paths: BTreeSet<_> = near.iter().map(|entity| entity.id.path()).collect();
            prop_assert_eq!(paths.len(), near.len());
            let mut parents = BTreeSet::new();
            for found in core.nearby(100.0).unwrap() {
                prop_assert_eq!(entity(&core, &found.id), Some(found.clone()));
                let (parent, _) = found.id.as_str().rsplit_once('/').unwrap();
                match found.kind {
                    EntityKind::Site(_) => {}
                    // The ship is a pack's record under a realm, and stands in a site.
                    EntityKind::Ship => {
                        prop_assert!(entity(&core, &found.parent).is_some(), "{}", found.parent);
                    }
                    // A vehicle is under its line, which is a record of a pack and no entity.
                    EntityKind::Vehicle(_) => {
                        let under = id(parent);
                        prop_assert_eq!(found.parent.path(), under.path());
                        prop_assert!(core.line(&found.parent).is_some(), "{}", found.parent);
                    }
                    _ => {
                        parents.insert(id(parent));
                    }
                }
            }
            for parent in parents {
                prop_assert!(entity(&core, &parent).is_some(), "{parent}");
            }
        }
    }
}

// -- one view of every body (issue 275) -----------------------------------------

/// Issue 275, A1.
#[test]
fn the_core_gives_every_body_and_its_sky_as_sky_and_setting_do() {
    let mut core = new_game(&DEMO, 7);
    let records: Vec<_> = DEMO.records(RecordType::Body).collect();
    for wait in [0, 12_345, 29 * GameTime::DAY.0] {
        let duration = GameTime(wait);
        core.command(Command::Wait { duration }).unwrap();
        let time = core.time();
        for &(name, record) in &records {
            let body = id(name);
            let found = core.body(&body).unwrap();
            assert_eq!(found.id, body);
            let number = |field| record.get(field).and_then(Value::as_float);
            assert_eq!(found.radius, number("radius"), "{name}");
            assert_eq!(found.gm, number("gm"), "{name}");
            let parent = record.get("parent").and_then(Value::as_str);
            assert_eq!(found.parent, parent.map(id), "{name}");
            let grid = DEMO.body(name).map(|shape| shape.region_grid);
            assert_eq!(found.region_grid, grid, "{name}");

            let axes = found.rotation.and_then(|rotation| rotation.axes(time));
            assert_eq!(axes, sky::orientation(&DEMO, &body, time).ok(), "{name}");
            // Its place, from the orbits out to the star, in the order that `sky` adds them.
            let (mut place, mut on) = ([0.0; 3], found);
            while let Some(parent) = on.parent {
                let (orbit, gm) = on.orbit.unwrap();
                let step = orbit.position(gm, time).unwrap().position;
                place = [0, 1, 2].map(|k| place[k] + step[k]);
                on = core.body(&parent).unwrap();
            }
            let expected = sky::position(&DEMO, &body, time).unwrap();
            assert_eq!(place, expected.position, "{name}");

            let system = id(name.rsplit_once('/').unwrap().0);
            let there = records.iter().map(|(other, _)| id(other));
            let there = there.filter(|o| o.as_str().rsplit_once('/').unwrap().0 == system.as_str());
            let expected: Vec<_> = there.map(|other| core.body(&other).unwrap()).collect();
            assert_eq!(core.system(&system), expected, "{name}");

            // Only a body with regions can have the player on it.
            if let Some(shape) = DEMO.body(name) {
                teleport(&mut core, &at(name, [0.0, 0.0, shape.radius * 1.01]));
                let expected = sky(&DEMO, &core.player().position, time).unwrap();
                assert_eq!(core.sky(), Ok(expected), "{name}");
            }
        }
    }
    assert_eq!(core.body(&id("auth:/corrowan/dassery/nowhere")), None);
    assert_eq!(core.system(&id("auth:/corrowan/nowhere")), []);
}

/// Issue 275: what `Core::sky` answers when it has no sky. In the small settings the player
/// starts on the first moon.
#[test]
fn the_sky_of_a_game_says_why_there_is_none() {
    let lacks = |body, field| {
        let body = id(body);
        Err(SkyError::Lacks { body, field })
    };
    let game = |name, first: &str, second: &str| {
        new_game(&setting_of(name, &small_with(first, second)), 7)
    };
    // Neither moon goes round the other.
    let core = game("sky-origin", "", "");
    assert_eq!(core.sky(), Err(SkyError::NoOrigin(id("auth:/rim/lode"))));
    // The second moon goes round the first, which does not turn.
    let core = game("sky-turn", "gm = 1.0e9", &orbit(PEBBLE));
    assert_eq!(core.sky(), lacks(PEBBLE, "rotation_period"));
    // The second moon has a parent and no orbit.
    let core = game("sky-orbit", ROTATION, &format!("parent = '{PEBBLE}'"));
    assert_eq!(core.sky(), lacks(PEBBLE_2, "orbit"));
    // Too far for a sky, and not for a teleport.
    let mut core = new_game(&DEMO, 7);
    teleport(&mut core, &at(PLANET, [0.0, 0.0, 2.0e18]));
    assert_eq!(core.sky(), Err(SkyError::NoSuchPlace));
}

/// Issue 275: a save loads in a world that has lost the body under the player, or its regions.
#[test]
fn the_sky_over_a_body_that_a_load_lost_says_so() {
    const ROCK: &str = "auth:/rim/far/rock";
    // The small moons, and a rock that is alone in a system of its own.
    let with_rock = |name, grid| {
        let rock = format!(
            "{SMALL}
[[system]]
id = 'auth:/rim/far'
name = 'Far'
[[body]]
id = '{ROCK}'
name = 'Rock'
kind = 'moon'
radius = 1_500.0
{grid}
"
        );
        setting_of(name, &rock)
    };
    let mut core = new_game(&with_rock("sky-rock", "region_grid = 5"), 7);
    teleport(&mut core, &at(ROCK, [0.0, 0.0, 1_500.0]));
    let saved = core.save().unwrap();
    let sky_in = |setting| Core::load(setting, &saved).unwrap().0.sky();

    let body = id(ROCK);
    let field = "region_grid";
    let found = sky_in(with_rock("sky-no-grid", ""));
    assert_eq!(found, Err(SkyError::Lacks { body, field }));
    let found = sky_in(setting_of("sky-no-rock", SMALL));
    assert_eq!(found, Err(SkyError::NoSuchBody(id(ROCK))));
}

/// Issue 275: an ID of something that exists and is no body, or no system. For an ID of nothing
/// see `the_core_gives_every_body_and_its_sky_as_sky_and_setting_do`.
#[test]
fn an_id_of_something_else_is_no_body_and_no_system() {
    let core = new_game(&DEMO, 7);
    let region = "gen:/corrowan/dassery/tannerow/r2-1100-960";
    let others = ["auth:/corrowan", region, AUTHORED, MARKET];
    // A body and a system have their ID in the layer that made them, and in no other.
    for other in others
        .into_iter()
        .chain(["auth:/corrowan/dassery", "gen:/corrowan/dassery/tannerow"])
    {
        assert_eq!(core.body(&id(other)), None, "{other}");
    }
    for other in others.into_iter().chain([PLANET, "gen:/corrowan/dassery"]) {
        assert_eq!(core.system(&id(other)), [], "{other}");
    }
}

// -- the live level (docs/adr/0008-live-level-and-gravity.md) ---------------------------

const OTHER: &str = "auth:/corrowan/dassery/pellerby";

/// How long a step is in game time.
const STEP: u64 = 24;

/// The walking speed on the demo's moon, in metres per second, worked out by hand from its
/// record: 4 * sqrt(1.4876 / 6).
const MOON_SPEED: f64 = 1.9917;

/// The ground of a body of the demo in the game of `seed`, in any direction.
fn ground(seed: u64, body: &str, direction: [f64; 3]) -> Position {
    let direction = unit(direction);
    let radius = DEMO.body(body).unwrap().radius;
    let ground = radius + terrain(&DEMO, seed, &id(body)).height(direction);
    at(body, direction.map(|x| x * ground))
}

fn from_centre(position: &Position) -> f64 {
    distance(position.coordinates, [0.0; 3])
}

/// The place `by` metres straight above another.
fn above(position: &Position, by: f64) -> Position {
    let times = 1.0 + by / from_centre(position);
    let coordinates = position.coordinates.map(|x| x * times);
    let body = position.body.clone();
    Position { body, coordinates }
}

/// A new game of the demo with the player at `to`.
fn game_at(to: &Position) -> Core {
    let mut core = new_game(&DEMO, 7);
    teleport(&mut core, to);
    core
}

/// Takes steps in which nothing happens.
fn quiet_steps(core: &mut Core, steps: u64) {
    for step in 0..steps {
        assert_eq!(core.step(), Ok(vec![]), "step {step}");
    }
}

/// Takes steps until the player lands, and says how many. The last is the one that lands.
fn fall(core: &mut Core) -> u64 {
    for step in 1..=10_000 {
        let events = core.step().unwrap();
        if events == [Event::Landed] {
            return step;
        }
        assert_eq!(events, []);
    }
    panic!("no landing");
}

/// What the queries of the state say, but for the fact log.
fn queries(core: &Core) -> (String, GameTime, Position) {
    let (hash, time, position, _) = state(core);
    (hash, time, position)
}

/// A command that no game does.
fn refused() -> Command {
    let to = at("auth:/corrowan/gone", [1.0; 3]);
    Command::Teleport { to }
}

#[test]
fn the_ground_is_where_a_step_puts_a_player_below_it() {
    let grounds = [(7, PLANET), (8, PLANET), (7, OTHER)].map(|(seed, body)| {
        let surface = ground(seed, body, [1.0, 2.0, 3.0]);
        let mut core = new_game(&DEMO, seed);
        let [high, low] = [1.0e5, -5.0e3].map(|by| above(&surface, by));
        let [from_high, from_low] =
            [&high, &low].map(|position| core.ground(position).unwrap().unwrap());
        for found in [&from_high, &from_low] {
            assert_eq!(found.body, surface.body);
            let off = distance(found.coordinates, surface.coordinates);
            assert!(off < 1e-6, "{seed} {body}: {off}");
        }
        teleport(&mut core, &low);
        quiet_steps(&mut core, 1);
        assert_eq!(core.player().position, from_low, "{seed} {body}");
        from_low
    });
    // Another seed has another ground.
    assert!(distance(grounds[0].coordinates, grounds[1].coordinates) > 1.0);
}

#[test]
fn no_ground_is_above_or_below_what_is_no_place() {
    let core = new_game(&DEMO, 7);
    for nowhere in [
        at(PLANET, [0.0; 3]),
        at(PLANET, [1.0, f64::NAN, 1.0]),
        at(PLANET, [1.0, 1.0, f64::INFINITY]),
        at("auth:/corrowan/dassery/dassery-prime", [1.0; 3]),
        at("auth:/corrowan/dassery/gone", [1.0; 3]),
    ] {
        assert_eq!(core.region(&nowhere), None, "{nowhere:?}");
        assert_eq!(core.ground(&nowhere), Ok(None), "{nowhere:?}");
    }
}

#[test]
fn ground_that_no_number_reaches_is_no_place() {
    let huge = SMALL
        .replace("radius = 1_500.0", "radius = 1.7e308")
        .replace("amplitude = 200.0", "amplitude = 1.7e308")
        .replace("wavelength = 2_000.0", "wavelength = 1.0e308");
    let setting = setting_of("huge-ground", &huge);
    let core = (0..100).find_map(|seed| Core::new_game(setting.clone(), seed).ok());
    let core = core.unwrap();
    let mut nowhere = 0;
    for x in 0..100 {
        let from = at("auth:/rim/lode/pebble", [f64::from(x) - 50.0, 30.0, 10.0]);
        match core.ground(&from).unwrap() {
            Some(found) => assert!(found.coordinates.iter().all(|x| x.is_finite())),
            None => nowhere += 1,
        }
    }
    assert!((1..100).contains(&nowhere), "{nowhere}");
}

#[test]
fn the_gravity_is_that_of_the_body_that_the_player_is_on() {
    for body in [PLANET, OTHER] {
        let record = DEMO.record(RecordType::Body, body).unwrap();
        let float = |field| record.get(field).and_then(Value::as_float).unwrap();
        let expected = float("gm") / (float("radius") * float("radius"));
        for by in [-5.0e3, 0.0, 1.0e6] {
            let core = game_at(&above(&ground(7, body, [1.0, 2.0, 3.0]), by));
            let gravity = core.gravity().unwrap();
            let off = (gravity / expected - 1.0).abs();
            assert!(off < 1e-12, "{body} {by}: {gravity} and not {expected}");
        }
    }
}

/// The time and the place of the sky are those of the live game (D12).
#[test]
fn the_setting_of_a_game_gives_its_sky() {
    let seen = |core: &Core| sky(core.setting(), &core.player().position, core.time()).unwrap();
    let mut core = new_game(&DEMO, 7);
    let start = seen(&core);
    core.set_move_input([0.0, 1.0], 0.0);
    quiet_steps(&mut core, 60);
    let after = seen(&core);
    assert_ne!(after, start);

    assert_eq!(core.facts(), []);
    wait(&mut core, 0);
    assert_ne!(core.facts(), []);
    assert_eq!(seen(&core), after);
    let (loaded, _) = Core::load(DEMO.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(seen(&loaded), after);
}

#[test]
fn a_heading_goes_from_north_to_east_and_the_direction_is_seen_from_it() {
    const EAST: f64 = std::f64::consts::FRAC_PI_2;
    let body = DEMO.body(PLANET).unwrap();
    // The last one is beside the pole, where north is another way than in the middle of the
    // region. The axes are those of the middle.
    let polar = Region {
        face: 4,
        i: 1_024,
        j: 1_024,
    };
    for (region, part) in [(HOME, [0.5, 0.5]), (FAR, [0.1, 0.8]), (polar, [0.01, 0.02])] {
        let start = ground(7, PLANET, region.direction(body.region_grid, part));
        let frame = Frame::surface(region, body).unwrap();
        // The direction to the right and forward, the heading, and the metres to the east
        // and to the north after a second.
        for (direction, heading, expected) in [
            ([0.0, 1.0], 0.0, [0.0, 4.0]),
            ([0.0, 1.0], EAST, [4.0, 0.0]),
            ([1.0, 0.0], 0.0, [4.0, 0.0]),
            ([-1.0, 0.0], EAST, [0.0, 4.0]),
            ([0.0, -1.0], 0.0, [0.0, -4.0]),
            ([0.0, 1.0], EAST / 3.0, [2.0, 3.4641]),
            // Less than all the way is slower, and more is no faster.
            ([0.0, 0.5], 0.0, [0.0, 2.0]),
            ([3.0, 4.0], 0.0, [2.4, 3.2]),
            // Its length is no number, and neither is one of its parts seen from the heading.
            ([f64::MAX, f64::MAX], EAST / 2.0, [4.0, 0.0]),
        ] {
            let mut core = game_at(&start);
            core.set_move_input(direction, heading);
            quiet_steps(&mut core, 60);
            let [from, to] =
                [&start, &core.player().position].map(|p| frame.to_child(p.coordinates));
            let off = [0, 1].map(|k| (to[k] - from[k] - expected[k]).abs());
            assert!(
                off[0] < 0.01 && off[1] < 0.01,
                "{direction:?} {heading}: {off:?}"
            );
        }
    }
}

#[test]
fn a_heading_is_along_the_region_that_the_step_starts_in() {
    // One region on each face, so the axes of two neighbours are far apart.
    let flat = SMALL
        .replace("region_grid = 5", "region_grid = 1\ngm = 1.0e6")
        .replace("amplitude = 200.0", "amplitude = 0.0")
        .replace("r0-3-3", "r0-0-0");
    let setting = setting_of("next-region", &flat);
    let moon = "auth:/rim/lode/pebble";
    let mut core = new_game(&setting, 7);
    let start = unit([0.6, 0.5, 0.599]).map(|x| x * 1_500.0);
    teleport(&mut core, &at(moon, start));
    core.set_move_input([0.0, 1.0], 0.7);
    let mut faces = BTreeMap::new();
    for _ in 0..60 {
        let from = core.player().position.coordinates;
        quiet_steps(&mut core, 1);
        let to = core.player().position.coordinates;

        let body = setting.body(moon).unwrap();
        let region = Region::at(from, body.region_grid);
        *faces.entry(region.face).or_insert(0) += 1;
        let frame = Frame::surface(region, body).unwrap();
        let [middle, ahead] = [[0.0; 3], [0.7f64.sin(), 0.7f64.cos(), 0.0]];
        let [middle, ahead] = [middle, ahead].map(|place| frame.to_parent(place));
        // Along the horizon of the player.
        let (up, way) = (unit(from), [0, 1, 2].map(|k| ahead[k] - middle[k]));
        let along = up[0] * way[0] + up[1] * way[1] + up[2] * way[2];
        let expected = unit([0, 1, 2].map(|k| way[k] - along * up[k]));
        let off = distance(unit([0, 1, 2].map(|k| to[k] - from[k])), expected);
        assert!(off < 1e-3, "{faces:?}: {off}");
    }
    assert!(faces[&0] > 10 && faces[&4] > 10, "{faces:?}");
}

#[test]
fn a_player_without_a_finite_input_stands_still() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    for (direction, heading) in [
        ([0.0, 0.0], 1.0),
        ([f64::NAN, 1.0], 0.0),
        ([1.0, f64::INFINITY], 0.0),
        ([0.0, 1.0], f64::NAN),
        ([0.0, 1.0], f64::NEG_INFINITY),
    ] {
        let mut core = game_at(&start);
        core.set_move_input([0.0, 1.0], 0.0);
        quiet_steps(&mut core, 1);
        let walked = core.player().position.clone();
        assert_ne!(walked, start);
        core.set_move_input(direction, heading);
        quiet_steps(&mut core, 100);
        assert_eq!(core.player().position, walked, "{direction:?} {heading}");
        assert_eq!(core.time(), GameTime(101 * STEP));
    }
}

#[test]
fn a_jump_is_as_high_and_as_long_as_the_gravity_lets_it() {
    // The gravity of each, worked out by hand from its record.
    for (body, gravity) in [(PLANET, 6.3774), (OTHER, 1.4876)] {
        let start = ground(7, body, [1.0, 2.0, 3.0]);
        let mut core = game_at(&start);
        core.jump();
        let (mut top, mut steps) = (0.0f64, 0);
        loop {
            steps += 1;
            let events = core.step().unwrap();
            top = top.max(from_centre(&core.player().position) - from_centre(&start));
            if events == [Event::Landed] {
                break;
            }
            assert_eq!(events, []);
            assert!(steps < 1_000, "{body}: no landing");
            // In the air this does nothing, also not after the landing.
            core.jump();
        }
        let (high, long) = (4.5 / gravity, 6.0 / gravity * 60.0);
        assert!((top - high).abs() < 0.04, "{body}: {top} m and not {high}");
        let off = f64::from(steps) - long;
        assert!(off.abs() <= 2.0, "{body}: {steps} steps and not {long}");
        assert!(distance(core.player().position.coordinates, start.coordinates) < 1e-3);

        // One call is one jump.
        let landed = core.player().position.clone();
        quiet_steps(&mut core, 10);
        assert_eq!(core.player().position, landed);
    }
}

#[test]
fn the_input_moves_the_player_in_the_air_too() {
    let start = ground(7, OTHER, [1.0, 2.0, 3.0]);
    let mut core = game_at(&start);
    core.set_move_input([0.0, 1.0], 0.5);
    core.jump();
    quiet_steps(&mut core, 120);
    let there = core.player().position.clone();
    let below = ground(7, OTHER, there.coordinates);
    assert!(from_centre(&there) - from_centre(&below) > 1.0);
    let off = distance(start.coordinates, below.coordinates) - 2.0 * MOON_SPEED;
    assert!(off.abs() < 0.04, "{off}");
    // The ground there ends the jump, and not that at its start.
    fall(&mut core);
    let there = &core.player().position;
    let below = ground(7, OTHER, there.coordinates);
    assert!(distance(there.coordinates, below.coordinates) < 1e-3);
}

/// Semi-implicit Euler: the speed changes first, and the new speed moves the player.
#[test]
fn the_first_step_of_a_fall_moves_the_player() {
    for (body, gravity) in [(PLANET, 6.3774), (OTHER, 1.4876)] {
        let high = above(&ground(7, body, [1.0, 2.0, 3.0]), 100.0);
        let mut core = game_at(&high);
        for speeds in [1.0, 3.0, 6.0, 10.0] {
            quiet_steps(&mut core, 1);
            let fallen = from_centre(&high) - from_centre(&core.player().position);
            let off = fallen - speeds * gravity / 3_600.0;
            assert!(off.abs() < 1e-6, "{body}: {fallen} m, {off}");
        }
    }
}

/// The way of the input is that of the middle of the region, and the player's horizon is not.
#[test]
fn walking_is_as_fast_far_from_the_middle_of_a_region() {
    let flat = SMALL
        .replace("region_grid = 5", "region_grid = 1\ngm = 1.0e6")
        .replace("amplitude = 200.0", "amplitude = 0.0")
        .replace("r0-3-3", "r0-0-0");
    let setting = setting_of("flat", &flat);
    for heading in 0..8 {
        let mut core = new_game(&setting, 7);
        let start = unit([1.0, 0.9, 0.9]).map(|x| x * 1_500.0);
        teleport(&mut core, &at("auth:/rim/lode/pebble", start));
        core.set_move_input([0.0, 1.0], f64::from(heading) * 0.8);
        quiet_steps(&mut core, 60);
        // So little gravity gives the least walking speed.
        let off = distance(core.player().position.coordinates, start) - 1.5;
        assert!(off.abs() < 1e-3, "{heading}: {off}");
    }
}

/// With a gravity by the square of the distance from the centre it takes more steps.
#[test]
fn gravity_is_the_same_far_above_the_ground() {
    let high = above(&ground(7, PLANET, [1.0, 2.0, 3.0]), 50_000.0);
    let steps = fall(&mut game_at(&high)) as f64;
    let expected = (2.0 * 50_000.0 / 6.3774f64).sqrt() * 60.0;
    let off = (steps - expected).abs();
    assert!(off <= 2.0, "{steps} steps and not {expected}");
}

#[test]
fn a_fall_ends_within_a_millimetre_of_the_ground() {
    let surface = ground(7, PLANET, [1.0, 2.0, 3.0]);
    // The first step of a fall goes 1.77 mm down.
    let mut core = game_at(&above(&surface, 0.0026));
    assert_eq!(core.step(), Ok(vec![Event::Landed]));
    let off = distance(core.player().position.coordinates, surface.coordinates);
    assert!(off < 1e-6, "{off}");

    let mut core = game_at(&above(&surface, 0.0029));
    quiet_steps(&mut core, 1);
}

#[test]
fn a_step_puts_a_player_below_the_ground_on_it() {
    let surface = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let up = unit(surface.coordinates);
    for depth in [0.01, 5.0, from_centre(&surface) - 1.0] {
        let mut core = game_at(&above(&surface, -depth));
        // It is no fall.
        quiet_steps(&mut core, 1);
        let found = &core.player().position;
        assert!(
            distance(found.coordinates, surface.coordinates) < 1e-3,
            "{depth}"
        );
    }
    // Also with a length whose square is no number.
    let mut core = game_at(&at(PLANET, up.map(|x| x * 1e-300)));
    quiet_steps(&mut core, 1);
    assert!(distance(core.player().position.coordinates, surface.coordinates) < 1e-3);
}

#[test]
fn a_teleport_ends_a_fall_and_a_wait_or_a_refused_command_does_not() {
    let high = above(&ground(7, PLANET, [1.0, 2.0, 3.0]), 10.0);
    let alone = fall(&mut game_at(&high));

    let mut core = game_at(&above(&high, 1_000.0));
    quiet_steps(&mut core, 300);
    teleport(&mut core, &high);
    assert_eq!(core.player().position, high);
    assert_eq!(fall(&mut core), alone);

    // The player hangs in the air while a wait passes, and then falls on.
    let mut core = game_at(&high);
    quiet_steps(&mut core, 50);
    let there = core.player().position.clone();
    assert!(from_centre(&high) - from_centre(&there) > 1.0);
    wait(&mut core, 1_000);
    assert!(core.command(refused()).is_err());
    assert_eq!(core.player().position, there);
    assert_eq!(50 + fall(&mut core), alone);
}

#[test]
fn the_input_stays_after_a_teleport() {
    let mut core = new_game(&DEMO, 7);
    core.set_move_input([0.0, 1.0], 1.0);
    quiet_steps(&mut core, 1);
    let start = ground(7, OTHER, [1.0, 2.0, 3.0]);
    teleport(&mut core, &start);
    quiet_steps(&mut core, 60);
    let walked = distance(core.player().position.coordinates, start.coordinates);
    assert!((walked - MOON_SPEED).abs() < 0.02, "{walked}");

    // A jump that waits, too.
    core.jump();
    teleport(&mut core, &start);
    quiet_steps(&mut core, 1);
    assert!(from_centre(&core.player().position) - from_centre(&start) > 0.03);
}

/// How the facts look that A5 of issue 29 asks for, and what a replay of them gives.
#[test]
fn a_command_after_steps_first_logs_the_time_and_the_way() {
    let mut core = new_game(&DEMO, 7);
    core.set_move_input([0.0, 1.0], 1.0);
    let (k, m, d) = (90, 30, 1_000);
    quiet_steps(&mut core, k);
    assert_eq!(core.time(), GameTime(k * STEP));
    assert_eq!(core.facts(), []);
    let p = core.player().position.clone();
    wait(&mut core, d);
    let walked = k * STEP;
    assert_log(
        &core,
        &[
            (0, waited(walked)),
            (walked, moved(&p)),
            (walked, waited(d)),
        ],
    );
    assert_eq!(core.time(), GameTime(walked + d));

    quiet_steps(&mut core, m);
    let q = at(PLANET, [4.0e6, 5.0, 6.0]);
    teleport(&mut core, &q);
    let all = walked + d + m * STEP;
    assert_log(&core, &[(0, waited(all)), (all, moved(&q))]);

    let again = replay(&DEMO, 7, core.facts()).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(state(&again), state(&core));
}

#[test]
fn a_command_that_fails_after_steps_leaves_only_their_facts() {
    let play = |parts: &[u64]| {
        let mut core = new_game(&DEMO, 7);
        core.set_move_input([0.6, 0.8], 2.0);
        for steps in parts {
            quiet_steps(&mut core, *steps);
            let before = queries(&core);
            assert!(core.command(refused()).is_err());
            assert_eq!(queries(&core), before);
        }
        core
    };
    let core = play(&[100]);
    let end = 100 * STEP;
    let log = [(0, waited(end)), (end, moved(&core.player().position))];
    assert_log(&core, &log);
    // Wherever the commands fell between the steps.
    for parts in [&[40, 60][..], &[1, 0, 98, 1]] {
        assert_eq!(state(&play(parts)), state(&core), "{parts:?}");
    }
}

/// A3 of issue 29, and the time of R4.
#[test]
fn ten_thousand_steps_leave_two_facts_in_a_save() {
    let mut core = new_game(&QUIET, 7);
    let lines = |core: &Core| {
        String::from_utf8(core.save().unwrap())
            .unwrap()
            .lines()
            .count()
    };
    assert_eq!(lines(&core), 2);
    core.set_move_input([0.0, 1.0], 0.3);
    let mut at_the_hour = None;
    for _ in 0..10_000 {
        core.step().unwrap();
        if core.time() == GameTime(HOUR) {
            at_the_hour = Some(core.player().position.clone());
        }
    }
    // The step that reached the whole hour made facts, and the steps after it did not yet.
    let log = [(0, waited(HOUR)), (HOUR, moved(&at_the_hour.unwrap()))];
    assert_log(&core, &log);
    assert_eq!(lines(&core), 4);
    assert_log(&core, &log);

    // As if the player had waited, and gone there.
    let mut same = new_game(&QUIET, 7);
    wait(&mut same, 10_000 * STEP);
    assert_eq!(core.time(), same.time());
    teleport(&mut same, &core.player().position);
    assert_eq!(core.save(), same.save());
    assert_eq!(core.state_hash(), same.state_hash());
}

#[test]
fn what_is_near_and_what_is_carried_follow_the_steps() {
    let mut core = new_game(&DEMO, 7);
    let kit = id(&format!("{AUTHORED}/dropped-kit"));
    core.command(Command::Take { item: kit.clone() }).unwrap();
    let site = |core: &Core| {
        let near = core.nearby(5.0).unwrap();
        near.iter().any(|entity| entity.id == id(AUTHORED))
    };
    assert!(site(&core));
    core.set_move_input([0.0, 1.0], 0.0);
    quiet_steps(&mut core, 150);
    assert!(!site(&core));
    let here = core.player().position.clone();
    assert_eq!(entity(&core, &kit).unwrap().position, here);
    let (loaded, _) = Core::load(DEMO.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(loaded.player(), core.player());
    assert_eq!(loaded.state_hash(), core.state_hash());

    // A drop is where the player is, and not where they were before the steps.
    core.command(Command::Drop { item: kit.clone() }).unwrap();
    let parent = entity(&core, &kit).unwrap().parent;
    let took = PlayerFact::Took { item: kit.clone() };
    let dropped = PlayerFact::Dropped {
        item: kit,
        parent,
        position: here.clone(),
    };
    let end = 150 * STEP;
    assert_log(
        &core,
        &[
            (0, took),
            (0, waited(end)),
            (end, moved(&here)),
            (end, dropped),
        ],
    );
}

/// D14 of issue 29, in the setting of the sample save.
#[test]
fn a_step_on_a_body_without_a_gm_is_refused() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1/setting.toml")).unwrap();
    let mut core = new_game(&setting, 7);
    wait(&mut core, 5);
    core.set_move_input([0.0, 1.0], 0.0);
    core.jump();
    let before = state(&core);
    let error = CommandError::Lacks {
        body: id("auth:/rim/lode/pebble"),
        field: "gm",
    };
    assert_eq!(error.to_string(), "auth:/rim/lode/pebble has no gm");
    assert_eq!(core.gravity(), Err(error.clone()));
    assert_eq!(core.step(), Err(error));
    assert_eq!(state(&core), before);
    // No step was counted, so there is nothing to log.
    wait(&mut core, 1);
    assert_log(&core, &[(0, waited(6))]);
}

/// A teleport takes any finite place.
#[test]
fn a_step_far_from_a_body_has_a_place_or_is_refused() {
    for far in [1.0e9, 1.0e300] {
        let mut core = game_at(&at(PLANET, [far, -far, far]));
        core.set_move_input([0.0, 1.0], 0.0);
        core.jump();
        quiet_steps(&mut core, 10);
        core.save().unwrap();
        assert_eq!(core.time(), GameTime(10 * STEP));
    }
    // So far that the distance from the centre is no number.
    let mut core = game_at(&at(PLANET, [f64::MAX, f64::MAX, f64::MAX]));
    let before = state(&core);
    assert_eq!(core.step(), Err(CommandError::NoSuchPlace));
    assert_eq!(state(&core), before);
}

#[test]
fn a_refused_step_keeps_the_jump() {
    let mut core = game_at(&at(PLANET, [f64::MAX; 3]));
    core.jump();
    assert_eq!(core.step(), Err(CommandError::NoSuchPlace));
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    teleport(&mut core, &start);
    quiet_steps(&mut core, 1);
    assert!(from_centre(&core.player().position) - from_centre(&start) > 0.03);
}

proptest! {
    /// Whatever a pack makes of the radius, the gravity and the ground of a body.
    #[test]
    fn a_step_on_any_body_has_a_place_or_is_refused(
        radius in -9.0..308.2,
        gm in -307.0..308.2,
        rough in 0.0..=1.0,
        direction in [-1.0..1.0, -1.0..1.0, -1.0..1.0],
        far in prop_oneof![3 => -300.0..308.0, 1 => 308.0..308.25],
        steps in 1..20u64,
    ) {
        let radius = 10f64.powf(radius);
        let records = SMALL
            .replace("radius = 1_500.0", &format!("radius = {radius:e}\ngm = {:e}", 10f64.powf(gm)))
            .replace("amplitude = 200.0", &format!("amplitude = {:e}", radius * rough))
            .replace("wavelength = 2_000.0", &format!("wavelength = {radius:e}"));
        let setting = setting_of("any-body", &records);
        let Ok(mut core) = Core::new_game(setting.clone(), 7) else {
            return Ok(());
        };
        let to = at("auth:/rim/lode/pebble", direction.map(|x: f64| x * 10f64.powf(far)));
        for to in [None, Some(to)] {
            if let Some(to) = to {
                prop_assume!(core.command(Command::Teleport { to }).is_ok());
            }
            core.set_move_input([0.0, 1.0], 1.0);
            core.jump();
            for _ in 0..steps {
                let before = queries(&core);
                match core.step() {
                    Ok(_) => prop_assert_ne!(core.time(), before.1),
                    Err(error) => {
                        prop_assert_eq!(error, CommandError::NoSuchPlace);
                        prop_assert_eq!(queries(&core), before);
                    }
                }
            }
            let saved = core.save().unwrap();
            let (loaded, _) = Core::load(setting.clone(), &saved).unwrap();
            prop_assert_eq!(queries(&loaded), queries(&core));
        }
    }
}

/// Anything that a client does with a game.
#[derive(Clone, Debug)]
enum Act {
    Command(Command),
    Input([f64; 2], f64),
    Jump,
    Steps(u64),
    Save,
}

fn any_act() -> impl Strategy<Value = Act> {
    let input = ([-1.0..1.0, -1.0..1.0], -4.0..4.0);
    prop_oneof![
        4 => any_command().prop_map(Act::Command),
        2 => input.prop_map(|(direction, heading)| Act::Input(direction, heading)),
        1 => Just(Act::Jump),
        4 => (0..20u64).prop_map(Act::Steps),
        2 => Just(Act::Save),
    ]
}

/// Does an act that is no save. `false` if it is a command that the game refuses. No step is
/// refused but where the clock ends: every place that a command of [`any_command`] leads to
/// has a ground.
fn act(core: &mut Core, act: Act) -> bool {
    match act {
        Act::Command(command) => return core.command(command).is_ok(),
        Act::Input(direction, heading) => core.set_move_input(direction, heading),
        Act::Jump => core.jump(),
        Act::Steps(steps) => {
            for _ in 0..steps {
                match core.time().0.checked_add(STEP) {
                    Some(after) => {
                        core.step().unwrap();
                        assert_eq!(core.time(), GameTime(after));
                    }
                    None => assert_eq!(core.step(), Err(CommandError::EndOfTime)),
                }
            }
        }
        Act::Save => {}
    }
    true
}

proptest! {
    /// R4 of issue 29.
    #[test]
    fn a_player_walks_at_the_speed_of_the_body(
        on_moon: bool,
        direction in [-1.0..1.0, -1.0..1.0, -1.0..1.0],
        heading in -4.0..4.0,
        steps in 1..=200u64,
    ) {
        prop_assume!(distance(direction, [0.0; 3]) > 1e-3);
        let body = if on_moon { OTHER } else { PLANET };
        let start = ground(7, body, direction);
        let mut core = game_at(&start);
        core.set_move_input([0.0, 1.0], heading);
        let mut way = 0.0;
        for _ in 0..steps {
            let from = core.player().position.coordinates;
            prop_assert_eq!(core.step(), Ok(vec![]));
            way += distance(from, core.player().position.coordinates);
        }
        let end = &core.player().position;
        // Along the ground, and on it, and straight on.
        let speed = if on_moon { MOON_SPEED } else { 4.0 };
        let expected = steps as f64 * speed / 60.0;
        prop_assert!((way / expected - 1.0).abs() < 0.01, "{way} {expected}");
        let below = ground(7, body, end.coordinates);
        prop_assert!(distance(end.coordinates, below.coordinates) < 1e-3);
        let straight = distance(start.coordinates, end.coordinates);
        prop_assert!((straight / expected - 1.0).abs() < 0.01, "{straight} {expected}");
    }

    /// "Split waits" of `docs/verification.md`: a save that is thrown away changes nothing,
    /// wherever it is taken, and one that is loaded has the game as it was.
    #[test]
    fn a_save_between_steps_changes_nothing(
        seed: u64,
        acts in vec(any_act(), 0..=40),
        last in any_command(),
    ) {
        let (mut core, mut without) = (new_game(&QUIET, seed), new_game(&QUIET, seed));
        for next in acts.into_iter().chain([Act::Command(last)]) {
            if let Act::Save = next {
                let before = state(&core);
                let saved = core.save().unwrap();
                prop_assert_eq!(&state(&core), &before);
                let (loaded, _) = Core::load(QUIET.clone(), &saved).unwrap();
                prop_assert_eq!(queries(&loaded), queries(&core));
                prop_assert_eq!(loaded.save().unwrap(), saved);
            } else {
                act(&mut without, next.clone());
                act(&mut core, next);
            }
        }
        prop_assert_eq!(state(&core), state(&without));
    }

    /// `moves_and_waits_leave_at_most_three_facts` for a game that is also stepped, and the
    /// replay of its log.
    #[test]
    fn steps_and_commands_leave_at_most_three_facts(
        seed: u64,
        acts in vec(any_act(), 0..=40),
    ) {
        let mut core = new_game(&QUIET, seed);
        let mut last_move = None;
        let mut logged = GameTime(0);
        for next in acts {
            let Act::Command(command) = next.clone() else {
                act(&mut core, next);
                continue;
            };
            let before = queries(&core);
            if core.time() != logged {
                last_move = Some((core.time(), core.player().position.clone()));
            }
            let done = act(&mut core, next);
            logged = core.time();
            match command {
                Command::Teleport { to } if done => last_move = Some((core.time(), to)),
                _ if !done => prop_assert_eq!(queries(&core), before),
                _ => {}
            }

            tail_rule(&core, &last_move)?;
            let again = replay(&QUIET, seed, core.facts());
            let again = again.unwrap_or_else(|error| panic!("{error}"));
            prop_assert_eq!(state(&again), state(&core));
        }
    }
}

// -- the macro tick (docs/adr/0010-macro-tick-and-market.md) -----------------------------

/// The stock and the price of the market of the demo.
fn market(core: &Core) -> Option<(u32, u32)> {
    core.market(&id(MARKET)).map(|m| (m.stock, m.price))
}

/// The stock and the price of the market of the demo after each of `ticks` ticks, from its
/// record on. The numbers are small, so nothing here can be too large for a number, and the
/// stock never ends.
fn expected(setting: &Setting, ticks: u64) -> Vec<(u32, u32)> {
    let record = setting.record(RecordType::Market, MARKET).unwrap();
    let number = |field| record.get(field).and_then(Value::as_integer).unwrap();
    let mut stock = number("stock");
    let mut sequence = Vec::new();
    for _ in 0..ticks {
        stock += number("production_per_tick") - number("consumption_per_tick");
        stock = stock.min(number("capacity"));
        let price = number("base_price") * number("target_stock") / stock;
        let price = price.clamp(number("min_price"), number("max_price"));
        sequence.push((stock as u32, price as u32));
    }
    sequence
}

/// The fact of the tick at an hour from the start.
fn ticked(seq: u64, hour: u64, (stock, price): (u32, u32)) -> Fact {
    let id = id(MARKET);
    let changed = vec![ChangedMarket { id, stock, price }];
    Fact::by_rule(
        seq,
        GameTime(hour * HOUR),
        "market",
        MacroFact::Markets(changed),
    )
}

fn by_player(seq: u64, time: u64, kind: PlayerFact) -> Fact {
    Fact::by_player(seq, GameTime(time), kind)
}

/// P1, P2 and P9 of issue 32.
#[test]
fn a_wait_ticks_at_each_whole_hour_that_it_reaches() {
    let mut core = new_game(&DEMO, 7);
    let has_market = |core: &Core| {
        let save = String::from_utf8(core.save().unwrap()).unwrap();
        save.contains("\"kind\":\"market\"")
    };
    assert_eq!(market(&core), Some((4_000, 1_500)));
    assert!(!has_market(&core));
    let sequence = expected(&DEMO, 4);
    let mut log = vec![];

    // One unit before the hour, on it, and after it.
    wait(&mut core, HOUR - 1);
    log.push(by_player(0, 0, waited(HOUR - 1)));
    assert_eq!(core.facts(), log);
    assert_eq!((core.macro_ticks(), core.market_visits()), (0, 0));
    assert_eq!(market(&core), Some((4_000, 1_500)));
    assert!(!has_market(&core));
    wait(&mut core, 1);
    log = vec![by_player(0, 0, waited(HOUR)), ticked(1, 1, sequence[0])];
    assert_eq!(core.facts(), log);
    assert_eq!(market(&core), Some((3_997, 1_501)));
    assert!(has_market(&core));
    // Not once more at the hour that it starts at.
    wait(&mut core, 10);
    log.push(by_player(2, HOUR, waited(10)));
    assert_eq!(core.facts(), log);
    assert_eq!((core.macro_ticks(), core.market_visits()), (1, 1));

    // From a time that is no hour, over three of them.
    wait(&mut core, 3 * HOUR);
    log[2] = by_player(2, HOUR, waited(3 * HOUR + 10));
    log.extend((2..5).map(|hour| ticked(hour + 1, hour, sequence[hour as usize - 1])));
    assert_eq!(core.facts(), log);
    assert_eq!(market(&core), Some(sequence[3]));
    assert_eq!((core.macro_ticks(), core.market_visits()), (4, 4));

    // A replay counts them too, and a load starts at 0.
    let again = replay(&DEMO, 7, core.facts()).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!((again.macro_ticks(), again.market_visits()), (4, 4));
    let (loaded, _) = Core::load(DEMO.clone(), &core.save().unwrap()).unwrap();
    assert_eq!((loaded.macro_ticks(), loaded.market_visits()), (0, 0));
    assert_eq!(market(&loaded), market(&core));
}

/// P3 and P6 of issue 32, and "steps and waits give the same market" of its R4.
#[test]
fn a_step_that_reaches_a_whole_hour_makes_facts_and_then_ticks() {
    // With the second start the step that crosses the hour ends 10 units after it.
    for start in [0, 10] {
        let mut core = new_game(&DEMO, 7);
        wait(&mut core, start);
        core.set_move_input([0.0, 1.0], 0.3);
        let mut there = None;
        for _ in 0..10_000 {
            core.step().unwrap();
            if core.time() == GameTime(HOUR + start) {
                there = Some(core.player().position.clone());
            }
        }
        let sequence = expected(&DEMO, 3);
        let log = vec![
            by_player(0, 0, waited(HOUR + start)),
            by_player(1, HOUR + start, moved(&there.unwrap())),
            ticked(2, 1, sequence[0]),
        ];
        assert_eq!(core.facts(), log);
        assert_eq!(market(&core), Some(sequence[0]));
        let saved = core.save().unwrap();
        // The header, the player, the market, and two facts more than the log has.
        assert_eq!(saved.iter().filter(|byte| **byte == b'\n').count(), 3 + 5);
        assert_eq!(core.facts(), log);

        while core.time().0 < 3 * HOUR {
            core.step().unwrap();
        }
        assert_eq!((core.macro_ticks(), core.market_visits()), (3, 3));
        let mut same = new_game(&DEMO, 7);
        wait(&mut same, core.time().0);
        teleport(&mut same, &core.player().position);
        assert_eq!(market(&core), Some(sequence[2]));
        assert_eq!(market(&same), market(&core));
        assert_eq!(same.state_hash(), core.state_hash());
        assert_ne!(same.facts(), core.facts());
        for core in [&core, &same] {
            let again = replay(&DEMO, 7, core.facts()).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(state(&again), state(core));
        }
    }
}

/// P3 of issue 32: when facts are made does not depend on what a tick changes.
#[test]
fn a_step_that_reaches_a_whole_hour_makes_facts_if_the_tick_changes_nothing() {
    let mut core = new_game(&AT_REST, 7);
    wait(&mut core, HOUR - 2 * STEP);
    quiet_steps(&mut core, 1);
    assert_eq!(core.facts().len(), 1);
    quiet_steps(&mut core, 2);
    let log = [(0, waited(HOUR)), (HOUR, moved(&core.player().position))];
    assert_log(&core, &log);
    assert_eq!((core.macro_ticks(), core.market_visits()), (1, 1));
    assert_eq!(market(&core), Some((4_000, 1_500)));
    let save = String::from_utf8(core.save().unwrap()).unwrap();
    assert!(!save.contains("\"kind\":\"market\""));
}

/// P11 of issue 32.
#[test]
fn a_market_is_no_entity_and_has_a_query_of_its_own() {
    let mut core = new_game(&DEMO, 7);
    let ids: Vec<_> = core.setting().records(RecordType::Market).collect();
    let [(found, _)] = ids[..] else {
        panic!("{ids:?}");
    };
    assert_eq!(found, MARKET);
    let sold = core.market(&id(MARKET)).unwrap();
    assert_eq!(
        (sold.good.as_str(), sold.stock, sold.price),
        ("ration-pack", 4_000, 1_500)
    );
    let kit = format!("{AUTHORED}/dropped-kit");
    let gone = format!("{MARKET}-2");
    for other in [AUTHORED, PLANET, &kit, &gone] {
        assert_eq!(core.market(&id(other)), None, "{other}");
    }

    for hours in [0, 1] {
        wait(&mut core, hours * HOUR);
        assert_eq!(entity(&core, &id(MARKET)), None);
        assert_eq!(core.contents(&id(MARKET)).unwrap(), []);
        for found in [core.nearby(100.0), core.contents(&id(AUTHORED))] {
            let found = found.unwrap();
            assert!(!found.is_empty());
            assert!(found.iter().all(|entity| entity.id != id(MARKET)));
        }
        let take = core.command(Command::Take { item: id(MARKET) });
        assert_eq!(take, Err(CommandError::NoSuchItem(id(MARKET))));
    }
}

/// D2 and D4 of issue 32.
#[test]
fn a_tick_visits_every_market_and_names_those_that_it_changed_in_the_order_of_their_ids() {
    let at_rest = [1_000, 5_000, 10_000, 9, 9, 1_200, 300, 10_000];
    let grows = [1_000, 5_000, 10_000, 9, 8, 1_200, 300, 10_000];
    let of = |slot: &str, numbers| market_text(&format!("{AUTHORED}/{slot}"), numbers);
    // The records are in another order.
    let text = of("c", grows) + &of("b", at_rest) + &of("a", grows);
    let setting = demo_with(&text);
    let mut core = new_game(&setting, 7);
    wait(&mut core, HOUR);
    assert_eq!((core.macro_ticks(), core.market_visits()), (1, 3));
    // 1200 * 5000 / 1001 is 5994.0.
    let changed = ["a", "c"].map(|slot| ChangedMarket {
        id: id(&format!("{AUTHORED}/{slot}")),
        stock: 1_001,
        price: 5_994,
    });
    let kind = MacroFact::Markets(changed.to_vec());
    let fact = Fact::by_rule(1, GameTime(HOUR), "market", kind);
    assert_eq!(core.facts(), [by_player(0, 0, waited(HOUR)), fact]);
    let (loaded, _) = Core::load(setting.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(state(&loaded), state(&core));
}

/// P12 of issue 32.
#[test]
fn the_state_hash_covers_the_markets_that_a_tick_has_changed() {
    let after = |setting: &Setting, hours| game_from(setting, hours * HOUR).state_hash();
    // Until then a market is what its record gives.
    assert_eq!(after(&DEMO, 0), after(&QUIET, 0));
    assert_eq!(after(&AT_REST, 1), after(&QUIET, 1));

    let with = |id: &str, numbers| after(&demo_with(&market_text(id, numbers)), 1);
    let numbers = [4_000, 5_000, 10_000, 12, 15, 1_200, 700, 700];
    let hashes = [
        after(&QUIET, 1),
        with(MARKET, numbers),
        // Another stock with the same price, another price with the same stock, and another ID.
        with(MARKET, [4_000, 5_000, 10_000, 13, 15, 1_200, 700, 700]),
        with(MARKET, [4_000, 5_000, 10_000, 12, 15, 1_200, 701, 701]),
        with(&format!("{MARKET}-2"), numbers),
    ];
    assert_eq!(with(MARKET, numbers), hashes[1]);
    assert_eq!(BTreeSet::from(hashes).len(), 5);
}

/// The comment of 2026-12-24 16:15 on issue 32, point 2. The save is a real one: the core made it
/// at commit 7ffb94a, which had no market. `docs/adr/0010-macro-tick-and-market.md` says how.
#[test]
fn a_save_from_before_the_market_starts_it_from_its_record() {
    let save = include_bytes!("fixtures/saves/v1-market/before-the-market.jsonl");
    let (mut core, _) = Core::load(DEMO.clone(), save).unwrap_or_else(|e| panic!("{e}"));
    // Its waits cover six whole hours, and no tick ran in them.
    let time = core.time().0;
    assert_eq!(time, 6 * HOUR + 2_400);
    let (stock, price) = market(&core).unwrap();
    let record = DEMO.record(RecordType::Market, MARKET).unwrap();
    assert_eq!(record.get("stock"), Some(&Value::Integer(stock.into())));
    let facts = core.facts().to_vec();

    wait(&mut core, 7 * HOUR - time - 1);
    assert_eq!(market(&core), Some((stock, price)));
    wait(&mut core, 1);
    let next = expected(&DEMO, 1)[0];
    assert_ne!(next, (stock, price));
    assert_eq!(market(&core), Some(next));
    assert_eq!((core.macro_ticks(), core.market_visits()), (1, 1));
    // The last fact of the save was a wait, which is now longer.
    assert_eq!(core.facts().len(), facts.len() + 1);
    assert_eq!(core.facts()[..facts.len() - 1], facts[..facts.len() - 1]);
    let hour = ticked(facts.len() as u64, 7, next);
    assert_eq!(core.facts().last(), Some(&hour));

    let (again, _) = Core::load(DEMO.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(state(&again), state(&core));
    assert_eq!(market(&again), Some(next));
}

/// The ruling of 2026-12-24 16:48 on issue 32, with the save of the test above. The steps make
/// one wait with the old one, which reaches earlier hours that have no fact.
#[test]
fn a_game_from_before_the_market_can_be_stepped_over_an_hour() {
    let save = include_bytes!("fixtures/saves/v1-market/before-the-market.jsonl");
    let (mut core, _) = Core::load(DEMO.clone(), save).unwrap_or_else(|e| panic!("{e}"));
    let time = core.time().0;
    wait(&mut core, 7 * HOUR - time - 38);
    quiet_steps(&mut core, 2);
    let end = 7 * HOUR + 10;
    let first = core.facts()[2].clone();
    assert_eq!(first, by_player(2, 5 * HOUR, waited(2 * HOUR + 10)));
    let last = [
        by_player(3, end, moved(&core.player().position)),
        ticked(4, 7, expected(&DEMO, 1)[0]),
    ];
    assert_eq!(core.facts()[3..], last);

    let saved = core.save().unwrap();
    let (again, _) = Core::load(DEMO.clone(), &saved).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state(&again), state(&core));
    assert_eq!(market(&again), market(&core));
    assert_eq!(again.save().unwrap(), saved);
    // A new game of the demo would have ticked in the first wait.
    let error = replay(&DEMO, 7, core.facts()).err();
    assert_eq!(error, Some(ReplayError::Fact { seq: 1 }));
}

/// P4 of issue 32: the replay makes the facts of the rule itself, and says where the log has
/// another one.
#[test]
fn a_log_with_other_facts_of_a_rule_is_not_replayed() {
    let sequence = expected(&DEMO, 3);
    let start = new_game(&DEMO, 7).player().position.clone();
    let tick = |seq, hour: u64| ticked(seq, hour, sequence[hour as usize - 1]);
    let wait = by_player(0, 0, waited(3 * HOUR));
    let good = [wait.clone(), tick(1, 1), tick(2, 2), tick(3, 3)];
    // By a step, whose end is 10 units after the hour.
    let end = HOUR + 10;
    let stepped = [
        by_player(0, 0, waited(end)),
        by_player(1, end, moved(&start)),
        tick(2, 1),
        by_player(3, end, waited(1)),
    ];
    // The player waited, and went there.
    let waited_first = [
        by_player(0, 0, waited(end)),
        tick(1, 1),
        by_player(2, end, moved(&start)),
        by_player(3, end, waited(1)),
    ];
    // A step makes the first of these only if its end is less than a step after the hour. This
    // one is a good log all the same (ADR 0010, P4).
    let late = HOUR + 180_000;
    let long_ago = [
        by_player(0, 0, waited(late)),
        by_player(1, late, moved(&start)),
        tick(2, 1),
    ];
    for facts in [&good[..], &stepped, &waited_first, &long_ago] {
        let core = replay(&DEMO, 7, facts).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(core.facts(), facts);
    }

    let with = |facts: &[Fact; 4], seq: usize, fact| {
        let mut facts = facts.to_vec();
        facts[seq] = fact;
        facts
    };
    let (stock, price) = sequence[1];
    for (facts, seq) in [
        // One is missing: in the middle, at the end, and all of them.
        (vec![wait.clone(), tick(1, 1), tick(2, 3)], 2),
        (good[..3].to_vec(), 3),
        (good[..1].to_vec(), 1),
        (
            vec![
                stepped[0].clone(),
                stepped[1].clone(),
                by_player(2, end, waited(1)),
            ],
            1,
        ),
        (stepped[..2].to_vec(), 1),
        // One too many: at the end, twice, before any wait and in a wait that reaches no hour.
        ([&good[..], &[ticked(4, 4, (3_988, 1_504))]].concat(), 4),
        ([&good[..], &[tick(4, 3)]].concat(), 4),
        (vec![tick(0, 1)], 0),
        (vec![by_player(0, 0, waited(HOUR - 1)), tick(1, 1)], 1),
        // The hour has ticked. A short wait and a move do not bring it back.
        (
            vec![
                by_player(0, 0, waited(HOUR)),
                tick(1, 1),
                by_player(2, HOUR, waited(10)),
                by_player(3, end, moved(&start)),
                ticked(4, 1, sequence[1]),
            ],
            4,
        ),
        // Another stock, price, hour, number, market or rule.
        (with(&good, 2, ticked(2, 2, (stock + 1, price))), 2),
        (with(&good, 2, ticked(2, 2, (stock, price + 1))), 2),
        (with(&good, 2, ticked(2, 3, sequence[1])), 2),
        (with(&good, 2, tick(3, 2)), 2),
        (
            with(
                &good,
                1,
                Fact::by_rule(1, GameTime(HOUR), "market", MacroFact::Markets(vec![])),
            ),
            1,
        ),
        (
            with(&good, 1, {
                let FactKind::Macro(kind) = good[1].kind().clone() else {
                    panic!("{good:?}");
                };
                Fact::by_rule(1, GameTime(HOUR), "trade", kind)
            }),
            1,
        ),
        // Behind the move, though the wait reached a later hour.
        (
            vec![
                by_player(0, 0, waited(2 * HOUR)),
                by_player(1, 2 * HOUR, moved(&start)),
                tick(2, 1),
                tick(3, 2),
            ],
            1,
        ),
    ] {
        let error = replay(&DEMO, 7, &facts).err();
        assert_eq!(error, Some(ReplayError::Fact { seq }), "{facts:?}");
    }
}

/// What a player does around whole hours and with the items of the authored site.
#[derive(Clone, Debug)]
enum Around {
    Act(Act),
    /// Waits until a few steps before the next whole hour.
    ToTheHour(u64),
}

fn any_around() -> impl Strategy<Value = Around> {
    let slots = [
        "dropped-kit",
        "bunkhouse/flask",
        "bunkhouse/lamp",
        "crane-shed/spool",
    ];
    let item = prop::sample::select(slots.to_vec());
    let item = (item, any::<bool>()).prop_map(|(slot, takes)| {
        let item = id(&format!("{AUTHORED}/{slot}"));
        Act::Command(match takes {
            true => Command::Take { item },
            false => Command::Drop { item },
        })
    });
    let wait = (0..3 * HOUR).prop_map(|units| {
        let duration = GameTime(units);
        Act::Command(Command::Wait { duration })
    });
    prop_oneof![
        3 => item.prop_map(Around::Act),
        2 => wait.prop_map(Around::Act),
        3 => any_act().prop_map(Around::Act),
        3 => (0..20 * STEP).prop_map(Around::ToTheHour),
    ]
}

fn around(core: &mut Core, next: Around) {
    match next {
        Around::Act(next) => _ = act(core, next),
        Around::ToTheHour(before) => {
            let left = HOUR - core.time().0 % HOUR;
            wait(core, left.saturating_sub(before));
        }
    }
}

proptest! {
    /// P4 of issue 32: `replaying_the_log_gives_the_same_state` with a market.
    #[test]
    fn replaying_the_log_gives_the_same_market(
        seed: u64,
        acts in vec(any_around(), 0..=40),
        last in any_command(),
    ) {
        let mut core = new_game(&DEMO, seed);
        for next in acts.into_iter().chain([Around::Act(Act::Command(last))]) {
            around(&mut core, next);
        }
        let again = replay(&DEMO, seed, core.facts());
        let again = again.unwrap_or_else(|error| panic!("{error}"));
        prop_assert_eq!(state(&again), state(&core));
        prop_assert_eq!(again.player(), core.player());
        prop_assert_eq!(market(&again), market(&core));
        prop_assert_eq!(again.macro_ticks(), core.macro_ticks());
        prop_assert_eq!(core.macro_ticks(), core.time().0 / HOUR);

        // "Round trip" of `docs/verification.md`.
        let saved = core.save().unwrap();
        let (loaded, _) = Core::load(DEMO.clone(), &saved).unwrap();
        prop_assert_eq!(state(&loaded), state(&core));
        prop_assert_eq!(market(&loaded), market(&core));
        prop_assert_eq!(loaded.save().unwrap(), saved);
    }

    /// P3 of issue 32: a commit falls anywhere between steps, and the log is the same.
    #[test]
    fn commits_around_a_whole_hour_give_one_log(
        seed: u64,
        before in 1..20 * STEP,
        parts in vec((0..20u64, any::<bool>()), 0..=6),
    ) {
        let play = |commits: bool| {
            let mut core = new_game(&DEMO, seed);
            wait(&mut core, HOUR - before);
            core.set_move_input([0.0, 1.0], 1.0);
            core.jump();
            for (steps, saves) in &parts {
                for _ in 0..*steps {
                    core.step().unwrap();
                }
                if commits && *saves {
                    let (loaded, _) = Core::load(DEMO.clone(), &core.save().unwrap()).unwrap();
                    assert_eq!(queries(&loaded), queries(&core));
                    assert_eq!(market(&loaded), market(&core));
                } else if commits {
                    assert!(core.command(refused()).is_err());
                }
            }
            // The last steps are logged in both.
            assert!(core.command(refused()).is_err());
            core
        };
        let (with, without) = (play(true), play(false));
        prop_assert_eq!(state(&with), state(&without));
        prop_assert_eq!(market(&with), market(&without));
    }
}

// -- residents (docs/adr/0009-lazy-resident-schedules.md) --------------------------------

const PEBBLE: &str = "auth:/rim/lode/pebble";
/// It has no rotation in any setting here.
const PEBBLE_2: &str = "auth:/rim/lode/pebble-2";

/// A generated settlement of a body, and who lives there.
struct Settlement {
    body: PathId,
    site: Site,
    buildings: Vec<Building>,
    residents: Vec<Resident>,
}

/// The generated settlements of a region.
fn settlements_of(setting: &Setting, seed: u64, body: &PathId, region: Region) -> Vec<Settlement> {
    let set = GeneratorSet::standard();
    let sites = setting.sites(&set, seed, body, region).unwrap().unwrap();
    let generated = |s: &Site| s.id.layer() == Layer::Gen && s.kind == SiteKind::Settlement;
    let settle = |site: Site| {
        let buildings = generated_buildings(setting, seed, &site.id, site.kind);
        let residents = generated_residents(setting, seed, &site.id, &buildings);
        assert_eq!(residents.len(), 12);
        Settlement {
            body: body.clone(),
            site,
            buildings,
            residents,
        }
    };
    sites.into_iter().filter(generated).map(settle).collect()
}

/// The generated settlements of a body, in the order of the regions.
fn settlements(setting: &Setting, seed: u64, body: &str) -> impl Iterator<Item = Settlement> {
    let body = id(body);
    let grid = setting.body(body.as_str()).unwrap().region_grid.get();
    let regions = (0..6).flat_map(move |face| {
        let row = move |i| (0..grid).map(move |j| Region { face, i, j });
        (0..grid).flat_map(row)
    });
    regions.flat_map(move |region| settlements_of(setting, seed, &body, region))
}

fn settlement(setting: &Setting, seed: u64, body: &str) -> Settlement {
    settlements(setting, seed, body).next().unwrap()
}

/// A new game of seed 7 at a game time, which can be later than one wait leads to.
fn game_from(setting: &Setting, time: u64) -> Core {
    let mut core = new_game(setting, 7);
    while core.time().0 < time {
        let left = time - core.time().0;
        wait(&mut core, left.min(MOST_WAIT.0));
    }
    core
}

fn resident_kind(entity: &Entity) -> bool {
    entity.kind == EntityKind::Resident
}

/// The records of the small moon, with more fields for the first body and for the second.
fn small_with(first: &str, second: &str) -> String {
    const GRID: &str = "region_grid = 5\n";
    let parts: Vec<_> = SMALL.split(GRID).collect();
    let [start, middle, end] = parts[..] else {
        panic!("two bodies");
    };
    format!("{start}{GRID}{first}\n{middle}{GRID}{second}\n{end}")
}

const ROTATION: &str = "rotation_period = 50_000.0\naxial_tilt = 0.4";

/// The way round a body, in about as many seconds as the demo's planet takes.
fn orbit(parent: &str) -> String {
    format!(
        "parent = '{parent}'
        orbit.semi_major_axis = 9.4e10
        orbit.eccentricity = 0.04
        orbit.inclination = 0.03
        orbit.ascending_node = 1.9
        orbit.argument_of_periapsis = 0.7
        orbit.mean_anomaly_at_epoch = 2.6"
    )
}

/// The two small moons go round a star, and the first one turns once in `period` seconds. The
/// ground is flat, and there is nothing in the buildings.
fn round_a_star(period: f64) -> String {
    let orbit = orbit("auth:/rim/lode/star");
    let first = format!("{orbit}\nrotation_period = {period:e}\naxial_tilt = 0.4");
    let more = "
[[body]]
id = 'auth:/rim/lode/star'
name = 'Star'
kind = 'star'
radius = 1.0e8
gm = 9.1e19
[[generator_params]]
id = 'site'
params.container_chance = 0.0
params.item_chance = 0.0
";
    small_with(&first, &orbit).replace("amplitude = 200.0", "amplitude = 0.0") + more
}

/// S2, S3 and S4 of #31, with the hours of the standard day.
#[test]
fn a_resident_is_at_home_at_work_or_on_the_straight_way() {
    let setting = &MOON.0;
    let Settlement {
        body,
        site,
        buildings,
        residents,
    } = settlement(setting, 7, PEBBLE);
    let terrain = terrain(setting, 7, &body);
    for resident in &residents {
        let (home, work) = home_and_work(&buildings, resident);
        // They walk 4 m in 24 game seconds.
        let way = way(home, work);
        let second = GameTime::SECOND.0;
        let walk = (way * 6.0) as u64 * second;
        let start = u64::from(resident.shift_start) * HOUR;
        let end = start + u64::from(resident.shift_length) * HOUR;
        let part = |metres: f64| Some(metres / way);
        // The time, what they are in, and how far on the way they are if they are on it.
        for (time, parent, on_way) in [
            (0, &resident.home, None),
            (start, &resident.home, None),
            (start + 60 * second, &site.id, part(10.0)),
            (start + walk - 6 * second, &site.id, None),
            (start + walk + second, &resident.work, None),
            (end - walk - second, &resident.work, None),
            (end - 60 * second, &site.id, part(10.0)),
            (end, &resident.home, None),
            (24 * HOUR - 1, &resident.home, None),
            (24 * HOUR + start + 30 * second, &site.id, part(5.0)),
        ] {
            let core = game_from(setting, time);
            let found = entity(&core, &resident.id).unwrap();
            assert_eq!(
                (&found.kind, &found.parent),
                (&EntityKind::Resident, parent),
                "{} at {time}",
                resident.id
            );
            if *parent != site.id {
                let building = entity(&core, parent).unwrap();
                assert_eq!(found.position, building.position);
            }
            if let Some(part) = on_way {
                let place = between(home, work, part);
                let position = placed(setting, &terrain, &body, &site, place);
                assert_entity(&found, &resident.id, &EntityKind::Resident, &position);
            }
            // The one that they are in has them, and no other.
            for id in [&site.id, &resident.home, &resident.work] {
                let inside = core.contents(id).unwrap();
                assert_eq!(inside.contains(&found), id == parent, "{id} at {time}");
            }
        }
    }
}

/// S1 of #31: how high the star is at a place, worked out without a longitude.
fn height_of_the_star(setting: &Setting, body: &PathId, up: [f64; 3], seconds: f64) -> f64 {
    let time = GameTime((seconds * 60.0) as u64);
    let axes = sky::orientation(setting, body, time).unwrap();
    let from_star = sky::position(setting, body, time).unwrap().position;
    let up = [0, 1, 2].map(|k| (0..3).map(|axis| up[axis] * axes[axis][k]).sum::<f64>());
    -(0..3).map(|k| up[k] * unit(from_star)[k]).sum::<f64>()
}

/// The first time after `from` at which the star is highest, both in seconds.
fn next_noon(setting: &Setting, body: &PathId, up: [f64; 3], from: f64, period: f64) -> f64 {
    let height = |seconds| height_of_the_star(setting, body, up, seconds);
    let step = period / 100.0;
    let mut middle = from + step;
    while !(height(middle) > height(middle - step) && height(middle) >= height(middle + step)) {
        middle += step;
    }
    let (mut low, mut high) = (middle - step, middle + step);
    while high - low > 1.0 {
        let third = (high - low) / 3.0;
        if height(low + third) < height(high - third) {
            low += third;
        } else {
            high -= third;
        }
    }
    (low + high) / 2.0
}

/// S1 of #31: also after half a year and a whole one, when the same place looks away from the
/// star and to it again at the same angle to the stars.
#[test]
fn a_shift_is_at_the_same_height_of_the_star_all_year() {
    // How far off a shift can be, in seconds: the days of one year are not all as long.
    for (body, period, off) in [(PLANET, 97_000.0, 120.0), (OTHER, 610_000.0, 900.0)] {
        let Settlement {
            body,
            site,
            residents,
            ..
        } = settlement(&QUIET, 7, body);
        let year = 1.9e7;
        for from in [0.0, 0.25 * year, 0.5 * year, year] {
            let noon = |from| next_noon(&QUIET, &body, site.direction, from, period);
            let before = noon(from + period);
            let noon = noon(before + period / 2.0);
            let hour = (noon - before) / 24.0;
            for resident in &residents {
                let start = noon + (f64::from(resident.shift_start) - 12.0) * hour;
                let end = start + f64::from(resident.shift_length) * hour;
                for (time, at_home) in [
                    (start - off, true),
                    (start + off, false),
                    (end - off, false),
                    (end + off, true),
                ] {
                    let core = game_from(&QUIET, (time * 60.0) as u64);
                    let parent = entity(&core, &resident.id).unwrap().parent;
                    let id = &resident.id;
                    assert_eq!(parent == resident.home, at_home, "{id} {from} {time}");
                }
            }
        }
    }
}

/// S1 of #31: where the star gives no hour, the day is the standard one on the whole body.
#[test]
fn without_a_day_of_its_own_a_body_has_the_standard_day() {
    let round_first = format!("{}\n", orbit(PEBBLE));
    let round_second = format!("{}\n{ROTATION}", orbit(PEBBLE_2));
    let star = "auth:/rim/lode/star";
    let star_record =
        format!("[[body]]\nid = '{star}'\nname = 'Star'\nkind = 'star'\nradius = 1.0e8\n");
    for (name, records, body) in [
        // No rotation.
        ("no-turn", round_a_star(50_000.0), PEBBLE_2),
        // Two bodies without a parent.
        ("no-origin", small_with(ROTATION, ""), PEBBLE),
        // The body that the other one goes round.
        (
            "origin",
            small_with(&format!("{ROTATION}\ngm = 9.1e19"), &round_first),
            PEBBLE,
        ),
        // A parent, and no orbit.
        (
            "no-orbit",
            small_with(&format!("{ROTATION}\nparent = '{PEBBLE_2}'"), ""),
            PEBBLE,
        ),
        // An orbit round a body that has a parent and no orbit.
        (
            "no-orbit-of-the-parent",
            small_with(&round_second, &format!("gm = 9.1e19\nparent = '{star}'")) + &star_record,
            PEBBLE,
        ),
    ] {
        let setting = setting_of(name, &records);
        let all: Vec<_> = settlements(&setting, 7, body).collect();
        assert!(all.len() > 50);
        for hour in [0, 6, 9, 12, 15, 18, 21] {
            let mut core = game_from(&setting, (3 * 24 + hour) * HOUR);
            teleport(&mut core, &at(body, [0.0, 0.0, 1_500.0]));
            let near = core.nearby(10_000.0).unwrap();
            let near = near.into_iter().filter(resident_kind);
            let near: BTreeMap<_, _> = near.map(|found| (found.id, found.parent)).collect();
            assert_eq!(near.len(), all.len() * 12);
            for resident in all.iter().flat_map(|settlement| &settlement.residents) {
                let start = u64::from(resident.shift_start);
                let end = start + u64::from(resident.shift_length);
                let works = start < hour && hour < end;
                let parent = if works {
                    &resident.work
                } else {
                    &resident.home
                };
                assert_eq!(&near[&resident.id], parent, "{name}: {hour}");
            }
        }
    }
}

/// S2 of #31: a day that is too short for the way needs no case of its own.
#[test]
fn a_resident_whose_day_is_too_short_for_the_way_turns_back_halfway() {
    // An hour of 40 seconds, so a shift of 400 at most.
    let setting = setting_of("short-day", &round_a_star(960.0));
    let Settlement {
        body,
        site,
        buildings,
        residents,
    } = settlement(&setting, 7, PEBBLE);
    let terrain = terrain(&setting, 7, &body);
    let half = |resident: &&Resident| {
        let (home, work) = home_and_work(&buildings, resident);
        way(home, work) > f64::from(resident.shift_length) * 40.0 / 2.0 / 6.0
    };
    let short: Vec<_> = residents.iter().filter(half).collect();
    assert!(!short.is_empty());
    let mut core = new_game(&setting, 7);
    let (mut out, mut at_home) = (0, 0);
    for _ in 0..200 {
        wait(&mut core, 10 * GameTime::SECOND.0);
        let hour = local_hour(&setting, &body, site.direction, core.time());
        for resident in &short {
            let found = entity(&core, &resident.id).unwrap();
            let (parent, place) = scheduled(&site.id, &buildings, resident, hour);
            assert_eq!(found.parent, parent);
            assert_ne!(found.parent, resident.work);
            let position = placed(&setting, &terrain, &body, &site, place);
            assert_entity(&found, &resident.id, &EntityKind::Resident, &position);
            if parent == site.id {
                out += 1;
            } else {
                at_home += 1;
            }
        }
    }
    assert!(out > 50 && at_home > 50, "{out} {at_home}");
}

/// S3 and S4 of #31: the time is that of the live game, and a resident is as fast as the
/// player.
#[test]
fn a_resident_walks_beside_the_player_in_live_steps() {
    let flat = small_with("gm = 1.0e6", "").replace("amplitude = 200.0", "amplitude = 0.0");
    let setting = setting_of("beside", &flat);
    let Settlement { residents, .. } = settlement(&setting, 7, PEBBLE);
    let resident = &residents[0];
    let mut core = game_from(&setting, u64::from(resident.shift_start) * HOUR);
    let start = entity(&core, &resident.id).unwrap();
    teleport(&mut core, &start.position);
    let facts = core.facts().to_vec();
    core.set_move_input([0.0, 1.0], 0.0);
    for steps in [50, 100] {
        quiet_steps(&mut core, steps);
        let walked = distance(
            core.player().position.coordinates,
            start.position.coordinates,
        );
        let found = entity(&core, &resident.id).unwrap();
        let by_id = distance(found.position.coordinates, start.position.coordinates);
        assert!(walked > 1.0 && (by_id - walked).abs() < 0.01, "{by_id}");
        assert!(core.nearby(20.0).unwrap().contains(&found));
        assert!(core.contents(&found.parent).unwrap().contains(&found));
    }
    assert_eq!(core.facts(), facts);
}

type Keeps = fn(&Building) -> bool;

/// The `site` generator, which counts its runs and leaves out some buildings.
struct Sites {
    runs: Rc<Cell<usize>>,
    keeps: Keeps,
}

impl Generator for Sites {
    fn name(&self) -> &'static str {
        "site"
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        self.runs.set(self.runs.get() + 1);
        let made = GeneratorSet::standard().generate(world_seed, parent, params)?;
        let Content::Site(mut buildings) = made else {
            panic!("{made:?}");
        };
        buildings.retain(self.keeps);
        Ok(Content::Site(buildings))
    }
}

/// The game with this in place of its `site` generator, and how often that has run.
fn with_sites(core: &Core, keeps: Keeps) -> (Core, Rc<Cell<usize>>) {
    let runs = Rc::new(Cell::new(0));
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(Sites {
        runs: Rc::clone(&runs),
        keeps,
    }));
    let loaded = Core::load_with(core.setting().clone(), set, &core.save().unwrap());
    (loaded.unwrap_or_else(|e| panic!("{e}")).0, runs)
}

/// S5 of #31.
#[test]
fn only_a_generated_settlement_with_homes_and_work_has_residents() {
    let live_in = |core: &Core, site: &PathId| {
        let one = entity(core, &id(&format!("gen:/{}/resident-1", site.path())));
        let inside = core.contents(site).unwrap();
        let near = core.nearby(100.0).unwrap();
        let some = one.into_iter().chain(inside).chain(near);
        some.filter(resident_kind).count() > 0
    };
    // The authored site has a house, a workshop and a store.
    for hour in [0, 6, 12, 18] {
        assert!(!live_in(&game_from(&DEMO, hour * HOUR), &id(AUTHORED)));
    }
    let Settlement { site, .. } = settlement(&DEMO, 7, PLANET);
    let mut core = new_game(&DEMO, 7);
    let there = entity(&core, &site.id).unwrap().position;
    teleport(&mut core, &there);
    let house = |b: &Building| b.kind == BuildingKind::House;
    let keeps: [(Keeps, _); 3] = [
        (|_| true, true),
        (house, false),
        (|b| b.kind != BuildingKind::House, false),
    ];
    for (keeps, lives) in keeps {
        let (core, _) = with_sites(&core, keeps);
        assert_eq!(live_in(&core, &site.id), lives);
    }
}

type Makes = fn(u64, &PathId, &Params) -> Result<Content, GenerateError>;

/// A generator with the name of a standard one, which makes something else.
struct Other {
    name: &'static str,
    makes: Makes,
}

impl Generator for Other {
    fn name(&self) -> &'static str {
        self.name
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        (self.makes)(world_seed, parent, params)
    }
}

/// The game with this in place of its generator with this name.
fn with_other(core: &Core, name: &'static str, makes: Makes) -> Core {
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(Other { name, makes }));
    let loaded = Core::load_with(core.setting().clone(), set, &core.save().unwrap());
    loaded.unwrap_or_else(|e| panic!("{e}")).0
}

/// The residents of a site as `contents` of it and of its buildings has them, and as `nearby`
/// has them for a player who is there. Both are in the order of the IDs.
fn residents_of(core: &Core, site: &PathId) -> [Vec<Entity>; 2] {
    let of_site = core.contents(site).unwrap();
    let building = |e: &&Entity| matches!(e.kind, EntityKind::Building(_));
    let buildings = of_site.iter().filter(building);
    let inside = buildings.flat_map(|b| core.contents(&b.id).unwrap());
    let mut inside: Vec<_> = inside.chain(of_site.iter().cloned()).collect();
    inside.sort_by(|a, b| a.id.cmp(&b.id));
    let prefix = format!("{site}/");
    let ours = |e: &Entity| resident_kind(e) && e.id.as_str().starts_with(&prefix);
    let near = core.nearby(200.0).unwrap();
    [inside, near].map(|found| found.into_iter().filter(ours).collect())
}

/// `docs/adr/0009-lazy-resident-schedules.md`, Decisions, the last point.
#[test]
fn a_resident_whose_home_or_work_is_not_there_is_left_out() {
    let setting = &MOON.0;
    let Settlement {
        site, residents, ..
    } = settlement(setting, 7, PEBBLE);
    // A minute after one of the other ten has left home.
    let start = u64::from(residents[2].shift_start) * HOUR;
    let mut core = game_from(setting, start + 60 * GameTime::SECOND.0);
    let there = entity(&core, &site.id).unwrap().position;
    teleport(&mut core, &there);
    let [mut expected, near] = residents_of(&core, &site.id);
    assert_eq!((expected.len(), &near), (12, &expected));
    assert!(expected.iter().any(|e| e.parent == site.id));

    let core = with_other(&core, "resident", |seed, site, params| {
        let made = GeneratorSet::standard().generate(seed, site, params)?;
        let Content::Resident(mut residents) = made else {
            panic!("{made:?}");
        };
        residents[0].home = site.child("house-99")?;
        residents[1].work = site.child("workshop-99")?;
        Ok(Content::Resident(residents))
    });
    let gone = [&residents[0].id, &residents[1].id];
    expected.retain(|e| !gone.contains(&&e.id));
    assert_eq!(expected.len(), 10);
    assert_eq!(residents_of(&core, &site.id), [&expected[..]; 2]);
    for found in expected {
        assert_eq!(core.entity(&found.id), Ok(Some(found)));
    }
    for id in gone {
        assert_eq!(core.entity(id), Ok(None));
    }
    for slot in ["house-99", "workshop-99"] {
        assert_eq!(core.contents(&site.id.child(slot).unwrap()), Ok(vec![]));
    }
}

/// A kill copies what the generator gave of a resident into the save (ADR 0006, D3), and a load
/// refuses what none can have: so none such is there to be killed.
#[test]
fn a_resident_with_what_no_resident_can_have_is_left_out() {
    let setting = &MOON.0;
    let Settlement { site, .. } = settlement(setting, 7, PEBBLE);
    let mut core = new_game(setting, 7);
    let there = entity(&core, &site.id).unwrap().position;
    teleport(&mut core, &there);
    let [expected, _] = residents_of(&core, &site.id);
    assert_eq!(expected.len(), 12);

    let core = with_other(&core, "resident", |seed, site, params| {
        let made = GeneratorSet::standard().generate(seed, site, params)?;
        let Content::Resident(mut residents) = made else {
            panic!("{made:?}");
        };
        residents[0].shift_start = 24;
        residents[0].shift_length = 0;
        residents[1].shift_length = 25 - residents[1].shift_start;
        // An ID that is not directly in the site.
        residents[2].id = residents[2].id.child("again")?;
        Ok(Content::Resident(residents))
    });
    let [inside, near] = residents_of(&core, &site.id);
    assert_eq!((inside.len(), &near), (9, &inside));
    assert!(
        inside
            .iter()
            .all(|one| expected.iter().any(|e| e.id == one.id))
    );
}

/// R5 of issue 250.
#[test]
fn the_use_of_an_anomaly_where_a_generator_fails_is_refused() {
    fn no_id() -> GenerateError {
        "".parse::<PathId>().unwrap_err().into()
    }
    let mut core = new_game(&DEMO, 7);
    let anomaly = id("auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly");
    let there = entity(&core, &anomaly).unwrap().position;
    teleport(&mut core, &there);
    let mut broken = with_other(&core, "region", |_, _, _| Err(no_id()));
    let before = (broken.player().clone(), broken.facts().to_vec());
    let error = CommandError::Lookup(LookupError::Generate(no_id()));
    assert_eq!(broken.command(Command::UseAnomaly), Err(error));
    assert_eq!((broken.player().clone(), broken.facts().to_vec()), before);
    // With the standard one it works from there.
    assert!(core.command(Command::UseAnomaly).is_ok());
}

/// S5 of #31, for a site with the buildings of a settlement that is none.
#[test]
fn homes_and_work_alone_give_a_site_no_residents() {
    let setting = &MOON.0;
    let mut core = new_game(setting, 7);
    let regions = (0..25).map(|k| Region {
        face: 0,
        i: k / 5,
        j: k % 5,
    });
    let sites = regions.flat_map(|r| generated_sites(setting, 7, &id(PEBBLE), r));
    let sites: Vec<_> = sites.collect();
    for kind in [SiteKind::Ruin, SiteKind::Cave, SiteKind::Wild] {
        let site = &sites.iter().find(|s| s.kind == kind).unwrap().id;
        let there = entity(&core, site).unwrap().position;
        teleport(&mut core, &there);
        let core = with_other(&core, "site", |seed, site, params| {
            let Params::Site { params, .. } = params else {
                panic!("{params:?}");
            };
            let params = Params::Site {
                kind: SiteKind::Settlement,
                params: params.clone(),
            };
            GeneratorSet::standard().generate(seed, site, &params)
        });
        let found = entity(&core, site).unwrap();
        assert_eq!(found.kind, EntityKind::Site(kind));
        let inside = core.contents(site).unwrap();
        for kind in [
            BuildingKind::House,
            BuildingKind::Workshop,
            BuildingKind::Store,
        ] {
            assert!(inside.iter().any(|e| e.kind == EntityKind::Building(kind)));
        }

        for k in 1..=12 {
            let resident = site.child(&format!("resident-{k}")).unwrap();
            assert_eq!(entity(&core, &resident), None);
        }
        assert_eq!(residents_of(&core, site), [[], []], "{kind:?}");
    }
}

/// S7 of #31.
#[test]
fn a_query_makes_the_buildings_of_a_site_once() {
    let setting = &MOON.0;
    let (core, runs) = with_sites(&new_game(setting, 7), |_| true);
    let Settlement {
        site, residents, ..
    } = settlement(setting, 7, PEBBLE);
    let count = |ask: &dyn Fn()| {
        let before = runs.get();
        ask();
        runs.get() - before
    };
    let resident = &residents[0];
    for id in [&site.id, &resident.id, &resident.home, &resident.work] {
        assert_eq!(count(&|| _ = core.entity(id).unwrap()), 1, "{id}");
        assert_eq!(count(&|| _ = core.contents(id).unwrap()), 1, "{id}");
    }
    let mut near = Vec::new();
    let before = runs.get();
    near.extend(core.nearby(10_000.0).unwrap());
    let first = runs.get() - before;
    let generated =
        |e: &&Entity| matches!(e.kind, EntityKind::Site(_)) && e.id.layer() == Layer::Gen;
    let sites = near.iter().filter(generated).count();
    assert!(sites > 400 && near.iter().any(resident_kind));
    // The first such query also makes them once for each port of the body: a generated line follows
    // from the number of buildings of its two ports (ADR 0021, D21), also for a port that the query
    // lists. The core keeps the lines, so the next one does not (D23).
    let ports = core.ports(&id(PEBBLE)).unwrap().len();
    assert!(ports > 1);
    assert_eq!(first, sites + ports);
    assert_eq!(count(&|| _ = core.nearby(10_000.0).unwrap()), sites);
}

/// S6 of #31. The save is one that no game writes.
#[test]
fn nothing_is_dropped_in_a_resident() {
    let setting = &MOON.0;
    let Settlement {
        site,
        buildings,
        residents,
        ..
    } = settlement(setting, 7, PEBBLE);
    let resident = &residents[0];
    let mut core = game_from(setting, u64::from(resident.shift_start) * HOUR);
    let item = buildings.iter().find_map(|b| b.items.first()).unwrap();
    let there = entity(&core, &item.id).unwrap().position;
    teleport(&mut core, &there);
    let item = item.id.clone();
    core.command(Command::Take { item: item.clone() }).unwrap();

    // At home, and on the way.
    let mut parents = Vec::new();
    for _ in 0..2 {
        let there = entity(&core, &resident.id).unwrap().position;
        teleport(&mut core, &there);
        core.command(Command::Drop { item: item.clone() }).unwrap();
        parents.push(entity(&core, &item).unwrap().parent);
        core.command(Command::Take { item: item.clone() }).unwrap();
        wait(&mut core, 60 * GameTime::SECOND.0);
    }
    assert_eq!(parents[0], resident.home);
    let in_site = |id: &PathId| *id == site.id || buildings.iter().any(|b| b.id == *id);
    assert!(in_site(&parents[1]), "{}", parents[1]);

    core.command(Command::Drop { item: item.clone() }).unwrap();
    let parent = entity(&core, &item).unwrap().parent;
    let [old, new] = [&parent, &resident.id].map(|id| format!(r#""parent":"{id}""#));
    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let loaded = Core::load(setting.clone(), save.replace(&old, &new).as_bytes());
    let (loaded, report) = loaded.unwrap_or_else(|e| panic!("{e}"));
    let difference = Difference::ItemParent {
        item: item.clone(),
        saved: resident.id.clone(),
        here: Some(site.id.clone()),
    };
    assert_eq!(report.differences, [difference]);
    let found = entity(&loaded, &item).unwrap();
    assert_eq!(found.parent, site.id);
    assert!(loaded.contents(&site.id).unwrap().contains(&found));
    assert_eq!(loaded.contents(&resident.id).unwrap(), []);
}

/// S9 of #31.
#[test]
fn a_resident_is_no_item() {
    let Settlement { residents, .. } = settlement(&DEMO, 7, PLANET);
    let mut core = new_game(&DEMO, 7);
    for resident in residents {
        let (id, home) = (resident.id, resident.home);
        let there = entity(&core, &id).unwrap().position;
        teleport(&mut core, &there);
        let before = state(&core);
        for item in [id, home] {
            let take = core.command(Command::Take { item: item.clone() });
            assert_eq!(take, Err(CommandError::NoSuchItem(item.clone())));
            let drop = core.command(Command::Drop { item: item.clone() });
            assert_eq!(drop, Err(CommandError::NotCarried(item)));
        }
        assert_eq!(state(&core), before);
    }
}

/// S8 of #31: what is counted, and that the count is of one game and is not stored.
#[test]
fn a_game_counts_the_schedules_that_it_evaluates() {
    let planet = id(PLANET);
    let of = |seed| settlements_of(&DEMO, seed, &planet, FAR);
    // Its region has no other settlement, whose residents would be counted too.
    let seed = seed_with(|seed| of(seed).len() == 1);
    let Settlement {
        site, residents, ..
    } = of(seed).pop().unwrap();
    let mut core = new_game(&DEMO, seed);
    assert_eq!(core.schedule_evaluations(), 0);
    let first = &residents[0];
    let there = entity(&core, &first.id).unwrap().position;
    assert_eq!(core.schedule_evaluations(), 1);

    // Nothing but a query evaluates one.
    teleport(&mut core, &there);
    wait(&mut core, 30 * GameTime::DAY.0);
    quiet_steps(&mut core, 100);
    core.save().unwrap();
    core.state_hash();
    assert_eq!(core.schedule_evaluations(), 1);

    let mut expected = 1;
    core.nearby(100.0).unwrap();
    expected += 12;
    assert_eq!(core.schedule_evaluations(), expected);
    let lives_or_works = |id: &PathId| {
        let here = |r: &&Resident| [&r.home, &r.work].contains(&id);
        residents.iter().filter(here).count() as u64
    };
    for (id, evaluated) in [
        (&site.id, 12),
        (&first.home, lives_or_works(&first.home)),
        (&first.work, lives_or_works(&first.work)),
        (&first.id, 0),
    ] {
        core.contents(id).unwrap();
        expected += evaluated;
        assert_eq!(core.schedule_evaluations(), expected, "{id}");
    }
    entity(&core, &first.home);
    assert_eq!(core.schedule_evaluations(), expected);

    let (loaded, _) = Core::load(DEMO.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(loaded.schedule_evaluations(), 0);
}

/// A3 of issue 31.
#[test]
fn asking_for_residents_leaves_nothing_in_a_save() {
    let Settlement { residents, .. } = settlement(&DEMO, 7, PLANET);
    let mut core = new_game(&DEMO, 7);
    let mut seen = BTreeSet::new();
    for _ in 0..10 {
        let there = entity(&core, &residents[0].home).unwrap().position;
        teleport(&mut core, &there);
        wait(&mut core, 7 * HOUR);
        quiet_steps(&mut core, 1);
        let read = |core: &Core| (core.save().unwrap(), state(core));
        let before = read(&core);
        for found in core
            .nearby(200.0)
            .unwrap()
            .iter()
            .filter(|e| resident_kind(e))
        {
            assert_eq!(entity(&core, &found.id).as_ref(), Some(found));
            assert!(core.contents(&found.parent).unwrap().contains(found));
            seen.insert((found.id.clone(), found.parent.clone()));
        }
        assert_eq!(read(&core), before);
        let save = String::from_utf8(before.0).unwrap();
        assert!(!save.contains("/resident-"), "{save}");
    }
    // Each was asked for in two places at least, at home and at work.
    assert!(seen.len() >= 24, "{}", seen.len());
}

/// A resident of the reference, who walks step by step.
#[derive(Clone, Copy, Default)]
struct Walker {
    /// In metres.
    from_home: f64,
    /// They have turned back in this shift.
    back: bool,
    /// A game can start in the middle of a shift, where the reference is at home. So they are
    /// compared from the first time on that they are at home and not in a shift.
    counts: bool,
}

proptest! {
    /// "Lazy equals stepped" of `docs/verification.md`: against residents who walk minute by
    /// minute from the start of the game, for a standard day. The body turns, or it does not.
    #[test]
    fn a_resident_is_where_walking_step_by_step_brings_them(
        seed: u64,
        turns: bool,
        period in 30_000.0..60_000.0,
        one in 0..12usize,
    ) {
        walk_step_by_step("stepped", seed, turns, period, one)?;
    }
}

/// One case of `a_resident_is_where_walking_step_by_step_brings_them`. `name` is for
/// [`setting_of`].
fn walk_step_by_step(
    name: &str,
    seed: u64,
    turns: bool,
    period: f64,
    one: usize,
) -> Result<(), TestCaseError> {
    /// In game seconds, and the metres that a resident walks in it.
    const STEP: f64 = 60.0;
    const STRIDE: f64 = STEP * 4.0 / 24.0;
    // Few sites, because a query makes all those of a region.
    let mut records = round_a_star(period);
    for (chance, few) in [
        ("settlement = 0.2", "settlement = 0.04"),
        ("ruin = 0.4", "ruin = 0.0"),
        ("cave = 0.3", "cave = 0.0"),
        ("wild = 0.1", "wild = 0.0"),
    ] {
        records = records.replace(chance, few);
    }
    let setting = setting_of(name, &records);
    let there = settlement(&setting, seed, if turns { PEBBLE } else { PEBBLE_2 });
    let Settlement {
        body,
        site,
        buildings,
        residents,
    } = &there;
    let terrain = terrain(&setting, seed, body);
    let mut core = new_game(&setting, seed);
    teleport(&mut core, &placed(&setting, &terrain, body, site, [0.0; 2]));

    let mut walkers = [Walker::default(); 12];
    let mut compared = [0; 3];
    for step in 0..1_440 {
        let (hour, seconds) = local_hour(&setting, body, site.direction, core.time());
        wait(&mut core, STEP as u64 * GameTime::SECOND.0);
        let mut places = Vec::new();
        for (resident, walker) in residents.iter().zip(&mut walkers) {
            let (home, work) = home_and_work(buildings, resident);
            let way = way(home, work);
            let start = f64::from(resident.shift_start);
            let left = (start + f64::from(resident.shift_length) - hour) * seconds;
            let shift = hour >= start && left > 0.0;
            // To work, as long as the time left is more than the way back takes.
            walker.back = shift && (walker.back || left <= walker.from_home / STRIDE * STEP);
            walker.from_home = if shift && !walker.back {
                way.min(walker.from_home + STRIDE)
            } else {
                (walker.from_home - STRIDE).max(0.0)
            };
            walker.counts |= !shift && walker.from_home == 0.0;
            places.push((
                walker.from_home / way,
                between(home, work, walker.from_home / way),
            ));
        }
        // At every step of the way of one resident, by the walker or by the schedule, and else
        // every two hours. The walker goes by the hour at the start of a step, and the core is
        // asked at its end: on a way of less than two strides the core can have them arrived at
        // the one step where the walker is between. The schedule, asked at the end too, has them
        // on the way at some step of each walk of more than a stride, and the `site` generator
        // keeps two buildings a stride apart or more.
        let walks = walkers[one].counts && 0.0 < places[one].0 && places[one].0 < 1.0;
        let now = local_hour(&setting, body, site.direction, core.time());
        let on_way = scheduled(&site.id, buildings, &residents[one], now).0 == site.id;
        if !walks && !on_way && step % 120 > 0 {
            continue;
        }
        let near = core.nearby(100.0).unwrap();
        let near: BTreeMap<_, _> = near.iter().map(|found| (&found.id, found)).collect();
        for (k, resident) in residents
            .iter()
            .enumerate()
            .filter(|(k, _)| walkers[*k].counts)
        {
            let expected = placed(&setting, &terrain, body, site, places[k].1);
            let found = near[&resident.id];
            let off = distance(found.position.coordinates, expected.coordinates);
            prop_assert!(off <= STRIDE, "{} at {hour}: {off} m", resident.id);
            let parents = [&resident.home, &resident.work, &site.id];
            let parent = parents.iter().position(|id| **id == found.parent);
            compared[parent.unwrap()] += 1;
        }
    }
    // At home, at work and on the way.
    prop_assert!(compared.iter().all(|n| *n > 0), "{compared:?}");
    Ok(())
}

/// The case of issue 394: home and work of `one` are between one and two strides apart.
#[test]
fn a_walk_of_less_than_two_strides_is_compared_on_the_way() {
    let (seed, period) = (6710552676905523679, 46396.487297443935);
    walk_step_by_step("stepped-394", seed, true, period, 3).unwrap();
}

proptest! {
    /// "Lazy equals stepped" on a body with low gravity, where a resident is slower: asked at
    /// once or after many short waits, they are as far along the way to work as that speed
    /// brings them.
    #[test]
    fn a_slow_resident_is_at_the_same_place_after_one_wait_and_after_many(
        // The `gm` of the small moon, and the walking speed that it gives, worked out by hand.
        (gm, speed) in prop::sample::select(vec![(1.0e6, 1.5), (3.375e6, 2.0), (7.593_75e6, 3.0)]),
        one in 0..12usize,
        // In game seconds: since the start of the shift, and the length of a short wait.
        since in 0..1_800u64,
        short in 5..30u64,
    ) {
        let setting = setting_of("slow", &small_with(&format!("gm = {gm:?}"), ""));
        let Settlement { body, site, buildings, residents } = settlement(&setting, 7, PEBBLE);
        let resident = &residents[one];
        let start = u64::from(resident.shift_start) * HOUR;
        let end = start + since * GameTime::SECOND.0;

        let at_once = entity(&game_from(&setting, end), &resident.id).unwrap();
        let mut core = game_from(&setting, start);
        while core.time().0 < end {
            let left = end - core.time().0;
            wait(&mut core, left.min(short * GameTime::SECOND.0));
        }
        prop_assert_eq!(&entity(&core, &resident.id).unwrap(), &at_once);

        let (home, work) = home_and_work(&buildings, resident);
        let part = (since as f64 * speed / 24.0 / way(home, work)).min(1.0);
        let terrain = terrain(&setting, 7, &body);
        let position = placed(&setting, &terrain, &body, &site, between(home, work, part));
        assert_entity(&at_once, &resident.id, &EntityKind::Resident, &position);
    }
}

// -- throwing (Issue 281) --------------------------------------------------------

/// The speed of a throw at its start, in metres per second.
const THROW: f64 = 10.0;
const UPWARDS: f64 = std::f64::consts::FRAC_PI_2;

/// Takes a generated item near the start of the demo, and then goes to `to`.
fn take_one(core: &mut Core) -> PathId {
    let start = core.player().position.clone();
    let near = core.nearby(400.0).unwrap().into_iter();
    let item = near.filter(|e| matches!(e.kind, EntityKind::Item(_)));
    let item = item.min_by(|a, b| a.id.cmp(&b.id)).expect("an item");
    teleport(core, &item.position);
    let id = item.id.clone();
    let events = core.command(Command::Take { item: item.id });
    assert_eq!(events, Ok(vec![Event::ItemTaken { item: id.clone() }]));
    teleport(core, &start);
    id
}

/// A game of the demo without its market, with the player at `to` and an item in their hand.
fn holding(to: &Position) -> (Core, PathId) {
    let mut core = new_game(&QUIET, 7);
    let item = take_one(&mut core);
    teleport(&mut core, to);
    (core, item)
}

fn throw(core: &mut Core, item: &PathId, heading: f64, pitch: f64) {
    assert_eq!(core.throw(item.clone(), heading, pitch), Ok(()));
}

fn place_of(core: &Core, item: &PathId) -> Position {
    entity(core, item).expect("the item is there").position
}

/// Takes steps until the item lands, and says how many. Nothing else happens.
fn flight(core: &mut Core, item: &PathId) -> u64 {
    for step in 1..=20_000 {
        let events = core.step().unwrap();
        if events == [Event::ItemLanded { item: item.clone() }] {
            return step;
        }
        assert_eq!(events, [], "step {step}");
    }
    panic!("no landing");
}

/// The metres over a sphere of the radius of `from`, between two places seen from above.
fn along_ground(from: &Position, to: &Position) -> f64 {
    distance(unit(from.coordinates), unit(to.coordinates)) * from_centre(from)
}

/// The height that the rule of a fall gives after `steps` steps, above the start.
fn risen(up: f64, gravity: f64, steps: u64) -> f64 {
    let steps = steps as f64;
    up * steps / 60.0 - gravity * steps * (steps + 1.0) / 7_200.0
}

fn gravity_of(body: &str) -> f64 {
    let record = DEMO.record(RecordType::Body, body).unwrap();
    let float = |field| record.get(field).and_then(Value::as_float).unwrap();
    float("gm") / (float("radius") * float("radius"))
}

/// Throws from `start` and checks every step against the rule: the speed changes first, the new
/// speed moves the item, the way over the ground is one great circle along `heading`, and the
/// flight ends at the first step that is within 1 mm of the ground.
fn check_flight(start: &Position, heading: f64, pitch: f64) -> Result<(), TestCaseError> {
    let (mut core, item) = holding(start);
    let gravity = gravity_of(start.body.as_str());
    let [up, level] = [pitch.sin(), pitch.cos()].map(|part| THROW * part);
    // The way of the heading, along the horizon of the player. The axes are those of the middle
    // of their region.
    let body = DEMO.body(start.body.as_str()).unwrap();
    let region = Region::at(start.coordinates, body.region_grid);
    let frame = Frame::surface(region, body).unwrap();
    let origin = frame.to_parent([0.0; 3]);
    let along = frame.to_parent([heading.sin(), heading.cos(), 0.0]);
    let way = [0, 1, 2].map(|k| along[k] - origin[k]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let zenith = unit(start.coordinates);
    let way = unit([0, 1, 2].map(|k| way[k] - dot(way, zenith) * zenith[k]));
    // The normal of the great circle.
    let normal = [0, 1, 2].map(|k| {
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        zenith[a] * way[b] - zenith[b] * way[a]
    });

    throw(&mut core, &item, heading, pitch);
    prop_assert_eq!(
        place_of(&core, &item),
        start.clone(),
        "it starts in the hand"
    );
    for steps in 1..=20_000 {
        let events = core.step().unwrap();
        let at = place_of(&core, &item);
        prop_assert_eq!(&at.body, &start.body);
        let height = from_centre(&at) - from_centre(start);
        let gone = along_ground(start, &at);
        let off = gone - (level * steps as f64 / 60.0).abs();
        prop_assert!(
            off.abs() < 1.0e-3 + 1.0e-4 * gone,
            "{off} m off after {gone}"
        );
        prop_assert!(dot(unit(at.coordinates), normal).abs() * from_centre(start) < 1.0e-3);
        if level.abs() > 0.1 {
            let ahead = dot(unit(at.coordinates), way) * level;
            prop_assert!(ahead > 0.0, "it goes the wrong way");
        }
        let ground = core.ground(&at).unwrap().unwrap();
        let above = from_centre(&at) - from_centre(&ground);
        if events.is_empty() {
            prop_assert!(above > 1.0e-3, "{above} m up and no landing");
            let off = height - risen(up, gravity, steps);
            prop_assert!(off.abs() < 1.0e-6, "{off} m off the fall at step {steps}");
            continue;
        }
        prop_assert_eq!(events, vec![Event::ItemLanded { item: item.clone() }]);
        prop_assert!(above.abs() < 1.0e-6, "landed {above} m up");
        prop_assert!(risen(up, gravity, steps) <= from_centre(&at) - from_centre(start) + 1.1e-3);
        return Ok(());
    }
    Err(TestCaseError::fail("no landing"))
}

fn any_direction() -> impl Strategy<Value = [f64; 3]> {
    let any = [-1.0..1.0, -1.0..1.0, -1.0..1.0].prop_filter("a direction", |d| d != &[0.0; 3]);
    prop_oneof![
        1 => Just([0.0, 0.0, 1.0]),
        1 => Just([0.0, 0.0, -1.0]),
        1 => Just([1.0e-9, -1.0e-9, 1.0]),
        6 => any,
    ]
}

fn any_pitch() -> impl Strategy<Value = f64> {
    prop_oneof![
        1 => Just(UPWARDS),
        1 => Just(-UPWARDS),
        1 => Just(0.0),
        5 => -1.6..1.6,
        // Past straight up, and so backwards.
        1 => 1.6..3.1,
    ]
}

proptest! {
    /// From anywhere on the planet and its moon, in any direction.
    #[test]
    fn a_thrown_item_flies_by_the_rule_of_a_fall_from_anywhere(
        on_moon: bool,
        direction in any_direction(),
        heading in -7.0..7.0,
        pitch in any_pitch(),
    ) {
        let body = if on_moon { OTHER } else { PLANET };
        check_flight(&ground(7, body, direction), heading, pitch)?;
    }
}

/// The places and aims where a direction can be lost: both poles, and straight up and down.
#[test]
fn a_throw_at_a_pole_or_straight_up_or_down_lands() {
    for direction in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]] {
        let start = ground(7, PLANET, direction);
        for heading in [0.0, UPWARDS, 2.0 * UPWARDS, -UPWARDS] {
            for pitch in [UPWARDS, -UPWARDS, 0.7] {
                check_flight(&start, heading, pitch).unwrap();
            }
        }
        let (mut core, item) = holding(&start);
        throw(&mut core, &item, 1.0, UPWARDS);
        // Up and down again: 2 v / g.
        let expected = 2.0 * THROW / gravity_of(PLANET) * 60.0;
        let steps = flight(&mut core, &item) as f64;
        assert!(
            (steps - expected).abs() <= 2.0,
            "{steps} and not {expected}"
        );
        assert!(distance(place_of(&core, &item).coordinates, start.coordinates) < 1.0e-6);

        fetch_again(&mut core, &item, &start);
        throw(&mut core, &item, 1.0, -UPWARDS);
        assert_eq!(flight(&mut core, &item), 1);
        assert!(distance(place_of(&core, &item).coordinates, start.coordinates) < 1.0e-6);
    }
}

/// Takes the item where it lies, and then goes to `to`.
fn fetch_again(core: &mut Core, item: &PathId, to: &Position) {
    teleport(core, &place_of(core, item));
    core.command(Command::Take { item: item.clone() }).unwrap();
    teleport(core, to);
}

/// The item starts where the player is, in the air or under the ground too.
#[test]
fn a_throw_starts_where_the_player_is() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&above(&start, 100.0));
    throw(&mut core, &item, 0.0, 0.0);
    let steps = flight(&mut core, &item) as f64;
    // At least as long as a fall from 100 m, give or take the terrain that it flies over.
    assert!(steps > 200.0, "{steps}");
    assert!(along_ground(&start, &place_of(&core, &item)) > 30.0);

    let under = above(&start, -100.0);
    let (mut core, item) = holding(&under);
    throw(&mut core, &item, 0.0, 0.5);
    assert_eq!(flight(&mut core, &item), 1);
    let landed = place_of(&core, &item);
    let on_ground = core.ground(&landed).unwrap().unwrap();
    assert!(distance(landed.coordinates, on_ground.coordinates) < 1.0e-6);
}

/// Where the item of a throw at heading 1 and 45 degrees lands, and after how many steps, if the
/// player does `meanwhile` after 30 steps.
fn landing_after(meanwhile: impl Fn(&mut Core, &PathId)) -> (Position, u64) {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    throw(&mut core, &item, 1.0, UPWARDS / 2.0);
    quiet_steps(&mut core, 30);
    meanwhile(&mut core, &item);
    for step in 31..=2_000 {
        let events = core.step().unwrap();
        if events.contains(&Event::ItemLanded { item: item.clone() }) {
            return (place_of(&core, &item), step);
        }
    }
    panic!("no landing");
}

#[test]
fn what_the_player_does_in_mid_flight_does_not_move_the_item() {
    let still = landing_after(|_, _| {});
    let walks = landing_after(|core, _| core.set_move_input([0.0, 1.0], 2.0));
    let jumps = landing_after(|core, _| core.jump());
    // Under the moon's gravity, and above its ground.
    let leaves = landing_after(|core, _| teleport(core, &ground(7, OTHER, [1.0; 3])));
    let waits = landing_after(|core, _| wait(core, 30 * HOUR));
    let saves = landing_after(|core, item| {
        let (hash, place) = (core.state_hash(), place_of(core, item));
        core.save().unwrap();
        assert_eq!((core.state_hash(), place_of(core, item)), (hash, place));
    });
    for other in [walks, jumps, leaves, waits, saves] {
        assert_eq!(other, still);
    }
}

/// Thrown from a walking jump, the item flies as if the player stood still at that place.
#[test]
fn nothing_of_the_players_own_motion_is_added_to_a_throw() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let [moving, at_rest] = [true, false].map(|moving| {
        let (mut core, item) = holding(&start);
        core.set_move_input([0.0, 1.0], 1.0);
        core.jump();
        quiet_steps(&mut core, 10);
        if !moving {
            core.set_move_input([0.0, 0.0], 0.0);
            let here = core.player().position.clone();
            teleport(&mut core, &here);
        }
        throw(&mut core, &item, 2.0, 0.5);
        let landed = Event::ItemLanded { item: item.clone() };
        let down = (0..2_000).any(|_| core.step().unwrap().contains(&landed));
        assert!(down);
        place_of(&core, &item)
    });
    assert_eq!(moving, at_rest);
}

/// A step on a body without `gm` changes nothing, the flight included.
#[test]
fn a_refused_step_leaves_the_item_where_it_is() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    throw(&mut core, &item, 1.0, 1.0);
    quiet_steps(&mut core, 10);
    teleport(&mut core, &at(PLANET, [f64::MAX; 3]));
    let before = place_of(&core, &item);
    assert_eq!(core.step(), Err(CommandError::NoSuchPlace));
    assert_eq!(place_of(&core, &item), before);
}

#[test]
fn an_item_in_the_air_is_seen_in_the_region_under_it_and_not_with_the_player() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    let player = core.player().id.clone();
    let ids = |found: Vec<Entity>| found.into_iter().map(|e| e.id).collect::<Vec<_>>();
    assert_eq!(
        ids(core.contents(&player).unwrap()),
        std::slice::from_ref(&item)
    );
    let kind = entity(&core, &item).unwrap().kind;

    throw(&mut core, &item, 1.0, 1.0);
    loop {
        let found = entity(&core, &item).unwrap();
        assert_eq!(found.kind, kind);
        let region = core.region(&found.position).unwrap();
        assert_eq!(found.parent, region);
        assert!(core.contents(&region).unwrap().contains(&found));
        let off = distance(found.position.coordinates, start.coordinates);
        assert!(core.nearby(off + 1.0e-6).unwrap().contains(&found));
        assert!(off < 1.0e-3 || !ids(core.nearby(off - 1.0e-3).unwrap()).contains(&item));
        assert_eq!(core.contents(&player).unwrap(), []);
        assert_eq!(core.player().carried, BTreeSet::new());
        // A command does not bring it back into the hand.
        wait(&mut core, 0);
        assert_eq!(core.player().carried, BTreeSet::new());
        if core.step().unwrap() == [Event::ItemLanded { item: item.clone() }] {
            break;
        }
    }

    let found = entity(&core, &item).unwrap();
    assert!(core.contents(&found.parent).unwrap().contains(&found));
    assert!(core.nearby(100.0).unwrap().contains(&found));
    assert_eq!(core.contents(&player).unwrap(), []);
    assert_eq!(core.player().carried, BTreeSet::new());
}

/// It lands in what a drop there would be in: a building here.
#[test]
fn a_thrown_item_is_in_what_a_drop_at_its_place_is_in() {
    let start = new_game(&QUIET, 7).player().position.clone();
    let (mut core, item) = holding(&start);
    let mut near = core.nearby(400.0).unwrap().into_iter();
    let inside = near.find(|e| matches!(e.kind, EntityKind::Building(_)));
    let inside = inside.expect("a building near the start");
    teleport(&mut core, &inside.position);
    throw(&mut core, &item, 0.0, UPWARDS);
    flight(&mut core, &item);
    assert_eq!(entity(&core, &item).unwrap().parent, inside.id);
    let Some(FactKind::Player(PlayerFact::Threw { parent, .. })) =
        core.facts().last().map(Fact::kind)
    else {
        panic!("{:?}", core.facts().last());
    };
    assert_eq!(*parent, inside.id);
}

#[test]
fn an_item_in_the_air_cannot_be_taken_dropped_used_or_thrown() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    throw(&mut core, &item, 1.0, 1.0);
    let error = CommandError::InTheAir(item.clone());
    assert_eq!(error.to_string(), format!("{item} is in the air"));
    let save = core.save().unwrap();
    for command in [
        Command::Take { item: item.clone() },
        Command::Drop { item: item.clone() },
        Command::Use { item: item.clone() },
    ] {
        assert_eq!(core.command(command), Err(error.clone()));
        assert_eq!(core.save().unwrap(), save);
    }
    assert_eq!(core.throw(item.clone(), 0.0, 0.0), Err(error));
    // The first throw goes on as it was.
    flight(&mut core, &item);
    assert!(along_ground(&start, &place_of(&core, &item)) > 5.0);
}

#[test]
fn a_throw_needs_a_carried_item_a_finite_aim_and_a_gravity() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(core.throw(item.clone(), bad, 0.0), Err(CommandError::NoAim));
        assert_eq!(core.throw(item.clone(), 0.0, bad), Err(CommandError::NoAim));
    }
    assert_eq!(
        CommandError::NoAim.to_string(),
        "a throw and an attack need a finite heading and pitch"
    );
    let other = id("auth:/corrowan/gone");
    let error = CommandError::NotCarried(other.clone());
    assert_eq!(core.throw(other, 0.0, 0.0), Err(error));
    // None of these threw it.
    assert_eq!(core.player().carried, BTreeSet::from([item.clone()]));
    quiet_steps(&mut core, 1);
    assert_eq!(place_of(&core, &item), start);

    // The sample setting has no `gm`, so nothing flies there.
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1/setting.toml")).unwrap();
    let mut core = new_game(&setting, 7);
    let lamp = id("auth:/rim/lode/pebble/r0-3-3/site-1/lamp");
    let place = place_of(&core, &lamp);
    teleport(&mut core, &place);
    core.command(Command::Take { item: lamp.clone() }).unwrap();
    let error = CommandError::Lacks {
        body: id("auth:/rim/lode/pebble"),
        field: "gm",
    };
    assert_eq!(core.throw(lamp.clone(), 0.0, 0.0), Err(error));
    assert_eq!(core.player().carried, BTreeSet::from([lamp]));
}

/// A teleport takes any finite place. Where the item could not take its first step, the throw is
/// refused: else every later step would be.
#[test]
fn a_throw_from_no_place_for_a_flight_is_refused() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    for coordinates in [[f64::MAX; 3], [1.0e-320, 0.0, 0.0]] {
        let (mut core, item) = holding(&at(PLANET, coordinates));
        let thrown = core.throw(item.clone(), 0.0, 0.0);
        assert_eq!(thrown, Err(CommandError::NoSuchPlace), "{coordinates:?}");
        assert_eq!(core.player().carried, BTreeSet::from([item]));
        teleport(&mut core, &start);
        quiet_steps(&mut core, 1);
    }
}

/// The kinds of the facts from `from` on, each with its time.
fn kinds_from(core: &Core, from: usize) -> Vec<(u64, FactKind)> {
    let facts = core.facts()[from..].iter();
    facts.map(|f| (f.time().0, f.kind().clone())).collect()
}

/// The place in the fact of a throw.
fn threw(kind: &FactKind) -> (&PathId, &Position) {
    match kind {
        FactKind::Player(PlayerFact::Threw { item, position, .. }) => (item, position),
        other => panic!("{other:?}"),
    }
}

/// The steps before the landing go into the log first, and then where the item lies.
#[test]
fn a_landing_is_a_fact_of_the_player_behind_the_steps() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    let (facts, now) = (core.facts().len(), core.time().0);
    throw(&mut core, &item, 1.0, 1.0);
    let steps = flight(&mut core, &item);
    let end = now + steps * STEP;
    assert_eq!(core.time(), GameTime(end));
    let log = kinds_from(&core, facts - 1);
    // The last move of `holding` gives way to that of the steps.
    let waited = FactKind::Player(waited(steps * STEP));
    let moved = FactKind::Player(moved(&start));
    assert_eq!(log[..2], [(now, waited), (end, moved)]);
    assert_eq!(log.len(), 3);
    let landed = place_of(&core, &item);
    assert_eq!(threw(&log[2].1), (&item, &landed));
    assert_eq!(log[2].0, end);
    assert_eq!(core.facts()[core.facts().len() - 1].cause(), &Cause::Player);

    let replayed = replay(&QUIET, 7, core.facts()).unwrap();
    assert_eq!(replayed.facts(), core.facts());
    assert_eq!(replayed.state_hash(), core.state_hash());
    assert_eq!(replayed.player(), core.player());
    assert_eq!(place_of(&replayed, &item), landed);
}

#[test]
fn items_that_land_in_one_step_are_written_in_the_order_of_their_ids() {
    let mut core = new_game(&QUIET, 7);
    let near = core.nearby(400.0).unwrap().into_iter();
    let items = near.filter(|e| matches!(e.kind, EntityKind::Item(_)));
    let items: Vec<_> = items.take(2).collect();
    assert!(items[0].id < items[1].id);
    for item in &items {
        teleport(&mut core, &item.position);
        let item = item.id.clone();
        core.command(Command::Take { item }).unwrap();
    }
    teleport(&mut core, &ground(7, PLANET, [1.0, 2.0, 3.0]));
    let facts = core.facts().len();
    // The one with the greater ID first.
    for item in items.iter().rev() {
        throw(&mut core, &item.id, 0.0, -UPWARDS);
    }
    let landed = |k: usize| Event::ItemLanded {
        item: items[k].id.clone(),
    };
    assert_eq!(core.step(), Ok(vec![landed(0), landed(1)]));
    let log = kinds_from(&core, facts - 1);
    let thrown: Vec<_> = log[log.len() - 2..].iter().map(|f| threw(&f.1).0).collect();
    assert_eq!(thrown, [&items[0].id, &items[1].id]);
    let replayed = replay(&QUIET, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// One step lands the item and reaches a whole hour, or the deadline of a consult: the wait,
/// the move, what was due, and then the throw. A replay and a load take that log.
#[test]
fn a_landing_in_the_step_of_a_tick_or_a_deadline_replays_and_loads() {
    let deadline = 10 * 60 * GameTime::SECOND.0;
    // With a consult, the hour is not reached.
    for (due, consults) in [(HOUR, false), (deadline, true), (HOUR, true)] {
        let mut core = new_game(&DEMO, 7);
        let item = take_one(&mut core);
        let market_site = entity(&core, &id(AUTHORED)).unwrap();
        teleport(&mut core, &market_site.position);
        let silent = FakeProvider::from_transcript(r#"[{"reply": "never"}]"#).unwrap();
        core.set_provider(Some(Box::new(silent)));
        if consults {
            // So that the deadline, or the hour, is reached when the item lands.
            wait(&mut core, due - deadline);
            let market = id(MARKET);
            core.command(Command::ConsultNarrator { market }).unwrap();
        }
        let rest = due - STEP - core.time().0;
        wait(&mut core, rest);
        let facts = core.facts().len();
        throw(&mut core, &item, 0.0, -UPWARDS);
        let events = core.step().unwrap();
        assert_eq!(core.time(), GameTime(due));
        assert_eq!(
            events.last(),
            Some(&Event::ItemLanded { item: item.clone() })
        );
        assert_eq!(events.len(), 1 + usize::from(consults));

        let log = kinds_from(&core, facts);
        let last = &log[log.len() - 1];
        assert_eq!((threw(&last.1).0, last.0), (&item, due));
        let due_before = matches!(log[log.len() - 2].1, FactKind::Macro(_));
        assert!(due_before, "{log:?}");

        let replayed = replay(&DEMO, 7, core.facts());
        let replayed = replayed.unwrap_or_else(|error| panic!("{error}: {log:?}"));
        assert_eq!(replayed.facts(), core.facts());
        assert_eq!(replayed.state_hash(), core.state_hash());
        let saved = core.save().unwrap();
        let (loaded, _) = Core::load(DEMO.clone(), &saved).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(loaded.save().unwrap(), saved);
        assert_eq!(loaded.state_hash(), core.state_hash());
    }
}

#[test]
fn a_log_with_a_throw_that_did_not_happen_is_not_replayed() {
    let start = ground(7, PLANET, [1.0, 2.0, 3.0]);
    let (mut core, item) = holding(&start);
    throw(&mut core, &item, 1.0, 1.0);
    flight(&mut core, &item);
    let facts = core.facts().to_vec();
    let last = facts.len() - 1;
    assert!(replay(&QUIET, 7, &facts).is_ok());
    let FactKind::Player(PlayerFact::Threw {
        parent, position, ..
    }) = facts[last].kind().clone()
    else {
        panic!("{:?}", facts[last]);
    };
    let with = |item: &PathId, parent: &PathId, position: &Position| {
        let mut facts = facts.clone();
        let (item, parent, position) = (item.clone(), parent.clone(), position.clone());
        let kind = PlayerFact::Threw {
            item,
            parent,
            position,
        };
        facts[last] = Fact::by_player(facts[last].seq(), facts[last].time(), kind);
        replay(&QUIET, 7, &facts).map(drop)
    };
    let wrong = Err(ReplayError::Fact { seq: last as u64 });
    let elsewhere = ground(7, PLANET, [-1.0, 2.0, 3.0]);
    let centre = at(PLANET, [0.0; 3]);
    let gone = at("auth:/corrowan/gone", [1.0; 3]);
    assert_eq!(with(&item, &parent, &position), Ok(()));
    assert_eq!(with(&id("auth:/corrowan/gone"), &parent, &position), wrong);
    assert_eq!(with(&item, &id(AUTHORED), &position), wrong);
    assert_eq!(with(&item, &parent, &elsewhere), wrong);
    assert_eq!(with(&item, &parent, &centre), wrong);
    assert_eq!(with(&item, &parent, &gone), wrong);

    // Once more, of the item that lies there already.
    let mut twice = facts.clone();
    let (seq, time) = (facts.len() as u64, facts[last].time());
    let FactKind::Player(kind) = facts[last].kind().clone() else {
        unreachable!("it is the throw");
    };
    twice.push(Fact::by_player(seq, time, kind));
    let again = replay(&QUIET, 7, &twice).map(drop);
    assert_eq!(again, Err(ReplayError::Fact { seq }));
}

// -- the ship: take-off and landing (ADR 0020, "Take-off and landing") --------------

/// The ship of the demo, and the module kinds that it has.
const WREN: &str = "auth:/corrowan/tallow-wren";
const WREN_MODULES: [&str; 5] = [
    "cockpit",
    "landing-gear",
    "fuel-tank",
    "jump-drive",
    "engine",
];
/// The anomaly of the demo's planet.
const ANOMALY: &str = "auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly";
const DEMO_MOON: &str = "auth:/corrowan/dassery/pellerby";
/// A take-off takes 30 game minutes, and a landing too.
const SEQUENCE: u64 = HOUR / 2;

fn region_of(setting: &Setting, position: &Position) -> Region {
    let grid = setting.body(position.body.as_str()).unwrap().region_grid;
    Region::at(position.coordinates, grid)
}

fn wren(core: &Core) -> ShipState {
    core.ship().unwrap().expect("the setting has a ship")
}

/// Walks up to the ship, as far as that goes for a test, and takes off.
fn take_off(core: &mut Core) -> Vec<Event> {
    let to = wren(core).position;
    teleport(core, &to);
    core.command(Command::TakeOff).unwrap()
}

fn land(core: &mut Core, site: &str) -> Vec<Event> {
    core.command(Command::Land { site: id(site) }).unwrap()
}

/// Everything that a caller can read of the game, the ship included.
type Ship = Result<Option<ShipState>, LookupError>;

fn all(core: &Core) -> ((String, GameTime, Position, Vec<Fact>), Ship) {
    (state(core), core.ship())
}

/// Checks that the command is refused with this and changes nothing.
fn refused_unchanged(core: &mut Core, command: Command, error: CommandError) {
    let before = all(core);
    let carried = core.player().carried.clone();
    assert_eq!(core.command(command.clone()), Err(error), "{command:?}");
    assert_eq!(all(core), before, "{command:?}");
    assert_eq!(core.player().carried, carried, "{command:?}");
}

/// The place straight up from `position` where a take-off ends: at the arrival radius of its body,
/// or 2 percent of the radius above the ground there if that is higher (ADR 0020, D8).
fn arrival(setting: &Setting, core: &Core, position: &Position) -> Position {
    let body = core.body(&position.body).unwrap();
    let radius = setting.body(body.id.as_str()).unwrap().radius;
    let height = arrival_radius(body.gm.unwrap(), radius);
    let floor = from_centre(&core.ground(position).unwrap().unwrap()) + 0.02 * radius;
    let height = if floor > height { floor } else { height };
    let coordinates = unit(position.coordinates).map(|x| x * height);
    Position {
        body: body.id,
        coordinates,
    }
}

#[test]
fn a_take_off_and_a_landing_are_a_wait_and_a_fact_of_the_player_each() {
    let mut core = new_game(&QUIET, 7);
    let stands = wren(&core).position;
    teleport(&mut core, &stands);
    let now = GameTime(SEQUENCE);
    let passed = Event::TimePassed { now };
    let events = core.command(Command::TakeOff);
    assert_eq!(events, Ok(vec![passed, Event::TookOff]));
    let up = arrival(&QUIET, &core, &stands);
    let ship = wren(&core);
    assert!(ship.aboard());
    assert_eq!(ship.site, None);
    assert_eq!(&ship.position, &core.player().position);
    assert!(distance(ship.position.coordinates, up.coordinates) < 1.0e-6);
    // Well above the ground.
    assert!(from_centre(&ship.position) > from_centre(&stands) + 100_000.0);
    let took_off = PlayerFact::TookOff {
        to: ship.position.clone(),
    };
    assert_log(
        &core,
        &[
            (0, moved(&stands)),
            (0, waited(SEQUENCE)),
            (SEQUENCE, took_off),
        ],
    );

    let now = GameTime(2 * SEQUENCE);
    let passed = Event::TimePassed { now };
    let site = id(ANOMALY);
    let events = core.command(Command::Land { site: site.clone() });
    let set_down = Event::SetDown { site: site.clone() };
    assert_eq!(events, Ok(vec![passed, set_down]));
    let ship = wren(&core);
    assert!(!ship.aboard());
    assert_eq!(ship.site, Some(site.clone()));
    assert_eq!(&ship.position, &core.player().position);
    let set_down = PlayerFact::SetDown {
        site,
        position: ship.position.clone(),
        fuel: 40,
    };
    let facts = core.facts();
    assert_eq!(facts.len(), 5);
    let wait = Fact::by_player(3, GameTime(SEQUENCE), waited(SEQUENCE));
    let landing = Fact::by_player(4, GameTime(2 * SEQUENCE), set_down);
    assert_eq!(facts[3..], [wait, landing]);
}

/// The landing place: 50 m from the centre of the site, along the second axis of its plane.
#[test]
fn a_ship_lands_50_m_from_the_centre_of_the_site_on_the_ground() {
    let mut core = new_game(&QUIET, 7);
    take_off(&mut core);
    let set = GeneratorSet::standard();
    let sites = QUIET.sites(&set, 7, &id(PLANET), HOME).unwrap().unwrap();
    let terrain = terrain(&QUIET, 7, &id(PLANET));
    // An authored site, and each generated one of its region.
    for site in &sites {
        land(&mut core, site.id.as_str());
        let expected = placed(&QUIET, &terrain, &id(PLANET), site, [0.0, 50.0]);
        let found = wren(&core).position;
        let off = distance(found.coordinates, expected.coordinates);
        assert!(off < 1.0e-3, "{}: {off} m off", site.id);
        core.command(Command::TakeOff).unwrap();
    }
    assert!(sites.iter().any(|site| site.id.layer() == Layer::Gen));
}

/// The sites of the demo's packs have no building where the ship comes down.
#[test]
fn a_ship_lands_clear_of_the_buildings_of_the_authored_sites() {
    let sites = DEMO.records(RecordType::Site);
    let sites: Vec<_> = sites.map(|(site, _)| site.to_owned()).collect();
    assert!(sites.len() >= 3, "{sites:?}");
    for site in sites {
        let mut core = new_game(&QUIET, 7);
        let item = take_one(&mut core);
        take_off(&mut core);
        // The body is above the region and the site in the ID. Aboard, a teleport goes to it.
        let (body, _) = site.rsplit_once('/').unwrap().0.rsplit_once('/').unwrap();
        teleport(&mut core, &at(body, [0.0, 0.0, 1.0e7]));
        land(&mut core, &site);
        core.command(Command::Drop { item: item.clone() }).unwrap();
        assert_eq!(entity(&core, &item).unwrap().parent, id(&site));
    }
}

#[test]
fn the_ship_is_an_entity_where_the_packs_put_it_until_it_flies() {
    let core = new_game(&QUIET, 7);
    let set = GeneratorSet::standard();
    let sites = QUIET.sites(&set, 7, &id(PLANET), HOME).unwrap().unwrap();
    let site = sites.iter().find(|site| site.id == id(AUTHORED)).unwrap();
    let terrain = terrain(&QUIET, 7, &id(PLANET));
    let stands = placed(&QUIET, &terrain, &id(PLANET), site, [0.0, 40.0]);
    let ship = wren(&core);
    assert_eq!(ship.id, id(WREN));
    assert!(!ship.aboard());
    assert_eq!(ship.site, Some(id(AUTHORED)));
    assert!(distance(ship.position.coordinates, stands.coordinates) < 1.0e-3);
    assert_eq!(ship.modules, WREN_MODULES);
    assert_eq!(ship.fuel, 40);

    let found = entity(&core, &id(WREN)).unwrap();
    assert_entity(&found, &id(WREN), &EntityKind::Ship, &stands);
    assert_eq!(found.parent, id(AUTHORED));
    assert!(core.contents(&id(AUTHORED)).unwrap().contains(&found));
    let mut core = core;
    teleport(&mut core, &stands);
    assert!(core.nearby(1.0).unwrap().contains(&found));
    // A query promotes nothing: the save has no line of the ship.
    let saved = String::from_utf8(core.save().unwrap()).unwrap();
    assert!(!saved.contains(WREN), "{saved}");
}

#[test]
fn aboard_the_ship_is_an_entity_in_the_region_under_the_player() {
    let mut core = new_game(&QUIET, 7);
    take_off(&mut core);
    let far = at(PLANET, [-3.0e6, -3.0e6, 3.0e6]);
    teleport(&mut core, &far);
    let region = core.region(&far).unwrap();
    let found = entity(&core, &id(WREN)).unwrap();
    assert_entity(&found, &id(WREN), &EntityKind::Ship, &far);
    assert_eq!(found.parent, region);
    assert_eq!(core.nearby(1.0).unwrap(), std::slice::from_ref(&found));
    assert!(core.contents(&region).unwrap().contains(&found));
    // It is in that region, and no longer where it stood.
    assert!(!core.contents(&id(AUTHORED)).unwrap().contains(&found));
    assert_eq!(wren(&core).position, far);
}

/// A7 of Issue 299, on the demo's own planet: a refit at the authored settlement and at a
/// generated one, and none at a site of another kind, generated or authored.
#[test]
fn a_refit_is_possible_at_every_settlement_and_at_no_other_site() {
    let set = GeneratorSet::standard();
    let regions = (0..50).map(|i| Region {
        i: HOME.i + i,
        ..HOME
    });
    let sites: Vec<_> = regions
        .flat_map(|region| DEMO.sites(&set, 7, &id(PLANET), region).unwrap().unwrap())
        .filter(|site| site.id.layer() == Layer::Gen)
        .collect();
    let first = |kind| {
        let site = sites.iter().find(|site| site.kind == kind);
        site.unwrap_or_else(|| panic!("no {kind:?}")).id.clone()
    };
    let refit = |core: &mut Core, bay, module: &str| {
        let module = module.to_owned();
        core.command(Command::Refit { bay, module })
    };
    let done = Ok(vec![Event::Refitted]);

    let mut core = new_game(&DEMO, 7);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    assert_eq!(refit(&mut core, 4, "heavy-engine"), done);
    core.command(Command::TakeOff).unwrap();
    land(&mut core, first(SiteKind::Settlement).as_str());
    assert_eq!(refit(&mut core, 4, "engine"), done);
    let save = core.save().unwrap();
    let (loaded, _) = Core::load(DEMO.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state(&loaded), state(&core));

    let others = [
        first(SiteKind::Ruin),
        first(SiteKind::Cave),
        first(SiteKind::Wild),
        id(ANOMALY),
    ];
    for site in others {
        core.command(Command::TakeOff).unwrap();
        land(&mut core, site.as_str());
        let fit = Command::Refit {
            bay: 4,
            module: "heavy-engine".to_owned(),
        };
        refused_unchanged(&mut core, fit, CommandError::NotAtSettlement);
    }
}

/// A refit is a command between two live steps: what is in the air stays there, and its
/// `threw` comes behind the `refitted`.
#[test]
fn a_refit_leaves_a_thrown_item_in_the_air() {
    let mut core = new_game(&DEMO, 7);
    let lamp = id(&format!("{AUTHORED}/bunkhouse/lamp"));
    let lamp_at = entity(&core, &lamp).unwrap().position;
    teleport(&mut core, &lamp_at);
    core.command(Command::Take { item: lamp.clone() }).unwrap();
    let to = wren(&core).position;
    teleport(&mut core, &to);
    core.throw(lamp.clone(), 0.0, 0.5).unwrap();
    let module = "heavy-engine".to_owned();
    let refit = core.command(Command::Refit { bay: 4, module });
    assert_eq!(refit, Ok(vec![Event::Refitted]));
    assert!(!core.player().carried.contains(&lamp));
    let again = core.throw(lamp.clone(), 0.0, 0.5);
    assert_eq!(again, Err(CommandError::InTheAir(lamp.clone())));

    let landed = Event::ItemLanded { item: lamp.clone() };
    assert!((0..600).any(|_| core.step().unwrap().contains(&landed)));
    assert!(!core.player().carried.contains(&lamp));
    let last: Vec<_> = core.facts().iter().rev().map(Fact::kind).collect();
    let refitted = last
        .iter()
        .position(|kind| matches!(kind, FactKind::Player(PlayerFact::Refitted { .. })))
        .expect("a refitted");
    let threw = last
        .iter()
        .position(
            |kind| matches!(kind, FactKind::Player(PlayerFact::Threw { item, .. }) if *item == lamp),
        )
        .expect("a threw of the lamp");
    assert!(threw < refitted, "{last:?}");
}

#[test]
fn what_is_refused_aboard_changes_nothing() {
    let mut core = new_game(&DEMO, 7);
    let item = take_one(&mut core);
    let lamp = id(&format!("{AUTHORED}/bunkhouse/lamp"));
    let lamp_at = entity(&core, &lamp).unwrap().position;
    take_off(&mut core);
    let take = Command::Take { item: lamp.clone() };
    teleport(&mut core, &lamp_at);
    refused_unchanged(&mut core, take, CommandError::Aboard);
    let drop = Command::Drop { item: item.clone() };
    refused_unchanged(&mut core, drop, CommandError::Aboard);
    refused_unchanged(&mut core, Command::TakeOff, CommandError::Aboard);
    // High above the site of the market, which still counts as at it on foot.
    let market = entity(&core, &id(AUTHORED)).unwrap().position;
    teleport(&mut core, &above(&market, 100_000.0));
    let consult = Command::ConsultNarrator { market: id(MARKET) };
    refused_unchanged(&mut core, consult, CommandError::Aboard);
    let anomaly = entity(&core, &id(ANOMALY)).unwrap().position;
    teleport(&mut core, &anomaly);
    refused_unchanged(&mut core, Command::UseAnomaly, CommandError::Aboard);
    let before = all(&core);
    assert_eq!(
        core.throw(item.clone(), 1.0, 1.0),
        Err(CommandError::Aboard)
    );
    assert_eq!(all(&core), before);
    assert!(core.player().carried.contains(&item));
}

#[test]
fn what_the_player_may_do_aboard() {
    let mut core = new_game(&QUIET, 7);
    let rations = id(&format!("{AUTHORED}/supply-counter/rations"));
    let to = entity(&core, &rations).unwrap().position;
    teleport(&mut core, &to);
    core.command(Command::Take {
        item: rations.clone(),
    })
    .unwrap();
    take_off(&mut core);
    let up = core.player().position.clone();

    // With assistance and no flight input a live step holds the ship and moves the clock.
    core.set_move_input([1.0, 1.0], 1.0);
    core.jump();
    let time = core.time();
    for _ in 0..600 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert_eq!(core.player().position, up);
    assert_eq!(core.time(), GameTime(time.0 + 600 * STEP));
    core.set_move_input([0.0, 0.0], 0.0);

    wait(&mut core, HOUR);
    core.command(Command::Sleep {
        duration: GameTime(6 * HOUR),
    })
    .unwrap();
    core.command(Command::Use { item: rations }).unwrap();
    assert!(wren(&core).aboard());
    assert_eq!(core.player().position, up);

    // A teleport moves ship and player, also to another body.
    let moon = at(DEMO_MOON, [2.0e6, 0.0, 0.0]);
    teleport(&mut core, &moon);
    assert_eq!(wren(&core).position, moon);
    assert_eq!(wren(&core).site, None);
}

/// A step aboard takes the jump that was asked for, so nobody jumps after the landing.
#[test]
fn a_jump_asked_for_aboard_is_used_up_by_the_step() {
    let mut core = new_game(&QUIET, 7);
    take_off(&mut core);
    core.jump();
    assert_eq!(core.step(), Ok(vec![]));
    land(&mut core, ANOMALY);
    let down = core.player().position.clone();
    assert_eq!(core.step(), Ok(vec![]));
    assert_eq!(core.player().position, down);
    // A jump asked for on foot moves the player from there.
    core.jump();
    assert_eq!(core.step(), Ok(vec![]));
    assert_ne!(core.player().position, down);
}

/// A thrown item flies on by the steps, whoever has taken off meanwhile (ADR 0022, T2).
#[test]
fn an_item_thrown_before_a_take_off_lands_while_aboard() {
    let mut core = new_game(&QUIET, 7);
    let item = take_one(&mut core);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    throw(&mut core, &item, 1.0, 0.8);
    for _ in 0..30 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    let flying = place_of(&core, &item);
    core.command(Command::TakeOff).unwrap();
    // A wait takes no step: the item hangs where it was.
    assert_eq!(place_of(&core, &item), flying);
    refused_unchanged(
        &mut core,
        Command::Take { item: item.clone() },
        CommandError::InTheAir(item.clone()),
    );
    flight(&mut core, &item);
    assert!(wren(&core).aboard());
    assert!(matches!(
        core.facts().last().unwrap().kind(),
        FactKind::Player(PlayerFact::Threw { .. })
    ));
    refused_unchanged(&mut core, Command::Take { item }, CommandError::Aboard);

    let replayed = replay(&QUIET, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
    assert_eq!(all(&replayed).1, all(&core).1);
    let saved = core.save().unwrap();
    let (loaded, _) = Core::load(QUIET.clone(), &saved).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.save().unwrap(), saved);
}

#[test]
fn a_take_off_needs_the_player_within_15_m_of_the_ship() {
    let mut core = new_game(&QUIET, 7);
    let ship = wren(&core).position;
    let up = unit(ship.coordinates);
    let east = unit([-up[1], up[0], 0.0]);
    for way in [up, up.map(|x| -x), east, east.map(|x| -x)] {
        let by = |far: f64| {
            at(
                PLANET,
                [0, 1, 2].map(|k| ship.coordinates[k] + far * way[k]),
            )
        };
        teleport(&mut core, &by(15.01));
        refused_unchanged(&mut core, Command::TakeOff, CommandError::TooFarFromShip);
        let mut near = new_game(&QUIET, 7);
        teleport(&mut near, &by(14.99));
        near.command(Command::TakeOff).unwrap();
    }
    // The same coordinates on another body.
    teleport(&mut core, &at(DEMO_MOON, ship.coordinates));
    refused_unchanged(&mut core, Command::TakeOff, CommandError::TooFarFromShip);
}

/// [`SMALL`] with a ship at its camp: a hull of 1,000 kg, an engine of 1,000 kg with this thrust,
/// and these `gm` for its two moons, if any.
fn with_ship(name: &str, thrust: f64, gm: [Option<f64>; 2]) -> Setting {
    setting_of(name, &ship_records(thrust, gm))
}

/// The records of [`with_ship`].
fn ship_records(thrust: f64, gm: [Option<f64>; 2]) -> String {
    let mut records = SMALL.to_owned();
    for (moon, gm) in ["Pebble", "Pebble 2"].into_iter().zip(gm) {
        let Some(gm) = gm else { continue };
        let named = format!("name = '{moon}'\n");
        records = records.replacen(&named, &format!("{named}gm = {gm:?}\n"), 1);
    }
    format!(
        "{records}[[ship]]
id = 'auth:/rim/tern'
name = 'Tern'
site = 'auth:/rim/lode/pebble/r0-3-3/site-1'
position = [-20.0, 0.0]
mass = 1_000.0
bays = 1
modules = ['engine']
[[module_kind]]
id = 'engine'
name = 'Engine'
role = 'engine'
mass = 1_000.0
price = 1
size = [1, 1, 1]
joins = ['front']
thrust = {thrust:?}
"
    )
}

const MOONS: [&str; 2] = ["auth:/rim/lode/pebble", "auth:/rim/lode/pebble-2"];
const CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1";
const OTHER_CAMP: &str = "auth:/rim/lode/pebble-2/r0-3-3/site-2";
/// A gravity of 1 m/s^2 on a moon of [`SMALL`].
const G1: f64 = 2.25e6;

/// With 2 t a thrust of 6 kN lifts 1.5 m/s^2, which is 1.5 times a gravity of 1 m/s^2.
#[test]
fn a_ship_lifts_off_and_lands_only_with_one_and_a_half_times_the_gravity() {
    let heavy = CommandError::TooHeavy(id(MOONS[0]));
    let lacks = |moon: &str| CommandError::Lacks {
        body: id(moon),
        field: "gm",
    };
    for (name, thrust, gm, error) in [
        ("weak", 5_999.0, Some(G1), Some(heavy)),
        ("no-gm", 6_000.0, None, Some(lacks(MOONS[0]))),
        ("enough", 6_000.0, Some(G1), None),
    ] {
        let setting = with_ship(name, thrust, [gm, None]);
        let mut core = new_game(&setting, 7);
        let to = wren(&core).position;
        teleport(&mut core, &to);
        match error {
            Some(error) => refused_unchanged(&mut core, Command::TakeOff, error),
            None => {
                core.command(Command::TakeOff).unwrap();
                // The other moon has no `gm`.
                let land = Command::Land {
                    site: id(OTHER_CAMP),
                };
                teleport(&mut core, &at(MOONS[1], [0.0, 0.0, 2_000.0]));
                refused_unchanged(&mut core, land, lacks(MOONS[1]));
                // A step aboard over a body without `gm` is not refused.
                assert_eq!(core.step(), Ok(vec![]));
            }
        }
    }
    let setting = with_ship("heavy-moon", 6_000.0, [Some(G1), Some(G1 * 1.001)]);
    let mut core = new_game(&setting, 7);
    take_off(&mut core);
    teleport(&mut core, &at(MOONS[1], [0.0, 0.0, 2_000.0]));
    let land = Command::Land {
        site: id(OTHER_CAMP),
    };
    refused_unchanged(&mut core, land, CommandError::TooHeavy(id(MOONS[1])));
}

#[test]
fn a_landing_that_cannot_be_changes_nothing() {
    let setting = with_ship("landing", 6_000.0, [Some(G1), Some(G1)]);
    let mut core = new_game(&setting, 7);
    let land = |site: &str| Command::Land { site: id(site) };
    refused_unchanged(&mut core, land(CAMP), CommandError::NotAboard);
    take_off(&mut core);
    let generated = format!("gen:{}", &CAMP["auth:".len()..]);
    for site in [
        // On the other moon.
        OTHER_CAMP,
        // A region, a body, a building, the ship, and no site at all.
        "gen:/rim/lode/pebble/r0-3-3",
        MOONS[0],
        "auth:/rim/lode/pebble/r0-3-3/site-1/hut",
        "auth:/rim/tern",
        "gen:/rim/lode/pebble/r0-3-3/site-9",
        "gen:/rim/lode/pebble/r0-9-9/site-1",
        // A pack has a site in its place.
        generated.as_str(),
    ] {
        let error = CommandError::NoSuchSite(id(site));
        refused_unchanged(&mut core, land(site), error);
    }
    core.command(land(CAMP)).unwrap();
}

/// The game loaded with its clock at `time`, which no game reaches by its waits.
fn at_the_time(setting: &Setting, core: &mut Core, time: u64) -> Core {
    wait(core, 1);
    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let now = core.time().0;
    let save = save
        .replace(
            &format!(r#""time":{now},"generators""#),
            &format!(r#""time":{time},"generators""#),
        )
        .replace(
            r#""duration":1}"#,
            &format!(r#""duration":{}}}"#, time - (now - 1)),
        );
    let loaded = Core::load(setting.clone(), save.as_bytes());
    loaded.unwrap_or_else(|e| panic!("{e}")).0
}

#[test]
fn a_take_off_and_a_landing_at_the_end_of_time_change_nothing() {
    // One unit too late for the 30 minutes.
    let late = u64::MAX - SEQUENCE + 1;
    let setting = with_ship("end-of-time", 6_000.0, [Some(G1), None]);
    let mut core = new_game(&setting, 7);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    let mut there = at_the_time(&setting, &mut core, late);
    refused_unchanged(&mut there, Command::TakeOff, CommandError::EndOfTime);
    core.command(Command::TakeOff).unwrap();
    let mut there = at_the_time(&setting, &mut core, late);
    let land = Command::Land { site: id(CAMP) };
    refused_unchanged(&mut there, land, CommandError::EndOfTime);
}

#[test]
fn a_take_off_from_a_body_that_no_pack_has_changes_nothing() {
    let setting = with_ship("body-gone", 6_000.0, [Some(G1), None]);
    let mut core = new_game(&setting, 7);
    take_off(&mut core);
    land(&mut core, CAMP);
    let empty = setting_of("body-gone-empty", "");
    let loaded = Core::load(empty, &core.save().unwrap());
    let mut core = loaded.unwrap_or_else(|e| panic!("{e}")).0;
    let error = CommandError::NoSuchBody(id(MOONS[0]));
    refused_unchanged(&mut core, Command::TakeOff, error);
}

#[test]
fn a_take_off_and_a_landing_where_a_generator_fails_change_nothing() {
    let failed = || GenerateError::from("".parse::<PathId>().unwrap_err());
    let error = || CommandError::Lookup(LookupError::Generate(failed()));
    let broken = |core: &Core| {
        with_other(core, "region", |_, _, _| {
            Err("".parse::<PathId>().unwrap_err().into())
        })
    };
    let setting = with_ship("broken", 6_000.0, [Some(G1), None]);
    let mut core = new_game(&setting, 7);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    refused_unchanged(&mut broken(&core), Command::TakeOff, error());
    core.command(Command::TakeOff).unwrap();
    let land = Command::Land { site: id(CAMP) };
    refused_unchanged(&mut broken(&core), land, error());
}

/// [`SMALL`] with two moons of this radius and this amplitude of their ground, and a ship at its
/// camp.
fn huge_ship(name: &str, radius: &str, amplitude: &str) -> Setting {
    let huge = SMALL
        .replace("radius = 1_500.0", &format!("radius = {radius}"))
        .replace("amplitude = 200.0", &format!("amplitude = {amplitude}"))
        .replace("wavelength = 2_000.0", "wavelength = 1.0e308")
        .replace("kind = 'moon'", "kind = 'moon'\ngm = 1.0e300");
    let records = format!(
        "{huge}[[ship]]
id = 'auth:/rim/tern'
name = 'Tern'
site = '{CAMP}'
position = [-20.0, 0.0]
mass = 1_000.0
bays = 1
modules = ['engine']
[[module_kind]]
id = 'engine'
name = 'Engine'
role = 'engine'
mass = 1_000.0
price = 1
size = [1, 1, 1]
joins = ['front']
thrust = 6_000.0
"
    );
    setting_of(name, &records)
}

/// A small moon with rough ground can have ground above its arrival radius, 1.1 radii (issue 385).
/// A take-off from there ends at the floor of a flown ship, 2 percent of the radius above the
/// ground.
#[test]
fn a_take_off_from_ground_above_the_arrival_radius_ends_at_the_floor() {
    let rough =
        ship_records(6_000.0, [Some(G1), None]).replace("amplitude = 200.0", "amplitude = 700.0");
    let setting = setting_of("rough", &rough);
    let (seed, mut core) = (0..200)
        .map(|seed| (seed, new_game(&setting, seed)))
        .find(|(_, core)| from_centre(&wren(core).position) > 1.1 * 1_500.0)
        .expect("a seed with high ground under the ship");
    let stands = wren(&core).position;
    take_off(&mut core);
    let found = wren(&core).position;
    let expected = above(&stands, 0.02 * 1_500.0);
    assert!(
        distance(found.coordinates, expected.coordinates) < 1.0e-9,
        "{found:?} {expected:?}"
    );
    let replayed = replay(&setting, seed, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// A take-off needs the ground under the ship: where the terrain cannot be made, or where a changed
/// pack puts it farther than any number, it changes nothing.
#[test]
fn a_take_off_without_ground_under_the_ship_changes_nothing() {
    let setting = with_ship("no-ground", 6_000.0, [Some(G1), None]);
    let landed = |seed| {
        let mut core = new_game(&setting, seed);
        take_off(&mut core);
        land(&mut core, CAMP);
        core
    };
    let failed = || GenerateError::from("".parse::<PathId>().unwrap_err());
    let mut broken = with_other(&landed(7), "terrain", |_, _, _| {
        Err("".parse::<PathId>().unwrap_err().into())
    });
    let error = CommandError::Lookup(LookupError::Generate(failed()));
    refused_unchanged(&mut broken, Command::TakeOff, error);

    let huge = huge_ship("no-ground-huge", "1.2e308", "1.2e308");
    let mut there = (0..100)
        .find_map(|seed| {
            let save = landed(seed).save().unwrap();
            let (core, _) = Core::load(huge.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
            let ship = wren(&core).position;
            core.ground(&ship).unwrap().is_none().then_some(core)
        })
        .expect("a seed with no ground under the ship");
    refused_unchanged(&mut there, Command::TakeOff, CommandError::NoSuchPlace);
}

/// The arrival radius of a body this large is more than any number.
#[test]
fn a_take_off_to_no_place_changes_nothing() {
    let setting = huge_ship("huge-arrival", "1.7e308", "200.0");
    let mut core = new_game(&setting, 7);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    refused_unchanged(&mut core, Command::TakeOff, CommandError::NoSuchPlace);
}

/// On a body this large the ground of some places is farther than any number. A site there is
/// none for the ship: the one that it stands at, and one to land at.
#[test]
fn a_ship_neither_stands_nor_lands_where_no_number_reaches_the_ground() {
    let setting = huge_ship("huge-ground-ship", "1.2e308", "1.2e308");
    let games = || (0..100).filter_map(|seed| Core::new_game(setting.clone(), seed).ok());
    let mut core = games().find(|core| core.ship() == Ok(None)).unwrap();
    refused_unchanged(&mut core, Command::TakeOff, CommandError::NoShip);

    let land = || Command::Land {
        site: id(OTHER_CAMP),
    };
    let mut core = games()
        .filter(|core| core.ship() != Ok(None))
        .find_map(|mut core| {
            take_off(&mut core);
            teleport(&mut core, &at(MOONS[1], [0.0, 0.0, 1.5e308]));
            core.command(land()).is_err().then_some(core)
        })
        .unwrap();
    let error = CommandError::NoSuchSite(id(OTHER_CAMP));
    refused_unchanged(&mut core, land(), error);
}

#[test]
fn a_setting_without_a_ship_has_none_and_lists_no_kind_for_one() {
    let setting = setting_of("no-ship", SMALL);
    let mut core = new_game(&setting, 7);
    assert_eq!(core.ship(), Ok(None));
    assert_eq!(core.landing_sites(), Ok(vec![]));
    refused_unchanged(&mut core, Command::TakeOff, CommandError::NoShip);
    let land = Command::Land { site: id(CAMP) };
    refused_unchanged(&mut core, land, CommandError::NotAboard);
    assert!(!setting.entity_kinds().contains(&EntityKind::Ship));

    let setting = with_ship("kinds-ship", 6_000.0, [None, None]);
    let kinds = setting.entity_kinds();
    let ships = kinds.iter().filter(|kind| **kind == EntityKind::Ship);
    assert_eq!(ships.count(), 1);
}

#[test]
fn an_error_of_the_ship_says_what_is_wrong() {
    let body = id(PLANET);
    let site = id(AUTHORED);
    for (error, text) in [
        (
            CommandError::Aboard,
            "the player is aboard the ship".to_owned(),
        ),
        (
            CommandError::NotAboard,
            "the player is not aboard the ship".to_owned(),
        ),
        (CommandError::NoShip, "there is no ship".to_owned()),
        (
            CommandError::TooFarFromShip,
            "the ship is more than 15 m away".to_owned(),
        ),
        (
            CommandError::NoSuchSite(site.clone()),
            format!("{site} is no site of the body that the ship is at"),
        ),
        (
            CommandError::TooHeavy(body.clone()),
            format!("the ship is too heavy to lift off from {body}"),
        ),
    ] {
        assert_eq!(error.to_string(), text);
    }
}

/// The authored sites of the body, and the sites of the region below the ship.
#[test]
fn the_landing_sites_are_the_authored_ones_and_those_below() {
    let set = GeneratorSet::standard();
    let expected = |core: &Core| {
        let below = wren(core).position;
        let region = region_of(&QUIET, &below);
        let body = &below.body;
        let mut ids: Vec<_> = QUIET
            .sites(&set, 7, body, region)
            .unwrap()
            .unwrap()
            .into_iter()
            .map(|site| site.id)
            .collect();
        let prefix = format!("{body}/");
        let authored = QUIET.records(RecordType::Site).map(|(site, _)| site);
        ids.extend(authored.filter(|site| site.starts_with(&prefix)).map(id));
        ids.sort();
        ids.dedup();
        ids
    };
    let mut core = new_game(&QUIET, 7);
    let mut seen = BTreeSet::new();
    let check = |core: &Core, seen: &mut BTreeSet<PathId>| {
        let found = core.landing_sites().unwrap();
        let ids: Vec<_> = found.iter().map(|site| site.id.clone()).collect();
        assert_eq!(ids, expected(core));
        for site in found {
            assert!(matches!(site.kind, EntityKind::Site(_)));
            assert_eq!(entity(core, &site.id), Some(site.clone()));
            seen.insert(site.id);
        }
    };
    check(&core, &mut seen);
    take_off(&mut core);
    check(&core, &mut seen);
    // Over another region, a pole and another body.
    for place in [
        at(PLANET, [1.0e6, -2.0e6, -4.0e6]),
        at(PLANET, [0.0, 0.0, 5.0e6]),
        at(DEMO_MOON, [0.0, -2.0e6, 0.0]),
    ] {
        teleport(&mut core, &place);
        check(&core, &mut seen);
        for site in core.landing_sites().unwrap() {
            let mut other = new_game(&QUIET, 7);
            take_off(&mut other);
            teleport(&mut other, &place);
            land(&mut other, site.id.as_str());
        }
    }
    assert!(
        seen.iter().any(|site| site.layer() == Layer::Gen),
        "{seen:?}"
    );
}

proptest! {
    /// From any place above a moon, the poles included: down to any site of the region below,
    /// and straight up again from there.
    #[test]
    fn a_ship_lands_and_lifts_off_anywhere(
        direction in prop_oneof![
            any_direction(),
            Just([0.0, 0.0, 1.0]),
            Just([0.0, 0.0, -1.0]),
            Just([1.0, 1.0, 1.0]),
        ],
        height in 1.0..20_000.0_f64,
        pick in any::<prop::sample::Index>(),
    ) {
        static SETTING: LazyLock<Setting> =
            LazyLock::new(|| with_ship("anywhere", 1.0e5, [Some(G1), Some(G1)]));
        let mut core = new_game(&SETTING, 7);
        take_off(&mut core);
        let place = at(MOONS[0], unit(direction).map(|x| x * height));
        teleport(&mut core, &place);
        let below = region_of(&SETTING, &place);
        let set = GeneratorSet::standard();
        let sites = SETTING.sites(&set, 7, &id(MOONS[0]), below).unwrap().unwrap();
        prop_assume!(!sites.is_empty());
        let site = pick.get(&sites);
        land(&mut core, site.id.as_str());
        let stands = wren(&core).position;
        let terrain = terrain(&SETTING, 7, &id(MOONS[0]));
        let expected = placed(&SETTING, &terrain, &id(MOONS[0]), site, [0.0, 50.0]);
        prop_assert!(distance(stands.coordinates, expected.coordinates) < 1.0e-6);
        core.command(Command::TakeOff).unwrap();
        let up = arrival(&SETTING, &core, &stands);
        let found = wren(&core).position;
        prop_assert!(distance(found.coordinates, up.coordinates) < 1.0e-9);

        let replayed = replay(&SETTING, 7, core.facts()).unwrap();
        prop_assert_eq!(replayed.facts(), core.facts());
        prop_assert_eq!(replayed.state_hash(), core.state_hash());
    }
}

/// The wait of a take-off reaches the deadline of an open consult and a whole hour, so their
/// facts stand between it and the fact of the take-off.
#[test]
fn a_take_off_after_a_consult_replays_and_loads() {
    let mut core = new_game(&DEMO, 7);
    let market = entity(&core, &id(AUTHORED)).unwrap().position;
    teleport(&mut core, &market);
    let silent = FakeProvider::from_transcript(r#"[{"reply": "never"}]"#).unwrap();
    core.set_provider(Some(Box::new(silent)));
    wait(&mut core, HOUR - SEQUENCE);
    let market = id(MARKET);
    core.command(Command::ConsultNarrator { market }).unwrap();
    take_off(&mut core);
    let macros = |fact: &&Fact| matches!(fact.kind(), FactKind::Macro(_));
    assert!(core.facts().iter().rev().skip(1).take_while(macros).count() >= 2);

    let replayed = replay(&DEMO, 7, core.facts()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(all(&replayed), all(&core));
    let saved = core.save().unwrap();
    let (loaded, _) = Core::load(DEMO.clone(), &saved).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.save().unwrap(), saved);
}

/// The 30 minutes of a take-off reach the deadline of an open consult, so its outcome is an event
/// of the take-off. A landing can bring none: no consult is asked aboard, and a take-off reaches
/// the deadline of one that was asked before it, 10 game minutes after the consult.
#[test]
fn a_take_off_gives_the_outcome_of_a_consult() {
    use palimpsest_core::narrator::{NoAnswer, ShiftSource};

    let mut core = new_game(&DEMO, 7);
    let market = entity(&core, &id(AUTHORED)).unwrap().position;
    teleport(&mut core, &market);
    let silent = FakeProvider::from_transcript(r#"[{"reply": "never"}]"#).unwrap();
    core.set_provider(Some(Box::new(silent)));
    let market = id(MARKET);
    core.command(Command::ConsultNarrator { market }).unwrap();
    let events = take_off(&mut core);
    let late = ShiftSource::Fallback(NoAnswer::Late);
    assert!(
        matches!(
            &events[..],
            [Event::DemandShifted { source, .. }, Event::TimePassed { .. }, Event::TookOff]
                if *source == late
        ),
        "{events:?}"
    );
}

/// A log whose take-off or landing did not happen: without the wait before it, or with another
/// place.
#[test]
fn a_log_with_a_take_off_or_a_landing_that_did_not_happen_is_not_replayed() {
    let mut core = new_game(&QUIET, 7);
    take_off(&mut core);
    land(&mut core, AUTHORED);
    let facts = core.facts().to_vec();
    assert!(replay(&QUIET, 7, &facts).is_ok());
    let [_, wait_up, took_off, wait_down, set_down] = &facts[..] else {
        panic!("{facts:?}");
    };
    // The facts before `last`, and then these.
    let with = |before: usize, last: &[PlayerFact]| {
        let mut log = facts[..before].to_vec();
        for kind in last {
            let time = match log.last().map(Fact::kind) {
                Some(FactKind::Player(PlayerFact::Waited { duration })) => {
                    GameTime(log.last().unwrap().time().0 + duration.0)
                }
                _ => log.last().map_or(GameTime(0), Fact::time),
            };
            log.push(Fact::by_player(log.len() as u64, time, kind.clone()));
        }
        replay(&QUIET, 7, &log).map(drop)
    };
    let kind = |fact: &Fact| match fact.kind() {
        FactKind::Player(kind) => kind.clone(),
        other => panic!("{other:?}"),
    };
    let wrong = |seq: usize| Err(ReplayError::Fact { seq: seq as u64 });
    let short = waited(SEQUENCE - 1);
    let (up, down) = (kind(wait_up), kind(wait_down));
    let (took_off, set_down) = (kind(took_off), kind(set_down));
    assert_eq!(with(1, &[up.clone(), took_off.clone()]), Ok(()));
    assert_eq!(with(1, std::slice::from_ref(&took_off)), wrong(1));
    assert_eq!(with(1, &[short.clone(), took_off.clone()]), wrong(2));
    let PlayerFact::TookOff { to } = &took_off else {
        panic!("{took_off:?}");
    };
    let to = above(to, 1.0);
    assert_eq!(with(1, &[up, PlayerFact::TookOff { to }]), wrong(2));
    assert_eq!(with(3, &[down.clone(), set_down.clone()]), Ok(()));
    assert_eq!(with(3, std::slice::from_ref(&set_down)), wrong(3));
    assert_eq!(with(3, &[short, set_down.clone()]), wrong(4));
    let PlayerFact::SetDown {
        site,
        position,
        fuel,
    } = set_down
    else {
        panic!("{set_down:?}");
    };
    for (site, position, fuel) in [
        (site.clone(), above(&position, 1.0), fuel),
        (site.clone(), position.clone(), fuel - 1),
        (id(ANOMALY), position.clone(), fuel),
    ] {
        let other = PlayerFact::SetDown {
            site,
            position,
            fuel,
        };
        assert_eq!(with(3, &[down.clone(), other]), wrong(4));
    }
}

/// The tanks of a ship that the packs give are full.
#[test]
fn a_new_ship_has_the_fuel_of_all_its_tanks() {
    let records = format!(
        "{SMALL}[[ship]]
id = 'auth:/rim/tern'
name = 'Tern'
site = 'auth:/rim/lode/pebble/r0-3-3/site-1'
position = [-20.0, 0.0]
mass = 1_000.0
bays = 3
modules = ['tank', 'small', 'tank']
[[module_kind]]
id = 'tank'
name = 'Tank'
role = 'fuel-tank'
mass = 500.0
price = 1
size = [1, 1, 1]
joins = ['front']
fuel_capacity = 40
[[module_kind]]
id = 'small'
name = 'Small tank'
role = 'fuel-tank'
mass = 100.0
price = 1
size = [1, 1, 1]
joins = ['front']
fuel_capacity = 7
"
    );
    let core = new_game(&setting_of("tanks", &records), 7);
    assert_eq!(wren(&core).fuel, 87);
}

/// Speed is of the player's own motion, which a take-off ends: aboard they are at rest.
#[test]
fn a_jump_under_way_at_a_take_off_does_not_go_on_after_the_landing() {
    let mut core = new_game(&QUIET, 7);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    core.jump();
    for _ in 0..10 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert!(from_centre(&core.player().position) > from_centre(&to) + 0.3);
    core.command(Command::TakeOff).unwrap();
    land(&mut core, AUTHORED);
    let stands = core.player().position.clone();
    assert_eq!(core.step(), Ok(vec![]));
    assert_eq!(core.player().position, stands);
}

// -- generated systems in the game (docs/adr/0019-generated-systems.md) --------------------

/// The setting of the sample save golden/saves/v1-generated.jsonl: its realm has generated
/// systems.
static GENERATED: LazyLock<Setting> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("tests/fixtures/saves/v1-generated/setting.toml");
    Setting::load(&path).unwrap_or_else(|e| panic!("{e}"))
});

/// A generated system of that setting at seed 7, its first planet, which has air, and a small
/// moon of that.
const GEN_SYSTEM: &str = "gen:/rim/s0-1";
const GEN_PLANET: &str = "gen:/rim/s0-1/planet-1";
const GEN_MOON: &str = "gen:/rim/s0-1/planet-1-moon-1";

/// What the `system` generator gives for a system, at seed 7: the reference of these tests.
fn system_bodies(system: &str) -> Vec<SystemBody> {
    let params = Params::System {
        params: GENERATED.generator_params().system.clone(),
    };
    match GeneratorSet::standard().generate(7, &id(system), &params) {
        Ok(Content::System(bodies)) => bodies,
        other => panic!("{other:?}"),
    }
}

fn system_body(body: &str) -> SystemBody {
    let (system, _) = body.rsplit_once('/').unwrap();
    let found = system_bodies(system)
        .into_iter()
        .find(|made| made.id == id(body));
    found.unwrap()
}

fn shape_of(body: &SystemBody) -> palimpsest_core::generators::Body {
    palimpsest_core::generators::Body {
        radius: body.radius,
        region_grid: body.region_grid.unwrap(),
    }
}

/// What an hour on a body takes from someone whom nothing protects, in points of health: ADR 0022,
/// E1, written out again.
fn harm(body: &SystemBody) -> f64 {
    let e = body.environment;
    let past = |x: f64| x.max(0.0).ceil();
    past((10_000.0 - e.pressure * e.oxygen) * 120.0 / 10_000.0)
        + past(230.0 - e.temperature)
        + past(e.temperature - 320.0)
        + past(e.radiation * 1.0e5 - 1.0)
        + past((e.toxicity - 0.5) * 200.0)
}

/// The chances of `region` on a generated body: ADR 0019, D21, written out again.
fn chances_of(body: &SystemBody) -> RegionParams {
    let mut chances = GENERATED.generator_params().region.clone();
    let settlement = chances.settlement * ((500.0 - harm(body)).max(0.0) / 500.0);
    chances.ruin += chances.settlement - settlement;
    chances.settlement = settlement;
    chances
}

/// What the `region` generator gives for a region of a generated body, at seed 7.
fn region_sites(body: &SystemBody, region: Region) -> Vec<Site> {
    generated_sites_with(body, region, chances_of(body))
}

/// [`region_sites`] with these chances.
fn generated_sites_with(body: &SystemBody, region: Region, chances: RegionParams) -> Vec<Site> {
    let params = Params::Region {
        body: shape_of(body),
        params: chances,
    };
    let parent = body.id.child(&region.slot()).unwrap();
    match GeneratorSet::standard().generate(7, &parent, &params) {
        Ok(Content::Region(sites)) => sites,
        other => panic!("{other:?}"),
    }
}

/// The place of a site of a generated body, at the reference radius.
fn over(body: &SystemBody, site: &Site) -> Position {
    at(body.id.as_str(), site.direction.map(|x| x * body.radius))
}

/// The first generated settlement of a generated body, along a row of its regions.
fn generated_settlement(body: &SystemBody) -> Site {
    let grid = body.region_grid.unwrap().get();
    let row = (0..grid).map(|i| Region {
        face: 0,
        i,
        j: grid / 2,
    });
    let mut sites = row.flat_map(|region| region_sites(body, region));
    sites.find(|s| s.kind == SiteKind::Settlement).unwrap()
}

#[test]
fn a_generated_body_is_what_the_system_generator_makes() {
    let core = new_game(&GENERATED, 7);
    let mut made = system_bodies(GEN_SYSTEM);
    made.sort_by(|a, b| a.id.cmp(&b.id));
    let found = core.system(&id(GEN_SYSTEM));
    let ids: Vec<_> = found.iter().map(|body| &body.id).collect();
    assert_eq!(ids, made.iter().map(|body| &body.id).collect::<Vec<_>>());
    for (body, made) in found.iter().zip(&made) {
        assert_eq!(core.body(&made.id).as_ref(), Some(body), "{}", made.id);
        assert_eq!(body.radius, Some(made.radius));
        assert_eq!(body.region_grid, made.region_grid);
        assert_eq!(body.gm, Some(made.gm));
        assert_eq!(body.rotation, Some(made.rotation));
        assert_eq!(body.parent, made.parent);
        let parent = made
            .parent
            .as_ref()
            .map(|parent| system_body(parent.as_str()).gm);
        assert_eq!(body.orbit, made.orbit.zip(parent), "{}", made.id);
        assert_eq!(core.environment(&made.id), Some(made.environment));
    }
    // A moon, so that a parent is not always the star.
    assert_eq!(system_body(GEN_MOON).parent, Some(id(GEN_PLANET)));
}

/// A5 of #302.
#[test]
fn core_body_and_core_system_give_the_kind_of_each_authored_and_generated_body() {
    let mut found = BTreeSet::new();
    let demo = new_game(&DEMO, 7);
    let records: Vec<_> = DEMO.records(RecordType::Body).collect();
    for (name, record) in &records {
        let body = demo.body(&id(name)).unwrap();
        let said = record.get("kind").and_then(Value::as_str);
        assert_eq!(Some(body.kind.name()), said, "{name}");
        let system = id(name.rsplit_once('/').unwrap().0);
        assert!(demo.system(&system).contains(&body), "{name}");
        found.insert(("auth", body.kind.name()));
    }
    assert_eq!(found.len(), 3, "{found:?}");

    for seed in [7, 8] {
        let core = new_game(&GENERATED, seed);
        for system in ["gen:/rim/s0-1", "gen:/rim/s3-4", "gen:/rim/s15-15"] {
            let params = Params::System {
                params: GENERATED.generator_params().system.clone(),
            };
            let made = match GeneratorSet::standard().generate(seed, &id(system), &params) {
                Ok(Content::System(made)) => made,
                other => panic!("{other:?}"),
            };
            let bodies = core.system(&id(system));
            assert_eq!(bodies.len(), made.len(), "{system}");
            for made in made {
                let body = core.body(&made.id).unwrap();
                assert_eq!(body.kind, made.kind, "{}", made.id);
                assert!(bodies.contains(&body), "{}", made.id);
                found.insert(("gen", made.kind.name()));
            }
        }
    }
    assert_eq!(found.len(), 6, "{found:?}");
    for kind in [BodyKind::Star, BodyKind::Planet, BodyKind::Moon] {
        assert_eq!(BodyKind::from_name(kind.name()), Some(kind));
    }
    for other in ["", "Star", "station", "asteroid"] {
        assert_eq!(BodyKind::from_name(other), None, "{other:?}");
    }
}

/// A place of a body: any direction at any distance, and often a pole, the equator, an edge of a
/// face, the centre, or what is no number.
fn anywhere() -> impl Strategy<Value = [f64; 3]> {
    let way = prop_oneof![
        proptest::array::uniform3(-1.0..1.0),
        proptest::sample::select(vec![
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, -1.0, 1.0],
            [0.0; 3],
            [f64::NAN, 1.0, 0.0],
            [f64::INFINITY, 0.0, 0.0],
        ]),
    ];
    (way, -3.0..9.0)
        .prop_map(|(way, magnitude): ([f64; 3], f64)| way.map(|x| x * 10f64.powf(magnitude)))
}

proptest! {
    /// A8 of #302. The bodies are those of the demo's authored system and of a generated one,
    /// each with a star, and two IDs of no body.
    #[test]
    fn the_ground_under_many_places_is_that_under_each_alone(
        seed: u64,
        body: prop::sample::Index,
        places in vec(anywhere(), 0..12),
    ) {
        let core = new_game(&DEMO, seed);
        let systems = ["auth:/corrowan/dassery", "gen:/corrowan/s0-0"];
        let made = systems.into_iter().flat_map(|system| core.system(&id(system)));
        let gone = ["auth:/corrowan/dassery/gone", "gen:/corrowan/s0-0/planet-9"];
        let bodies: Vec<_> = made.map(|body| body.id).chain(gone.map(id)).collect();
        let body = body.get(&bodies);
        let alone: Vec<_> = places
            .iter()
            .map(|&coordinates| {
                let place = Position { body: body.clone(), coordinates };
                core.ground(&place).unwrap().map(|ground| ground.coordinates)
            })
            .collect();
        prop_assert_eq!(core.grounds(body, &places), Ok(alone), "{}", body);
    }
}

/// A standard generator, which counts its runs.
struct Counted {
    name: &'static str,
    runs: Rc<Cell<usize>>,
}

impl Generator for Counted {
    fn name(&self) -> &'static str {
        self.name
    }

    fn version(&self) -> u32 {
        1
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

/// R5 of #302.
#[test]
fn the_ground_under_many_places_makes_the_system_and_the_terrain_once() {
    let save = new_game(&DEMO, 7).save().unwrap();
    let [system, terrain] = [(); 2].map(|()| Rc::new(Cell::new(0)));
    let mut set = GeneratorSet::standard();
    for (name, runs) in [("system", &system), ("terrain", &terrain)] {
        let runs = runs.clone();
        set.insert(Box::new(Counted { name, runs }));
    }
    let core = Core::load_with(DEMO.clone(), set, &save).unwrap().0;
    let made = core.system(&id("gen:/corrowan/s0-0"));
    let generated = made.into_iter().find(|body| body.region_grid.is_some());
    let places: Vec<_> = (0..100).map(|k| [1.0e7, f64::from(k), 0.0]).collect();
    for (body, systems) in [(generated.unwrap().id, 1), (id(PLANET), 0)] {
        system.set(0);
        terrain.set(0);
        let found = core.grounds(&body, &places).unwrap();
        assert_eq!(found.iter().flatten().count(), places.len(), "{body}");
        assert_eq!((system.get(), terrain.get()), (systems, 1), "{body}");
    }
}

/// A query about animals makes the species and the system of a body once, and no species where
/// nothing can live. The animals of `nearby` are on the ground that it makes for the sites. The
/// core has the lines of the body from the query before, so they make no terrain again; where it
/// has none, as in the last case, they make it a second time.
#[test]
fn a_query_about_animals_makes_the_species_and_the_terrain_once() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs");
    let setting = Setting::load(&fixtures.join("wildlife/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let save = new_game(&setting, 7).save().unwrap();
    let runs = [(); 3].map(|()| Rc::new(Cell::new(0)));
    let mut set = GeneratorSet::standard();
    for (name, runs) in ["species", "terrain", "system"].into_iter().zip(&runs) {
        let runs = runs.clone();
        set.insert(Box::new(Counted { name, runs }));
    }
    let mut core = Core::load_with(setting, set, &save).unwrap().0;
    let made = |count: &dyn Fn()| {
        runs.iter().for_each(|runs| runs.set(0));
        count();
        runs.each_ref().map(|runs| runs.get())
    };
    for (body, systems) in [("auth:/rim/lode/anvil", 0), ("gen:/rim/s1-3/planet-2", 1)] {
        let above = Position {
            body: id(body),
            coordinates: [1_000.0, 12.0, 9.0],
        };
        let to = core.ground(&above).unwrap().unwrap();
        core.command(Command::Teleport { to: to.clone() }).unwrap();
        let near = core.nearby(300.0).unwrap();
        let animal = near.iter().find(|one| one.kind == EntityKind::Animal);
        let animal = animal.expect("an animal").id.clone();
        let region = core.region(&to).unwrap();
        let nearby = made(&|| drop(core.nearby(300.0).unwrap()));
        let entity = made(&|| drop(core.entity(&animal).unwrap().unwrap()));
        let herds = made(&|| drop(core.herds(&region).unwrap()));
        let once = [1, 1, systems];
        assert_eq!([nearby, entity, herds], [once, once, once], "{body}");
    }
    let above = Position {
        body: id("auth:/rim/lode/pebble"),
        coordinates: [1_000.0, 12.0, 9.0],
    };
    let to = core.ground(&above).unwrap().unwrap();
    core.command(Command::Teleport { to }).unwrap();
    assert_eq!(made(&|| drop(core.nearby(300.0).unwrap())), [0, 2, 0]);
}

/// Every planet and moon of the generated systems of [`GENERATED`] at seed 7.
fn generated_bodies() -> impl Iterator<Item = SystemBody> {
    let cells = (0..16).flat_map(|i| (0..16).map(move |j| format!("gen:/rim/s{i}-{j}")));
    let bodies = cells.flat_map(|system| system_bodies(&system));
    bodies.filter(|body| body.region_grid.is_some())
}

/// The sites that the core has in a region of a body, each with its kind.
fn sites_in(core: &Core, body: &PathId, region: Region) -> Vec<(PathId, EntityKind)> {
    let region = body.child(&region.slot()).unwrap();
    let sites = core.contents(&region).unwrap().into_iter();
    sites.map(|site| (site.id, site.kind)).collect()
}

/// Issue 298, A1.
#[test]
fn the_harshest_generated_body_has_no_settlement_and_a_harmless_one_the_settings_share() {
    let harshest = generated_bodies().max_by(|a, b| harm(a).total_cmp(&harm(b)));
    let harmless = generated_bodies().find(|body| harm(body) == 0.0);
    let core = new_game(&GENERATED, 7);
    // Of the four slots of each of 1,000 regions: the share with a settlement, and with a ruin.
    let shares = |body: &SystemBody| {
        let grid = body.region_grid.unwrap().get();
        let mut found = [0_u32; 2];
        for k in 0..1_000 {
            let (i, j) = (k % grid, k / grid);
            for (_, kind) in sites_in(&core, &body.id, Region { face: 0, i, j }) {
                found[0] += u32::from(kind == EntityKind::Site(SiteKind::Settlement));
                found[1] += u32::from(kind == EntityKind::Site(SiteKind::Ruin));
            }
        }
        found.map(|count| f64::from(count) / 4_000.0)
    };
    let chances = GENERATED.generator_params().region.clone();
    let harshest = harshest.unwrap();
    assert_eq!(core.ports(&harshest.id).unwrap(), []);
    let [settlements, ruins] = shares(&harshest);
    assert_eq!(settlements, 0.0);
    let all = chances.settlement + chances.ruin;
    assert!((ruins - all).abs() < 0.03, "{ruins}");
    let [settlements, ruins] = shares(&harmless.unwrap());
    let off = (settlements - chances.settlement).abs();
    assert!(off < 0.02, "{settlements}");
    assert!((ruins - chances.ruin).abs() < 0.03, "{ruins}");
}

/// Issue 298: one region of every generated body of [`GENERATED`] at seed 7, so of every
/// environment that these have.
#[test]
fn every_generated_body_has_the_sites_that_its_environment_gives() {
    let core = new_game(&GENERATED, 7);
    for body in generated_bodies() {
        let middle = body.region_grid.unwrap().get() / 2;
        let region = Region {
            face: 0,
            i: middle,
            j: middle,
        };
        let expected = region_sites(&body, region).into_iter();
        let expected: Vec<_> = expected
            .map(|site| (site.id, EntityKind::Site(site.kind)))
            .collect();
        let found = sites_in(&core, &body.id, region);
        assert_eq!(found, expected, "{}", body.id);
        // With the setting's chances there would be the same sites, and only settlements turn.
        let was = generated_sites_with(&body, region, GENERATED.generator_params().region.clone());
        assert_eq!(found.len(), was.len(), "{}", body.id);
        for ((id, kind), was) in found.into_iter().zip(was) {
            assert_eq!(id, was.id);
            let turned =
                was.kind == SiteKind::Settlement && kind == EntityKind::Site(SiteKind::Ruin);
            assert!(turned || kind == EntityKind::Site(was.kind), "{id}");
            let site = entity(&core, &id).unwrap();
            let apart = distance(unit(site.position.coordinates), was.direction);
            assert!(apart < 1e-9, "{id}");
        }
    }
}

/// Issue 298, A2: what harms on a body of a pack does not change its chances.
#[test]
fn a_body_of_a_pack_keeps_the_settings_chances_however_it_harms() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1");
    let records = include_str!("fixtures/saves/v1/pack/records/world.toml");
    let deadly = "environment = { pressure = 0.0, oxygen = 0.0, temperature = 2000.0, \
                  radiation = 1.0, toxicity = 1.0 }";
    let records = records.replacen("region_grid", &format!("{deadly}\nregion_grid"), 1);
    let path = root.join("setting.toml");
    let setting = Setting::load_with_text(&path, "pack", "records/world.toml", &records);
    let harsh = setting.unwrap_or_else(|e| panic!("{e}"));
    for (setting, body) in [
        (&harsh, "auth:/rim/lode/pebble"),
        (&DEMO, PLANET),
        (&DEMO, "auth:/corrowan/dassery/pellerby"),
    ] {
        let core = new_game(setting, 7);
        let mut settlements = 0;
        for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))) {
            let region = Region { face: 0, i, j };
            let found = sites_in(&core, &id(body), region);
            for site in generated_sites(setting, 7, &id(body), region) {
                let authored = format!("auth:/{}", site.id.path());
                if setting.record(RecordType::Site, &authored).is_none() {
                    let kind = EntityKind::Site(site.kind);
                    settlements += u32::from(site.kind == SiteKind::Settlement);
                    assert!(found.contains(&(site.id.clone(), kind)), "{}", site.id);
                }
            }
        }
        assert!(settlements > 0, "{body}");
    }
}

#[test]
fn a_generated_body_has_its_sites_and_what_is_in_them() {
    let body = system_body(GEN_PLANET);
    let site = generated_settlement(&body);
    let buildings = generated_buildings(&GENERATED, 7, &site.id, site.kind);
    let residents = generated_residents(&GENERATED, 7, &site.id, &buildings);
    assert!(!buildings.is_empty() && !residents.is_empty());

    let mut core = new_game(&GENERATED, 7);
    teleport(&mut core, &over(&body, &site));
    let near: BTreeMap<_, _> = core
        .nearby(body.radius * 0.001)
        .unwrap()
        .into_iter()
        .map(|found| (found.id.clone(), found))
        .collect();
    let made = contents(&buildings)
        .into_iter()
        .map(|(id, kind, _)| (id, kind));
    let residents = residents
        .into_iter()
        .map(|resident| (resident.id, EntityKind::Resident));
    let settlement = (site.id.clone(), EntityKind::Site(site.kind));
    for (id, kind) in std::iter::once(settlement).chain(made).chain(residents) {
        let found = entity(&core, &id).unwrap_or_else(|| panic!("no {id}"));
        assert_eq!(found.kind, kind, "{id}");
        assert_eq!(near.get(&id), Some(&found), "{id}");
        // Everything of a site is on the ground.
        let ground = core.ground(&found.position).unwrap().unwrap();
        let off = distance(ground.coordinates, found.position.coordinates);
        assert!(off < 1e-3, "{id} is {off} m off the ground");
    }
}

/// Every slot that the `system` generator can fill, and some that it cannot.
fn body_slot() -> impl Strategy<Value = String> {
    // Slot 0 and the ones after the last are of no planet and no moon.
    let planet = (0..10_u32).prop_map(|k| format!("planet-{k}"));
    let moon = (1..9_u32, 0..6_u32).prop_map(|(k, m)| format!("planet-{k}-moon-{m}"));
    let other = prop_oneof![Just("star"), Just("pebble"), Just("s0-0")].prop_map(String::from);
    prop_oneof![planet, moon, other]
}

proptest! {
    /// Issue 290: a generated system is in the game only in a cell that its realm has and where
    /// no pack has a system, with the bodies that the generator gives it.
    #[test]
    fn a_generated_body_is_there_only_in_a_system_that_the_realm_has(
        seed: u64,
        // 0 is a realm without generated systems.
        grid in 0..5_u32,
        (i, j) in (0..4_u32, 0..4_u32),
        slot in body_slot(),
        authored in proptest::bool::weighted(0.25),
        authored_body: bool,
        planet_chance in prop_oneof![Just(0.0), Just(0.6), Just(1.0)],
        direction in prop_oneof![any_direction(), any::<[f64; 3]>(), Just([0.0; 3])],
        region_site in 1..3_u32,
    ) {
        let mut records = format!(
            "{SMALL}[[generator_params]]
id = 'system'
params.planet_chance = {planet_chance:?}
"
        );
        if grid > 0 {
            let named = "name = 'Rim'\n";
            records = records.replace(named, &format!("{named}system_grid = {grid}\n"));
        }
        let system = format!("rim/s{i}-{j}");
        if authored {
            records += &format!("[[system]]\nid = 'auth:/{system}'\nname = 'Own'\n");
            if authored_body {
                records += &format!(
                    "[[body]]
id = 'auth:/{system}/pebble'
name = 'Own moon'
kind = 'moon'
radius = 1_500.0
region_grid = 5
"
                );
            }
        }
        let setting = setting_of("cells", &records);
        let mut core = new_game(&setting, seed);

        let generated = id(&format!("gen:/{system}"));
        let exists = i < grid && j < grid && !authored;
        let made = if exists {
            let params = Params::System { params: setting.generator_params().system.clone() };
            match GeneratorSet::standard().generate(seed, &generated, &params) {
                Ok(Content::System(made)) => made,
                other => panic!("{other:?}"),
            }
        } else {
            Vec::new()
        };
        prop_assert_eq!(core.system(&generated).len(), made.len());
        // An authored system has its own bodies, and no other.
        let own = core.system(&id(&format!("auth:/{system}")));
        prop_assert_eq!(own.len(), usize::from(authored && authored_body));

        let body = id(&format!("gen:/{system}/{slot}"));
        let found = made.iter().find(|one| one.id == body);
        prop_assert_eq!(core.body(&body).map(|one| one.id), found.map(|one| one.id.clone()));
        prop_assert_eq!(core.environment(&body), found.map(|one| one.environment));

        // Issue 379: wildlife is where a body is and has regions.
        let habitat = found.filter(|one| one.region_grid.is_some());
        let made_there = habitat.map(|one| wildlife(&setting, seed, &body, one.environment));
        let species = made_there.map_or_else(Vec::new, |made| made.species);
        prop_assert_eq!(core.species(&body), Ok(species));
        let biome = habitat.and_then(|one| {
            let params = Params::Terrain {
                body: shape_of(one),
                params: setting.generator_params().terrain.clone(),
            };
            let terrain = match GeneratorSet::standard().generate(seed, &body, &params) {
                Ok(Content::Terrain(terrain)) => terrain,
                other => panic!("{other:?}"),
            };
            let kind = BiomeKind::at(direction, terrain.height(unit(direction)))?;
            Some(Biome::new(kind, &one.environment))
        });
        prop_assert_eq!(core.biome(&body, direction), Ok(biome));

        // And a site is one to go to where the region generator puts it. The player is on
        // another body and no line runs, so there is no way there. A pack's own `pebble` has
        // generated sites too.
        let own_pebble = authored && authored_body && slot == "pebble";
        let region = body.child("r0-0-0").unwrap();
        let site = region.child(&format!("site-{region_site}")).unwrap();
        let shape = if own_pebble {
            setting.body(&format!("auth:/{system}/pebble"))
        } else {
            habitat.map(shape_of)
        };
        let there = shape.is_some_and(|shape| {
            let parent = if own_pebble {
                id(&format!("auth:/{system}/pebble/r0-0-0"))
            } else {
                region.clone()
            };
            let params = Params::Region {
                body: shape,
                params: setting.generator_params().region.clone(),
            };
            match GeneratorSet::standard().generate(seed, &parent, &params) {
                Ok(Content::Region(sites)) => sites.iter().any(|one| one.id == site),
                other => panic!("{other:?}"),
            }
        });
        let refused = if there {
            TripError::NoWay(site.clone())
        } else {
            TripError::NoSuchSite(site.clone())
        };
        prop_assert_eq!(core.trip(&site), Err(refused));

        let to = Position { body: body.clone(), coordinates: [1.0, 2.0e7, -3.0] };
        let before = state(&core);
        let result = core.command(Command::Teleport { to: to.clone() });
        // The star has no regions, so nobody can be on it.
        if found.is_some_and(|one| one.region_grid.is_some()) {
            prop_assert_eq!(result, Ok(vec![Event::PlayerMoved { to }]));
        } else {
            prop_assert_eq!(result, Err(CommandError::NoSuchBody(body)));
            prop_assert_eq!(state(&core), before);
        }
    }
}

/// Where the `galaxy` generator puts the system of a cell of the realm of [`GENERATED`], with the
/// realm of the pack as the parent.
fn galaxy_place(seed: u64, cell: SystemCell) -> [f64; 3] {
    let params = Params::Galaxy {
        grid: GENERATED.system_grid("auth:/rim").unwrap(),
        cell,
        params: GENERATED.generator_params().galaxy.clone(),
    };
    match GeneratorSet::standard().generate(seed, &id("auth:/rim"), &params) {
        Ok(Content::Galaxy(system)) => system.position,
        other => panic!("{other:?}"),
    }
}

/// Issue 290: the parent of `galaxy` is the realm that the pack has, not one in the generated
/// layer, although the system that it makes is generated.
#[test]
fn a_generated_system_is_where_the_galaxy_generator_puts_it_under_its_realm() {
    for seed in [7, 8] {
        let core = new_game(&GENERATED, seed);
        for (i, j) in [(0, 0), (0, 1), (15, 15), (3, 11)] {
            let place = galaxy_place(seed, SystemCell { i, j });
            let system = id(&format!("gen:/rim/s{i}-{j}"));
            assert_eq!(core.system_position(&system), Ok(Some(place)), "{system}");
        }
        for other in [
            "gen:/rim/s0-16",
            "gen:/rim/s16-0",
            "gen:/rim/s00-1",
            "gen:/rim",
            "gen:/rim/s0-1/planet-1",
            "gen:/other/s0-1",
            "auth:/rim/s0-1",
            "auth:/rim/lode",
            "gen:/rim/lode",
        ] {
            assert_eq!(core.system_position(&id(other)), Ok(None), "{other}");
        }
    }
    // The demo's first realm has generated systems, and its second has none.
    let demo = new_game(&DEMO, 7);
    let first = demo.system_position(&id("gen:/corrowan/s0-0"));
    assert!(matches!(first, Ok(Some(_))), "{first:?}");
    assert_eq!(demo.system_position(&id("gen:/ullendry/s0-0")), Ok(None));
}

/// A generator of another version that only fails, by the name of one that it replaces.
struct Fails(&'static str);

impl Generator for Fails {
    fn name(&self) -> &'static str {
        self.0
    }

    fn version(&self) -> u32 {
        2
    }

    fn generate(&self, _: u64, _: &PathId, _: &Params) -> Result<Content, GenerateError> {
        Err("no path".parse::<PathId>().unwrap_err().into())
    }
}

fn failing(name: &'static str) -> (GeneratorSet, GenerateError) {
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(Fails(name)));
    let error = "no path".parse::<PathId>().unwrap_err().into();
    (set, error)
}

/// The lamp that the pack of the sample save v1.jsonl has in its camp.
const LAMP_OF_CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";

/// Teleports to the lamp of the camp and takes it.
fn take_the_lamp(core: &mut Core) -> PathId {
    let lamp = id(LAMP_OF_CAMP);
    let to = entity(core, &lamp).unwrap().position;
    teleport(core, &to);
    core.command(Command::Take { item: lamp.clone() }).unwrap();
    lamp
}

/// Issue 290: an error of a replaced generator is not a body that is gone.
#[test]
fn a_failing_system_generator_is_an_error_and_no_missing_body() {
    let body = system_body(GEN_PLANET);
    let site = generated_settlement(&body);
    let start = new_game(&GENERATED, 7).player().position.clone();
    let there = over(&body, &site);

    // The player stands on a generated body.
    let mut core = new_game(&GENERATED, 7);
    teleport(&mut core, &there);
    let (set, error) = failing("system");
    let load = Core::load_with(GENERATED.clone(), set, &core.save().unwrap());
    assert_eq!(load.err(), Some(LoadError::Generate(error.clone())));

    // Only something that they dropped is on one.
    let mut core = new_game(&GENERATED, 7);
    let lamp = take_the_lamp(&mut core);
    teleport(&mut core, &there);
    core.command(Command::Drop { item: lamp }).unwrap();
    teleport(&mut core, &start);
    let (set, _) = failing("system");
    let load = Core::load_with(GENERATED.clone(), set, &core.save().unwrap());
    assert_eq!(load.err(), Some(LoadError::Generate(error.clone())));

    // Nothing is on one, so the game loads. A way there is refused.
    let core = new_game(&GENERATED, 7);
    let (set, _) = failing("system");
    let (mut core, _) = Core::load_with(GENERATED.clone(), set, &core.save().unwrap()).unwrap();
    let before = state(&core);
    let teleport = Command::Teleport { to: there.clone() };
    let refused = Err(CommandError::Lookup(LookupError::Generate(error.clone())));
    assert_eq!(core.command(teleport), refused);
    assert_eq!(state(&core), before);
    assert_eq!(
        core.ground(&there),
        Err(LookupError::Generate(error.clone()))
    );
    let system = id(GEN_SYSTEM);
    assert!(core.system(&system).is_empty());
    // Issue 379.
    assert_eq!(core.species(&there.body), Err(error.clone()));
    assert_eq!(core.biome(&there.body, [1.0, 0.0, 0.0]), Err(error.clone()));
    let refused = TripError::Lookup(LookupError::Generate(error.clone()));
    assert_eq!(core.trip(&site.id), Err(refused));

    let (set, _) = failing("galaxy");
    let (core, _) = Core::load_with(GENERATED.clone(), set, &core.save().unwrap()).unwrap();
    assert_eq!(
        core.system_position(&system),
        Err(LookupError::Generate(error))
    );
}

/// A `system` generator of another version, which makes only the stars.
struct OnlyStars;

impl Generator for OnlyStars {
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
        bodies.truncate(1);
        Ok(Content::System(bodies))
    }
}

/// Issue 290: a generated body that a new version of `system` no longer makes is as one that a
/// pack has removed (docs/adr/0006-save-format.md, "A save in a changed world").
#[test]
fn a_save_on_a_generated_body_that_is_gone_loads_with_a_report() {
    let body = system_body(GEN_PLANET);
    let there = over(&body, &generated_settlement(&body));
    let start = new_game(&GENERATED, 7).player().position.clone();
    let mut core = new_game(&GENERATED, 7);
    let lamp = take_the_lamp(&mut core);
    teleport(&mut core, &there);
    core.command(Command::Drop { item: lamp.clone() }).unwrap();
    let dropped = entity(&core, &lamp).unwrap();
    let save = core.save().unwrap();

    let mut set = GeneratorSet::standard();
    set.insert(Box::new(OnlyStars));
    let (mut core, report) = Core::load_with(GENERATED.clone(), set, &save).unwrap();
    let changed = Difference::Generator {
        name: "system".to_owned(),
        saved: Some(1),
        here: Some(2),
    };
    let player = Difference::PlayerBody {
        body: there.body.clone(),
    };
    let item = Difference::ItemParent {
        item: lamp.clone(),
        saved: dropped.parent,
        here: None,
    };
    assert_eq!(report.differences, [changed, player, item]);
    assert_eq!(core.body(&there.body), None);
    assert_eq!(core.environment(&there.body), None);
    assert_eq!(core.ground(&there), Ok(None));
    let missing = CommandError::NoSuchItem(lamp.clone());
    refused_unchanged(&mut core, Command::Take { item: lamp }, missing);
    let missing = CommandError::NoSuchBody(there.body.clone());
    assert_eq!(core.step(), Err(missing));
    teleport(&mut core, &start);
    assert!(!core.nearby(100.0).unwrap().is_empty());
}

/// Issue 290, R1: walking and the sky on a generated body.
#[test]
fn a_player_walks_on_a_generated_moon_and_sees_its_sky() {
    let moon = system_body(GEN_MOON);
    let planet = system_body(GEN_PLANET);
    let mut core = new_game(&GENERATED, 7);
    let up = unit([1.0, 2.0, 3.0]);
    let over = at(GEN_MOON, up.map(|x| x * moon.radius));
    let ground = core.ground(&over).unwrap().unwrap();
    teleport(&mut core, &ground);
    let gravity = moon.gm / (moon.radius * moon.radius);
    assert!((core.gravity().unwrap() / gravity - 1.0).abs() < 1e-12);

    core.set_move_input([1.0, 0.0], 0.0);
    quiet_steps(&mut core, 120);
    let walked = core.player().position.clone();
    // Below the least speed there is none: 4 * sqrt(0.379 / 6) is under 1.5 m/s.
    assert!((along_ground(&ground, &walked) - 3.0).abs() < 0.05);
    let stands = core.ground(&walked).unwrap().unwrap();
    assert!(distance(stands.coordinates, walked.coordinates) < 1e-6);

    let sky = core.sky().unwrap();
    let seen: Vec<_> = sky.iter().map(|one| one.body.clone()).collect();
    let others: Vec<_> = core
        .system(&id(GEN_SYSTEM))
        .into_iter()
        .map(|b| b.id)
        .collect();
    let others: Vec<_> = others.into_iter().filter(|b| *b != moon.id).collect();
    assert_eq!(seen, others);
    // The angular radius of the planet that the moon goes round is between what the two ends of
    // the moon's orbit give.
    let orbit = moon.orbit.unwrap();
    let found = sky.iter().find(|one| one.body == planet.id).unwrap();
    let ends = [1.0, -1.0].map(|side| {
        let far = orbit.semi_major_axis * (1.0 + side * orbit.eccentricity) + side * moon.radius;
        (planet.radius / far).asin()
    });
    let radius = found.angular_radius;
    assert!(ends[0] <= radius && radius <= ends[1], "{radius} {ends:?}");
}

/// Issue 290, R1: residents of a generated body follow the hours that its star gives.
#[test]
fn a_resident_of_a_generated_body_follows_the_hours_of_its_star() {
    let body = system_body(GEN_PLANET);
    let site = generated_settlement(&body);
    let buildings = generated_buildings(&GENERATED, 7, &site.id, site.kind);
    let residents = generated_residents(&GENERATED, 7, &site.id, &buildings);
    let mut core = new_game(&GENERATED, 7);
    // In a building, where the planet does not harm: outdoors the player dies in this test.
    let shelter = entity(&core, &buildings[0].id).unwrap().position;
    teleport(&mut core, &shelter);

    let shape = shape_of(&body);
    let surface = Frame::surface(Region::at(site.direction, shape.region_grid), shape).unwrap();
    let star = body.id.as_str().rsplit_once('/').unwrap().0.to_owned() + "/star";
    let seconds = body.rotation.period / 24.0;
    let mut checked = BTreeSet::new();
    // Over more than one day of the planet.
    for _ in 0..12 {
        wait(&mut core, (3.0 * seconds) as u64 * GameTime::SECOND.0);
        let sky = core.sky().unwrap();
        let star = sky.iter().find(|one| one.body == id(&star)).unwrap();
        let [end, start] = [star.direction, [0.0; 3]].map(|at| surface.to_parent(at));
        let to_star = [0, 1, 2].map(|k| end[k] - start[k]);
        let longitude = |way: [f64; 3]| way[1].atan2(way[0]).to_degrees();
        let hour = 12.0 + (longitude(site.direction) - longitude(to_star)) / 15.0;
        let hour = hour.rem_euclid(24.0);
        for resident in &residents {
            let start = f64::from(resident.shift_start);
            let end = start + f64::from(resident.shift_length);
            // Not near the start or the end of the shift, when they are on their way.
            if (hour - start).abs() < 0.5 || (hour - end).abs() < 0.5 {
                continue;
            }
            let (parent, _) = scheduled(&site.id, &buildings, resident, (hour, seconds));
            let found = entity(&core, &resident.id).unwrap();
            assert_eq!(found.parent, parent, "{} at {hour}", resident.id);
            checked.insert(parent == resident.work);
        }
    }
    // Some were at home and some at work.
    assert_eq!(checked, BTreeSet::from([false, true]));
}

/// [`GENERATED`] and a suit in the hut of the camp where a game starts.
fn suited() -> Setting {
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("core-api-suit-{}", process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    // Copies, as a setting has its packs relative to its file.
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    for name in ["v1", "v1-ship", "v1-generated"] {
        let (from, to) = (fixtures.join(name).join("pack"), dir.join(name));
        fs::create_dir_all(to.join("records")).unwrap();
        fs::copy(from.join("pack.toml"), to.join("pack.toml")).unwrap();
        for file in fs::read_dir(from.join("records")).unwrap() {
            let file = file.unwrap();
            fs::copy(file.path(), to.join("records").join(file.file_name())).unwrap();
        }
    }
    let setting = "id = 'scratch'\npacks = ['v1', 'v1-ship', 'v1-generated', 'pack']";
    fs::write(dir.join("setting.toml"), setting).unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'suit'\nversion = '1.0.0'").unwrap();
    let records = "[[item_kind]]\nid = 'suit'\nname = 'Suit'\n\
                   protects = ['oxygen', 'temperature', 'radiation', 'toxins']\n\
                   [[item]]\nid = 'auth:/rim/lode/pebble/r0-3-3/site-1/hut/suit'\n\
                   kind = 'suit'\nposition = [2.0, -1.0]\n";
    fs::write(dir.join("pack/records/a.toml"), records).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// Issue 290: the ship lands at a generated site of a generated body and takes off from it.
#[test]
fn a_ship_lands_on_a_generated_body_and_takes_off_from_it() {
    let moon = system_body(GEN_MOON);
    // With a suit: a take-off from the moon, beside the ship, would kill the player without one.
    let mut core = new_game(&suited(), 7);
    let suit = id("auth:/rim/lode/pebble/r0-3-3/site-1/hut/suit");
    let lies = entity(&core, &suit).unwrap().position;
    teleport(&mut core, &lies);
    core.command(Command::Take { item: suit }).unwrap();
    take_off(&mut core);
    teleport(&mut core, &at(GEN_MOON, [0.0, 0.0, moon.radius + 2_000.0]));
    let sites = core.landing_sites().unwrap();
    let region = core.region(&core.player().position).unwrap();
    let ids: Vec<_> = sites.iter().map(|site| site.id.clone()).collect();
    assert!(!ids.is_empty() && ids.iter().all(|site| site.layer() == Layer::Gen));
    assert!(
        ids.iter()
            .all(|site| site.as_str().starts_with(&format!("{region}/")))
    );
    let site = ids[0].clone();
    land(&mut core, site.as_str());
    let stands = wren(&core);
    assert_eq!(stands.site, Some(site));
    assert_eq!(stands.position, core.player().position);
    assert_eq!(stands.position.body, moon.id);
    let given = core.entity(&stands.id).unwrap().map(|ship| ship.kind);
    assert_eq!(given, Some(EntityKind::Ship));
    core.command(Command::TakeOff).unwrap();
    assert_eq!(wren(&core).site, None);
}

/// Issue 290: a thrown item lands on a generated body and stays there.
#[test]
fn an_item_thrown_on_a_generated_body_lands_and_stays() {
    let moon = system_body(GEN_MOON);
    let mut core = new_game(&GENERATED, 7);
    let lamp = take_the_lamp(&mut core);
    let over = at(GEN_MOON, [moon.radius, 0.0, 0.0]);
    let ground = core.ground(&over).unwrap().unwrap();
    teleport(&mut core, &ground);
    throw(&mut core, &lamp, 1.0, 0.5);
    flight(&mut core, &lamp);
    let lies = entity(&core, &lamp).unwrap();
    assert_eq!(lies.position.body, moon.id);
    assert!(along_ground(&ground, &lies.position) > 10.0);
    let (again, report) = Core::load(GENERATED.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(report.differences, []);
    assert_eq!(entity(&again, &lamp), Some(lies));
}

/// What the editors' preview asks: the radius and the regions of any body of a game.
#[test]
fn a_setting_gives_the_shape_of_every_body_of_a_game() {
    let set = GeneratorSet::standard();
    let shape = |seed, body: &str| GENERATED.body_in_game(&set, seed, &id(body));
    let authored = "auth:/rim/lode/pebble";
    assert_eq!(shape(7, authored), Ok(GENERATED.body(authored)));
    assert_eq!(
        shape(7, GEN_MOON),
        Ok(Some(shape_of(&system_body(GEN_MOON))))
    );
    // At seed 8 no body fills that slot.
    assert_ne!(shape(8, GEN_MOON), shape(7, GEN_MOON));
    let star = "gen:/rim/s0-1/star";
    for no_regions in [star, "gen:/rim/s0-1/planet-2", "gen:/rim/lode/pebble"] {
        assert_eq!(shape(7, no_regions), Ok(None), "{no_regions}");
    }
}

/// The `system` generator, which counts how often it runs.
struct Counts(Rc<Cell<u32>>);

impl Generator for Counts {
    fn name(&self) -> &'static str {
        "system"
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        self.0.set(self.0.get() + 1);
        GeneratorSet::standard().generate(world_seed, parent, params)
    }
}

/// Issue 290: a view of the world makes a generated system once, however many of its bodies a
/// query reads through it, and nothing of it is kept for the next query.
#[test]
fn a_view_of_the_world_makes_a_generated_system_once_and_keeps_it_for_no_other() {
    let runs = Rc::new(Cell::new(0));
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(Counts(runs.clone())));
    let save = new_game(&GENERATED, 7).save().unwrap();
    let (mut core, _) = Core::load_with(GENERATED.clone(), set, &save).unwrap();
    let moon = system_body(GEN_MOON);
    let ground = core.ground(&at(GEN_MOON, [moon.radius, 0.0, 0.0]));
    teleport(&mut core, &ground.unwrap().unwrap());
    let grid = moon.region_grid.unwrap();
    let region = Region::at(core.player().position.coordinates, grid);
    let site = region_sites(&moon, region).swap_remove(0).id;
    // Issue 379 adds the last three.
    for query in [
        "sky", "sky", "body", "gravity", "nearby", "species", "biome", "trip",
    ] {
        runs.set(0);
        match query {
            "sky" => assert!(!core.sky().unwrap().is_empty()),
            "body" => assert!(core.body(&moon.id).is_some()),
            "gravity" => assert!(core.gravity().is_ok()),
            "nearby" => assert!(core.nearby(100.0).is_ok()),
            "species" => assert!(core.species(&moon.id).is_ok()),
            "biome" => assert!(core.biome(&moon.id, [1.0, 0.0, 0.0]).unwrap().is_some()),
            _ => assert!(core.trip(&site).is_ok()),
        }
        assert_eq!(runs.get(), 1, "{query}");
    }
}

/// Issue 290: a landing that a generated body refuses changes nothing.
#[test]
fn a_ship_does_not_land_on_a_heavy_generated_planet_or_at_a_missing_site() {
    let planet = system_body(GEN_PLANET);
    let moon = system_body(GEN_MOON);
    let mut core = new_game(&GENERATED, 7);
    take_off(&mut core);
    teleport(
        &mut core,
        &at(GEN_PLANET, [0.0, 0.0, planet.radius + 9_000.0]),
    );
    let site = core.landing_sites().unwrap().remove(0).id;
    let heavy = CommandError::TooHeavy(planet.id);
    refused_unchanged(&mut core, Command::Land { site: site.clone() }, heavy);
    // The moon has neither the site of the planet nor a `site-99` in this region.
    teleport(&mut core, &at(GEN_MOON, [0.0, 0.0, moon.radius + 2_000.0]));
    let region = core.region(&core.player().position).unwrap();
    for site in [site, region.child("site-99").unwrap()] {
        let missing = CommandError::NoSuchSite(site.clone());
        refused_unchanged(&mut core, Command::Land { site }, missing);
    }
}

// -- wildlife and trips on generated bodies (#379) ------------------------------------------

/// What the `species` generator gives for a body with this environment.
fn wildlife(setting: &Setting, seed: u64, body: &PathId, environment: Environment) -> Wildlife {
    let params = Params::Species {
        environment,
        params: setting.generator_params().species.clone(),
    };
    match GeneratorSet::standard().generate(seed, body, &params) {
        Ok(Content::Species(wildlife)) => wildlife,
        other => panic!("{other:?}"),
    }
}

/// A generated planet of [`GENERATED`] at seed 7 with air and a temperature that a species can
/// live in. [`GEN_PLANET`] is too hot.
const GEN_WILD: &str = "gen:/rim/s1-1/planet-4";

/// Issue 379, A1: a generated body has the species and the biomes of the environment that
/// `system` gave it. One without air has biomes and no species.
#[test]
fn a_generated_body_has_species_and_a_biome_on_land() {
    let core = new_game(&GENERATED, 7);
    for (name, has_air) in [(GEN_WILD, true), (GEN_MOON, false)] {
        let body = system_body(name);
        let expected = wildlife(&GENERATED, 7, &body.id, body.environment);
        assert_eq!(expected.species.is_empty(), !has_air, "{name}");
        assert_eq!(core.species(&body.id), Ok(expected.species), "{name}");

        let up = unit([1.0, 2.0, 3.0]);
        let over = at(name, up.map(|x| x * body.radius));
        let ground = core.ground(&over).unwrap().unwrap();
        let kind = BiomeKind::at(up, from_centre(&ground) - body.radius).unwrap();
        let biome = Biome::new(kind, &body.environment);
        assert_eq!(core.biome(&body.id, up), Ok(Some(biome)), "{name}");
    }

    // With air and without regions it has none, as a body of a pack has none then.
    let bare = with_other(&core, "system", |seed, parent, params| {
        let made = GeneratorSet::standard().generate(seed, parent, params)?;
        let Content::System(mut bodies) = made else {
            panic!("{made:?}");
        };
        bodies.iter_mut().for_each(|body| body.region_grid = None);
        Ok(Content::System(bodies))
    });
    assert_eq!(bare.species(&id(GEN_WILD)), Ok(vec![]));
}

/// How long a walk on a generated body takes, in time units (ADR 0008, D5 and ADR 0021, D13):
/// 4 m/s at 6 m/s^2 or more, less with the root of a lower gravity, and at least 1.5 m/s.
fn walked(body: &SystemBody, from: [f64; 3], to: [f64; 3]) -> f64 {
    let gravity = body.gm / (body.radius * body.radius);
    let speed = (4.0 * (gravity / 6.0).sqrt()).clamp(1.5, 4.0);
    let dot: f64 = (0..3).map(|k| from[k] * to[k]).sum();
    let cross = [1, 2, 0].map(|k| from[k] * to[(k + 1) % 3] - from[(k + 1) % 3] * to[k]);
    let angle = distance(cross, [0.0; 3]).atan2(dot);
    angle * body.radius / speed * (60 * STEP) as f64
}

proptest! {
    /// Issue 379, A2: on any generated body with regions, the trip from a generated site to one
    /// of its region or of the next one is a walk, or nothing to the same one, and a site that is
    /// not there is refused.
    #[test]
    fn a_trip_between_two_sites_of_a_generated_body_is_a_walk(
        seed in any::<u64>(),
        (i, j) in (0..16_u32, 0..16_u32),
        which in any::<prop::sample::Index>(),
        face in 0..6_u8,
        (ri, rj) in any::<(prop::sample::Index, prop::sample::Index)>(),
        (a, b) in any::<(prop::sample::Index, prop::sample::Index)>(),
    ) {
        let system = format!("gen:/rim/s{i}-{j}");
        let params = Params::System { params: GENERATED.generator_params().system.clone() };
        let mut bodies = match GeneratorSet::standard().generate(seed, &id(&system), &params) {
            Ok(Content::System(bodies)) => bodies,
            other => panic!("{other:?}"),
        };
        bodies.retain(|body| body.region_grid.is_some());
        prop_assume!(!bodies.is_empty());
        let body = which.get(&bodies);
        let grid = body.region_grid.unwrap().get();
        // Two regions beside each other, so that the two sites can be in one region or in two.
        let ri = ri.index(grid as usize - 1) as u32;
        let rj = rj.index(grid as usize) as u32;
        let regions = [ri, ri + 1].map(|i| Region { face, i, j: rj });
        let sites: Vec<_> = regions
            .iter()
            .flat_map(|region| {
                let params = Params::Region {
                    body: shape_of(body),
                    params: GENERATED.generator_params().region.clone(),
                };
                let parent = body.id.child(&region.slot()).unwrap();
                match GeneratorSet::standard().generate(seed, &parent, &params) {
                    Ok(Content::Region(sites)) => sites,
                    other => panic!("{other:?}"),
                }
            })
            .collect();
        prop_assume!(!sites.is_empty());
        let (from, to) = (a.get(&sites), b.get(&sites));

        let mut core = new_game(&GENERATED, seed);
        teleport(&mut core, &over(body, from));
        let trip = core.trip(&to.id).unwrap();
        prop_assert_eq!((trip.fare, trip.fuel, trip.risk), (0, 0, 0));
        if from.id == to.id {
            prop_assert_eq!(trip.legs, []);
        } else {
            prop_assert_eq!(trip.legs.len(), 1);
            let leg = &trip.legs[0];
            prop_assert_eq!((&leg.line, &leg.from, &leg.to), (&None, &None, &to.id));
            prop_assert_eq!(leg.departure, core.time());
            let units = (leg.arrival.0 - leg.departure.0) as f64;
            let expected = walked(body, from.direction, to.direction);
            prop_assert!((units - expected).abs() <= 2.0, "{} {}", units, expected);
        }

        // Refused: no such site in the region, no such region, no such body, and the path of a
        // generated site in the layer of the packs. The last one is refused so on a body of a pack.
        let region = regions[0];
        let region = body.id.child(&region.slot()).unwrap();
        let auth = from.id.as_str().replacen("gen:", "auth:", 1);
        for missing in [
            region.child("site-99").unwrap(),
            body.id.child(&format!("r0-{grid}-0")).unwrap().child("site-1").unwrap(),
            id(&format!("{system}/planet-99/r0-0-0/site-1")),
            id(&auth),
            id(&format!("{AUTHORED_MOON}/r0-3-3/no-site")),
        ] {
            let refused = TripError::NoSuchSite(missing.clone());
            prop_assert_eq!(core.trip(&missing), Err(refused));
        }
    }
}

/// A body of a pack of [`GENERATED`].
const AUTHORED_MOON: &str = "auth:/rim/lode/pebble";

/// Set to make the `system` generator of one test fail.
static NO_SYSTEMS: AtomicBool = AtomicBool::new(false);

/// Issue 379: nobody walks from one body to another, and where the generator fails for the body
/// that the player is on, the trip says so.
#[test]
fn a_trip_from_a_generated_body_to_a_site_of_a_pack_has_no_way() {
    let body = system_body(GEN_PLANET);
    let there = over(&body, &generated_settlement(&body));
    let mut core = new_game(&GENERATED, 7);
    teleport(&mut core, &there);
    let camp = id(CAMP);
    assert_eq!(core.trip(&camp), Err(TripError::NoWay(camp.clone())));
    let moon = system_body(GEN_MOON);
    let site = generated_settlement(&moon).id;
    assert_eq!(core.trip(&site), Err(TripError::NoWay(site.clone())));

    let broken = with_other(&core, "system", |seed, parent, params| {
        if NO_SYSTEMS.load(Ordering::Relaxed) {
            return Err("".parse::<PathId>().unwrap_err().into());
        }
        GeneratorSet::standard().generate(seed, parent, params)
    });
    NO_SYSTEMS.store(true, Ordering::Relaxed);
    let failed = GenerateError::from("".parse::<PathId>().unwrap_err());
    let failed = TripError::Lookup(LookupError::Generate(failed));
    assert_eq!(broken.trip(&camp), Err(failed));
}

// -- flight in live steps (ADR 0020, "Flight in live steps") -------------------------------

/// The `gm` of the second moon of [`FLIGHT`]: 2 m/s^2 at its radius.
const G2: f64 = 4.5e6;

/// [`SMALL`] with a ship of 2 t with 100 kN and a gravity on both moons.
static FLIGHT: LazyLock<Setting> =
    LazyLock::new(|| with_ship("flight", 1.0e5, [Some(G1), Some(G2)]));

/// The same, but the second moon has no `gm`: a ship holds still there.
static FLIGHT_AND_HOLD: LazyLock<Setting> =
    LazyLock::new(|| with_ship("flight-and-hold", 1.0e5, [Some(G1), None]));

/// A game of `setting` with seed 7 and the ship in the air.
fn aboard(setting: &Setting) -> Core {
    let mut core = new_game(setting, 7);
    take_off(&mut core);
    core
}

fn flying(core: &Core) -> FlightState {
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

fn assert_level(core: &Core) {
    let up = unit(core.player().position.coordinates);
    let found = flying(core);
    assert!(distance(top(found.attitude), up) < 1.0e-9, "{found:?}");
    let [x, y, z, w] = found.attitude;
    assert!(
        (x * x + y * y + z * z + w * w - 1.0).abs() < 1.0e-9,
        "{found:?}"
    );
}

/// A part of an input: mostly a small one, and now and then any number.
fn part() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -1.5..1.5_f64,
        1 => any::<f64>(),
        1 => prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::MAX), Just(0.0)],
    ]
}

fn any_input() -> impl Strategy<Value = Input> {
    let triple = || [part(), part(), part()];
    (triple(), triple(), any::<bool>()).prop_map(|(thrust, turn, assistance)| Input {
        thrust,
        turn,
        assistance,
    })
}

/// A distance from the centre of a moon of [`SMALL`], from near it to far above the ceiling.
fn any_distance() -> impl Strategy<Value = f64> {
    prop_oneof![
        1.0..1_200.0_f64,
        1_200.0..3_000.0_f64,
        1_200.0..40_000.0_f64
    ]
}

/// Lands, and takes off again.
fn land_and_take_off(core: &mut Core) {
    let site = core
        .landing_sites()
        .unwrap()
        .first()
        .expect("a site")
        .id
        .clone();
    land(core, site.as_str());
    core.command(Command::TakeOff).unwrap();
}

#[test]
fn there_is_no_flight_on_foot() {
    let mut core = new_game(&FLIGHT, 7);
    assert_eq!(core.flight(), Ok(None));
    let input = Input {
        thrust: [1.0; 3],
        turn: [1.0; 3],
        assistance: false,
    };
    core.set_flight_input(input);
    // Nor does the input move a player on foot.
    let stands = core.player().position.clone();
    assert_eq!(core.step(), Ok(vec![]));
    assert_eq!(core.player().position, stands);
    assert_eq!(core.flight(), Ok(None));
    take_off(&mut core);
    assert!(!flying(&core).assistance);
    land(&mut core, CAMP);
    assert_eq!(core.flight(), Ok(None));
}

proptest! {
    /// After a take-off, and after a teleport to either moon, the ship is at rest and level.
    /// After the teleport the query says how high the ship is, and the input is still there.
    #[test]
    fn a_teleport_and_a_take_off_leave_the_ship_level_and_at_rest(
        on_second: bool,
        direction in any_direction(),
        far in 1_700.0..20_000.0_f64,
        input in any_input(),
    ) {
        let mut core = aboard(&FLIGHT);
        let fresh = flying(&core);
        prop_assert_eq!(&fresh.body, &id(MOONS[0]));
        prop_assert_eq!(fresh.velocity, [0.0; 3]);
        prop_assert!(fresh.assistance);
        assert_level(&core);

        core.set_flight_input(input);
        for _ in 0..30 {
            prop_assert_eq!(core.step(), Ok(vec![]));
        }
        let body = MOONS[usize::from(on_second)];
        let place = at(body, unit(direction).map(|x| x * far));
        teleport(&mut core, &place);
        let there = flying(&core);
        prop_assert_eq!(&there.body, &id(body));
        prop_assert_eq!(there.velocity, [0.0; 3]);
        prop_assert_eq!(there.assistance, input.assistance);
        assert_level(&core);
        let ground = core.ground(&place).unwrap().unwrap();
        prop_assert!((there.height.unwrap() - (far - from_centre(&ground))).abs() < 1.0e-6);

        // The input is still there: the next step is that of the flight step with it.
        let expected = next_step(&FLIGHT, &core, input);
        prop_assert_eq!(core.step(), Ok(vec![]));
        assert_flown(&core, &expected);

        prop_assert_eq!(core.step(), Ok(vec![]));
        land_and_take_off(&mut core);
        prop_assert_eq!(flying(&core).velocity, [0.0; 3]);
        prop_assert_eq!(flying(&core).assistance, input.assistance);
        assert_level(&core);
    }
}

/// Where the flight step brings the ship of a game on a moon of [`SMALL`]: the step length is
/// that of a live one, the ground is that under the ship, and 2 t and 100 kN are those of the
/// hull and the engine. `None` on a moon without `gm`.
fn next_step(setting: &Setting, core: &Core, input: Input) -> Option<Motion> {
    let position = core.player().position.clone();
    let body = core.body(&position.body).unwrap();
    let found = flying(core);
    let from = Motion {
        place: position.coordinates,
        velocity: found.velocity,
        attitude: found.attitude,
    };
    let ship = flight::Ship {
        mass: 2_000.0,
        thrust: 1.0e5,
    };
    let attractor = Attractor {
        gm: body.gm?,
        radius: setting.body(body.id.as_str()).unwrap().radius,
        ground: from_centre(&core.ground(&position).unwrap().unwrap()),
    };
    Some(flight::step(from, ship, attractor, input, 1.0 / 60.0))
}

fn assert_flown(core: &Core, expected: &Option<Motion>) {
    let Some(expected) = expected else {
        return;
    };
    let (place, found) = (core.player().position.coordinates, flying(core));
    assert!(
        distance(place, expected.place) < 1.0e-9,
        "{place:?} {expected:?}"
    );
    assert!(
        distance(found.velocity, expected.velocity) < 1.0e-9,
        "{found:?} {expected:?}"
    );
    assert_eq!(found.attitude, expected.attitude);
}

proptest! {
    /// A step aboard is the flight step of ADR 0020 from where the ship is, for any input, also
    /// below the floor and above the ceiling. Over a moon without `gm` the ship holds still.
    #[test]
    fn a_live_step_aboard_is_the_flight_step(
        on_second: bool,
        direction in any_direction(),
        far in any_distance(),
        inputs in vec((any_input(), 1..30_u32), 1..4),
    ) {
        let mut core = aboard(&FLIGHT_AND_HOLD);
        let body = MOONS[usize::from(on_second)];
        teleport(&mut core, &at(body, unit(direction).map(|x| x * far)));
        for (input, steps) in inputs {
            core.set_flight_input(input);
            for _ in 0..steps {
                let held = (core.player().position.clone(), flying(&core));
                let expected = next_step(&FLIGHT_AND_HOLD, &core, input);
                let time = core.time();
                prop_assert_eq!(core.step(), Ok(vec![]));
                prop_assert_eq!(core.time(), GameTime(time.0 + STEP));
                assert_flown(&core, &expected);
                if expected.is_none() {
                    prop_assert_eq!(&core.player().position, &held.0);
                    prop_assert_eq!(flying(&core).velocity, [0.0; 3]);
                    prop_assert_eq!(flying(&core).attitude, held.1.attitude);
                }
                prop_assert_eq!(&wren(&core).position, &core.player().position);
            }
        }
    }

    /// Aboard, the gravity is that at the height of the ship.
    #[test]
    fn the_gravity_aboard_is_that_at_the_height_of_the_ship(
        on_second: bool,
        direction in any_direction(),
        far in any_distance(),
    ) {
        let mut core = aboard(&FLIGHT_AND_HOLD);
        let body = MOONS[usize::from(on_second)];
        teleport(&mut core, &at(body, unit(direction).map(|x| x * far)));
        if on_second {
            let lacks = CommandError::Lacks { body: id(body), field: "gm" };
            prop_assert_eq!(core.gravity(), Err(lacks));
        } else {
            let found = core.gravity().unwrap();
            let expected = G1 / (far * far);
            prop_assert!((found / expected - 1.0).abs() < 1.0e-12, "{} {}", found, expected);
        }
    }

    /// Issue 291, A4: a flight leaves the same log and the same state wherever the commits fell.
    #[test]
    fn the_log_of_a_flight_does_not_depend_on_where_the_commits_fell(
        on_second: bool,
        direction in any_direction(),
        far in any_distance(),
        flown in vec((any_input(), 0..30_u32, any::<bool>()), 0..6),
    ) {
        let run = |commits: bool| {
            let mut core = aboard(&FLIGHT_AND_HOLD);
            let body = MOONS[usize::from(on_second)];
            teleport(&mut core, &at(body, unit(direction).map(|x| x * far)));
            // A whole hour is 10 steps away.
            let before_the_hour = HOUR - core.time().0 - 10 * STEP;
            wait(&mut core, before_the_hour);
            for &(input, steps, commit) in &flown {
                core.set_flight_input(input);
                for _ in 0..steps {
                    assert_eq!(core.step(), Ok(vec![]));
                }
                if commit && commits {
                    // A command that is refused still logs the steps before it.
                    assert_eq!(core.command(Command::TakeOff), Err(CommandError::Aboard));
                    core.save().unwrap();
                }
            }
            assert_eq!(core.command(Command::TakeOff), Err(CommandError::Aboard));
            core
        };
        let (whole, cut) = (run(false), run(true));
        prop_assert_eq!(cut.facts(), whole.facts());
        prop_assert_eq!(cut.state_hash(), whole.state_hash());
        prop_assert_eq!(cut.save().unwrap(), whole.save().unwrap());
        prop_assert_eq!(cut.player(), whole.player());
        prop_assert_eq!(flying(&cut), flying(&whole));
        let replayed = replay(&FLIGHT_AND_HOLD, 7, whole.facts()).unwrap();
        prop_assert_eq!(replayed.state_hash(), whole.state_hash());
    }
}

/// Issue 291, R3: on the floor and at the ceiling the ship loses its speed through it, and no step
/// reports anything.
#[test]
fn a_ship_at_the_floor_or_the_ceiling_loses_its_speed_through_it() {
    let mut core = aboard(&FLIGHT);
    let down = Input {
        thrust: [0.0, 0.0, -1.0],
        turn: [0.0; 3],
        assistance: false,
    };
    let up = Input {
        thrust: [0.0, 0.0, 1.0],
        ..down
    };
    let way = unit([1.0, 2.0, 2.0]);
    // The ceiling of a moon of [`SMALL`] is 10 radii up.
    for (start, input) in [(1_900.0, down), (14_990.0, up)] {
        teleport(&mut core, &at(MOONS[0], way.map(|x| x * start)));
        core.set_flight_input(input);
        let climb = |core: &Core| {
            let up = unit(core.player().position.coordinates);
            let velocity = flying(core).velocity;
            (0..3).map(|k| up[k] * velocity[k]).sum::<f64>()
        };
        let mut most = 0.0_f64;
        for _ in 0..1_200 {
            assert_eq!(core.step(), Ok(vec![]));
            most = most.max(climb(&core).abs());
        }
        assert!(most > 10.0, "{most}");
        assert!(climb(&core).abs() < 1.0e-9);
        let ground = from_centre(&core.ground(&core.player().position).unwrap().unwrap());
        let bound = if start < 2_000.0 {
            ground + 30.0
        } else {
            15_000.0
        };
        assert!((from_centre(&core.player().position) - bound).abs() < 1.0e-6);
    }
}

/// A flight step that is refused changes nothing: the ground cannot be made, or the step leads to
/// no place.
#[test]
fn a_flight_step_without_ground_or_to_no_place_changes_nothing() {
    let failed = || GenerateError::from("".parse::<PathId>().unwrap_err());
    let thrust = Input {
        thrust: [0.0, 1.0, 0.0],
        turn: [0.0; 3],
        assistance: true,
    };
    let refused = |core: &mut Core, error: CommandError| {
        core.set_flight_input(thrust);
        let before = (all(core), core.time(), core.flight());
        assert_eq!(core.step(), Err(error));
        assert_eq!((all(core), core.time(), core.flight()), before);
    };

    let core = aboard(&FLIGHT);
    let mut broken = with_other(&core, "terrain", |_, _, _| {
        Err("".parse::<PathId>().unwrap_err().into())
    });
    let error = LookupError::Generate(failed());
    assert_eq!(broken.flight(), Err(error.clone()));
    refused(&mut broken, CommandError::Lookup(error));

    // On a moon this large the floor is farther than any number.
    let save = core.save().unwrap();
    let huge = huge_ship("no-place-ahead", "1.78e308", "200.0");
    let (mut there, _) = Core::load(huge, &save).unwrap_or_else(|e| panic!("{e}"));
    refused(&mut there, CommandError::NoSuchPlace);

    // Where even the ground is, the query has no height.
    let huge = huge_ship("no-height", "1.2e308", "1.2e308");
    let there = (0..100)
        .find_map(|seed| {
            let mut core = new_game(&FLIGHT, seed);
            take_off(&mut core);
            let save = core.save().unwrap();
            let (core, _) = Core::load(huge.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
            let ship = core.player().position.clone();
            core.ground(&ship).unwrap().is_none().then_some(core)
        })
        .expect("a seed with no ground under the ship");
    assert_eq!(flying(&there).height, None);
}

/// The `region` generator fails from when this is set.
static NO_REGIONS: AtomicBool = AtomicBool::new(false);

/// All of a step is worked out before any of it is kept: where an item that was thrown cannot
/// land, the ship stays too, with its speed.
#[test]
fn a_flight_step_that_an_item_refuses_leaves_the_ship() {
    let core = new_game(&QUIET, 7);
    let mut core = with_other(&core, "region", |seed, parent, params| {
        if NO_REGIONS.load(Ordering::Relaxed) {
            return Err("".parse::<PathId>().unwrap_err().into());
        }
        GeneratorSet::standard().generate(seed, parent, params)
    });
    let item = take_one(&mut core);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    throw(&mut core, &item, 1.0, 0.8);
    core.command(Command::TakeOff).unwrap();
    core.set_flight_input(Input {
        thrust: [1.0, 0.0, 0.0],
        turn: [0.0; 3],
        assistance: true,
    });
    NO_REGIONS.store(true, Ordering::Relaxed);
    for _ in 0..2_000 {
        let before = (core.player().position.clone(), core.flight(), core.time());
        if core.step().is_err() {
            assert_eq!(
                (core.player().position.clone(), core.flight(), core.time()),
                before
            );
            return;
        }
    }
    panic!("no step was refused");
}

// -- the jump (docs/adr/0020-ships-flight-and-the-drive.md) ------------------------------

/// The setting of the sample save with a jump: in the system `lode` a star, three moons that go
/// round it, and in another system one more.
static JUMP: LazyLock<Setting> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-jump");
    Setting::load(&root.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"))
});

const EMBER: &str = "auth:/rim/lode/ember";
const CRAG: &str = "auth:/rim/lode/crag";
const TERN: &str = "auth:/rim/tern";
/// The bodies of the system `lode`.
const LODE: [&str; 4] = [MOONS[0], MOONS[1], EMBER, CRAG];

fn jump_to(core: &mut Core, body: &str) -> Vec<Event> {
    let command = Command::JumpTo { body: id(body) };
    core.command(command).unwrap_or_else(|e| panic!("{e}"))
}

fn in_flight(setting: &Setting, seed: u64) -> Core {
    let mut core = new_game(setting, seed);
    take_off(&mut core);
    core
}

/// Where a ship arrives at a body along `direction`, by what the queries say: at the arrival
/// radius, or 2 percent of the radius above the ground there if that is higher. A body without
/// regions has its radius as ground (ADR 0020, D7).
fn arrival_along(core: &Core, body: &str, direction: [f64; 3]) -> Position {
    let found = core.body(&id(body)).unwrap();
    let radius = found.radius.unwrap();
    let ground = core.ground(&at(body, direction)).unwrap();
    let ground = ground.map_or(radius, |ground| from_centre(&ground));
    let arrival = arrival_radius(found.gm.unwrap(), radius);
    let floor = ground + 0.02 * radius;
    let height = if floor > arrival { floor } else { arrival };
    at(body, unit(direction).map(|x| x * height))
}

/// The way from the centre of `target` to that of `from` at `time`, along the axes of `target`.
fn towards(setting: &Setting, target: &str, from: &str, time: GameTime) -> [f64; 3] {
    let place = |body| sky::position(setting, &id(body), time).unwrap().position;
    let [here, there] = [place(target), place(from)];
    let way = [0, 1, 2].map(|k| there[k] - here[k]);
    let axes = sky::orientation(setting, &id(target), time).unwrap();
    unit(axes.map(|[x, y, z]| x * way[0] + y * way[1] + z * way[2]))
}

/// The facts of the player from the fact `from` on.
fn of_player(core: &Core, from: usize) -> Vec<PlayerFact> {
    let facts = core.facts()[from..].iter();
    let kinds = facts.filter_map(|fact| match fact.kind() {
        FactKind::Player(kind) => Some(kind.clone()),
        _ => None,
    });
    kinds.collect()
}

/// R1 and R3 of issue 292.
#[test]
fn a_jump_is_a_wait_of_two_hours_and_a_fact_of_the_player_and_the_plan_says_so_before() {
    let mut core = in_flight(&JUMP, 7);
    let facts = core.facts().len();
    let before = all(&core);
    let plan = core.jump_plan(&id(MOONS[1])).unwrap();
    assert_eq!(all(&core), before);
    assert_eq!(plan.time, GameTime(2 * GameTime::HOUR.0));
    assert_eq!(plan.time, jump::IN_SYSTEM);
    assert_eq!(plan.fuel, 0);

    let (start, fuel) = (core.time(), wren(&core).fuel);
    let now = GameTime(start.0 + plan.time.0);
    let events = jump_to(&mut core, MOONS[1]);
    assert_eq!(events, [Event::TimePassed { now }, Event::Jumped]);
    assert_eq!(core.time(), now);
    let to = core.player().position.clone();
    let jumped = PlayerFact::Jumped {
        to: to.clone(),
        fuel,
    };
    assert_eq!(of_player(&core, facts), [waited(plan.time.0), jumped]);
    let ship = wren(&core);
    assert!(ship.aboard());
    assert_eq!((ship.position, ship.fuel), (to, fuel));
}

/// The open question of issue 292: the ship arrives on the line to the body that it left, as
/// both are when it arrives.
#[test]
fn a_ship_arrives_on_the_line_to_the_body_that_it_left() {
    proptest!(ProptestConfig::with_cases(48), |(
        seed in 0..4_u64,
        jumps in vec((0..LODE.len(), 0..40 * GameTime::HOUR.0), 1..4),
    )| {
        let mut core = in_flight(&JUMP, seed);
        for (target, pause) in jumps {
            let target = LODE[target];
            let from = core.player().position.body.to_string();
            if target == from {
                continue;
            }
            wait(&mut core, pause);
            let arrives = GameTime(core.time().0 + 2 * GameTime::HOUR.0);
            let direction = towards(&JUMP, target, &from, arrives);
            jump_to(&mut core, target);
            let found = core.player().position.clone();
            let expected = arrival_along(&core, target, direction);
            prop_assert_eq!(&found.body, &expected.body);
            let apart = distance(found.coordinates, expected.coordinates);
            prop_assert!(apart < 1.0e-9 * from_centre(&expected), "{:?} {:?}", found, expected);
        }
        let replayed = replay(&JUMP, seed, core.facts()).unwrap();
        prop_assert_eq!(replayed.state_hash(), core.state_hash());
    });
}

/// Where the line cannot be told the ship is over the same place of the new body as it was over
/// the old one: two bodies without a parent, no orbit, no rotation of the target, and two bodies
/// at one place, which have no way from one to the other.
#[test]
fn a_ship_arrives_over_the_same_place_where_the_bodies_have_no_line() {
    const SUN: &str = "[[body]]\nid = 'auth:/rim/lode/sun'\nname = 'Sun'\nkind = 'star'\n\
                       radius = 1.0e5\ngm = 1.0e12\n";
    let records = ship_records(6_000.0, [Some(G1), Some(G1)]);
    let circles = "parent = 'auth:/rim/lode/sun'\norbit.semi_major_axis = 1.0e7\n\
                   orbit.eccentricity = 0.0\norbit.inclination = 0.0\n\
                   orbit.ascending_node = 0.0\norbit.argument_of_periapsis = 0.0\n\
                   orbit.mean_anomaly_at_epoch = 0.0\n";
    let turns = "rotation_period = 9000.0\naxial_tilt = 0.3\n";
    let with = |records: &str, name: &str, fields: &str| {
        let named = format!("name = '{name}'\n");
        records.replacen(&named, &format!("{named}{fields}"), 1)
    };
    let around_a_sun = |name, target: &str| {
        let records = with(
            &format!("{records}{SUN}"),
            "Pebble",
            &format!("{circles}{turns}"),
        );
        setting_of(name, &with(&records, "Pebble 2", target))
    };
    let no_parent = setting_of("jump-still", &records);
    let no_orbit = format!("parent = 'auth:/rim/lode/sun'\n{turns}");
    for setting in [
        no_parent,
        around_a_sun("jump-no-orbit", &no_orbit),
        around_a_sun("jump-no-turn", circles),
        around_a_sun("jump-one-place", &format!("{circles}{turns}")),
    ] {
        let mut core = in_flight(&setting, 7);
        let over = core.player().position.coordinates;
        jump_to(&mut core, MOONS[1]);
        let expected = arrival_along(&core, MOONS[1], over);
        let found = core.player().position.clone();
        let apart = distance(found.coordinates, expected.coordinates);
        assert!(apart < 1.0e-9, "{found:?} {expected:?}");
    }
}

/// The floor of ADR 0020 D7, where rough ground is above the arrival radius (issue 385).
#[test]
fn a_jump_to_ground_above_the_arrival_radius_ends_at_the_floor() {
    let arrives = |seed| {
        let mut core = in_flight(&JUMP, seed);
        jump_to(&mut core, CRAG);
        let under = core.ground(&core.player().position).unwrap().unwrap();
        (from_centre(&under) > 1.1 * 400.0).then_some((seed, core, under))
    };
    let (seed, core, under) = (0..200).find_map(arrives).expect("a seed with high ground");
    let found = core.player().position.clone();
    let expected = above(&under, 0.02 * 400.0);
    assert!(
        distance(found.coordinates, expected.coordinates) < 1.0e-9,
        "{found:?} {expected:?}"
    );
    let replayed = replay(&JUMP, seed, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// R2 and A4 of issue 292.
#[test]
fn a_ship_arrives_at_a_star_and_flies_there() {
    let mut core = in_flight(&JUMP, 7);
    jump_to(&mut core, EMBER);
    let here = core.player().position.clone();
    let height = from_centre(&here);
    // Where the gravity of the star is 5 m/s^2.
    assert!(
        (height - arrival_radius(5.0e11, 200_000.0)).abs() < 1.0e-6,
        "{height}"
    );
    assert!(
        (height - (5.0e11_f64 / 5.0).sqrt()).abs() < 1.0e-6,
        "{height}"
    );

    assert_eq!(core.region(&here), None);
    assert_eq!(core.ground(&here), Ok(None));
    assert!((core.gravity().unwrap() - 5.0).abs() < 1.0e-9);
    let flight = core.flight().unwrap().unwrap();
    assert!((flight.height.unwrap() - (height - 200_000.0)).abs() < 1.0e-6);
    assert_eq!(flight.velocity, [0.0; 3]);
    let seen: Vec<_> = core
        .sky()
        .unwrap()
        .into_iter()
        .map(|seen| seen.body)
        .collect();
    assert_eq!(seen, [id(CRAG), id(MOONS[0]), id(MOONS[1])]);
    let ship = core.entity(&id(TERN)).unwrap().unwrap();
    assert_eq!(
        (ship.parent.to_string(), &ship.position),
        (EMBER.to_owned(), &here)
    );
    for found in [
        core.nearby(1.0).unwrap(),
        core.contents(&id(EMBER)).unwrap(),
    ] {
        let found: Vec<_> = found.into_iter().map(|entity| entity.id).collect();
        assert_eq!(found, [id(TERN)]);
    }
    assert_eq!(core.landing_sites(), Ok(vec![]));
    let site = id(CAMP);
    let error = CommandError::NoSuchSite(site.clone());
    refused_unchanged(&mut core, Command::Land { site }, error);

    // The ship flies there, and the steps go into the log as anywhere.
    core.set_flight_input(Input {
        thrust: [0.0, 1.0, 0.0],
        turn: [0.0; 3],
        assistance: true,
    });
    for _ in 0..200 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert_ne!(core.player().position, here);
    let after = core.flight().unwrap().unwrap().height.unwrap();
    assert!((after - (from_centre(&core.player().position) - 200_000.0)).abs() < 1.0e-6);
    wait(&mut core, GameTime::HOUR.0);
    let replayed = replay(&JUMP, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
    let save = core.save().unwrap();
    let (loaded, report) = Core::load(JUMP.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, []);
    assert_eq!(loaded.state_hash(), core.state_hash());

    // The radius of the star is its ground: a step puts a ship that is under the floor onto it,
    // 2 percent of the radius above.
    core.set_flight_input(Input {
        thrust: [0.0; 3],
        turn: [0.0; 3],
        assistance: true,
    });
    let low = Position {
        body: id(EMBER),
        coordinates: [201_000.0, 0.0, 0.0],
    };
    teleport(&mut core, &low);
    assert_eq!(core.step(), Ok(vec![]));
    let height = core.flight().unwrap().unwrap().height.unwrap();
    assert!((height - 4_000.0).abs() < 1.0e-6, "{height}");

    // And away again.
    jump_to(&mut core, MOONS[0]);
    assert_eq!(core.player().position.body, id(MOONS[0]));
    assert_eq!(core.flight().unwrap().unwrap().velocity, [0.0; 3]);
}

/// Puts the ship at `place` of the star, and holds what it sees there to the way from that place
/// to each body, along east, north and up at that place. On the axis of the star east is its
/// second axis.
fn assert_sky_at_the_star(core: &mut Core, place: [f64; 3]) {
    let at = Position {
        body: id(EMBER),
        coordinates: place,
    };
    teleport(core, &at);
    let up = unit(place);
    let from_axis = up[0].hypot(up[1]);
    let east = if from_axis > 0.0 {
        [-up[1] / from_axis, up[0] / from_axis, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let north = [
        up[1] * east[2] - up[2] * east[1],
        up[2] * east[0] - up[0] * east[2],
        up[0] * east[1] - up[1] * east[0],
    ];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let time = core.time();
    let centre = |body: &PathId| sky::position(&JUMP, body, time).unwrap().position;
    let star = centre(&id(EMBER));
    let axes = sky::orientation(&JUMP, &id(EMBER), time).unwrap();
    for seen in core.sky().unwrap() {
        let there = centre(&seen.body);
        let from_star = [0, 1, 2].map(|k| there[k] - star[k]);
        let along = axes.map(|axis| dot(from_star, axis));
        let way = [0, 1, 2].map(|k| along[k] - place[k]);
        let expected = unit([east, north, up].map(|axis| dot(way, axis)));
        let apart = distance(seen.direction, expected);
        assert!(apart < 1.0e-9, "{place:?} {seen:?} {expected:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The sky of a ship at a body without regions is along the axes at its own place.
    #[test]
    fn the_sky_at_a_star_is_along_the_axes_at_the_ships_place(
        place in prop::array::uniform3(-1.0e7..1.0e7_f64),
    ) {
        assert_sky_at_the_star(&mut in_flight_at_the_star(), place);
    }
}

/// The same on the axis of the star, where no way leads east.
#[test]
fn the_sky_at_a_star_is_along_the_axes_on_the_axis_of_the_star() {
    let mut core = in_flight_at_the_star();
    for height in [400_000.0, -400_000.0] {
        assert_sky_at_the_star(&mut core, [0.0, 0.0, height]);
    }
}

fn in_flight_at_the_star() -> Core {
    let mut core = in_flight(&JUMP, 7);
    jump_to(&mut core, EMBER);
    core
}

/// A jump and a landing let time pass and take no step, so what was thrown before is still in the
/// air, and the stored player still carries it (ADR 0022, T2).
#[test]
fn an_item_thrown_before_a_take_off_is_not_given_back_by_a_jump_or_a_landing() {
    let mut core = new_game(&JUMP, 7);
    let item = take_one(&mut core);
    let to = wren(&core).position;
    teleport(&mut core, &to);
    throw(&mut core, &item, 1.0, 0.8);
    for _ in 0..30 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    let flying = place_of(&core, &item);
    core.command(Command::TakeOff).unwrap();

    let still_flying = |core: &mut Core| {
        assert!(!core.player().carried.contains(&item));
        assert_eq!(place_of(core, &item), flying);
        let take = Command::Take { item: item.clone() };
        refused_unchanged(core, take, CommandError::InTheAir(item.clone()));
    };
    still_flying(&mut core);
    jump_to(&mut core, MOONS[1]);
    still_flying(&mut core);
    jump_to(&mut core, MOONS[0]);
    land(&mut core, CAMP);
    still_flying(&mut core);

    flight(&mut core, &item);
    assert!(!core.player().carried.contains(&item));
    assert_eq!(place_of(&core, &item).body, flying.body);
    let replayed = replay(&JUMP, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
    let saved = core.save().unwrap();
    let (loaded, _) = Core::load(JUMP.clone(), &saved).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.save().unwrap(), saved);
}

/// The ship arrives at rest and level, whatever it did before.
#[test]
fn a_ship_arrives_at_rest_and_level() {
    let mut core = in_flight(&JUMP, 7);
    core.set_flight_input(Input {
        thrust: [1.0, 1.0, 1.0],
        turn: [1.0, 1.0, 1.0],
        assistance: false,
    });
    for _ in 0..100 {
        core.step().unwrap();
    }
    let before = core.flight().unwrap().unwrap();
    assert_ne!(before.velocity, [0.0; 3]);
    jump_to(&mut core, MOONS[1]);
    let after = core.flight().unwrap().unwrap();
    assert_eq!(after.velocity, [0.0; 3]);
    // The input stays.
    assert!(!after.assistance);
    // A teleport to the same place leaves the ship level there.
    let to = core.player().position.clone();
    teleport(&mut core, &to);
    assert_eq!(after.attitude, core.flight().unwrap().unwrap().attitude);
}

/// On arrival the direction of the ship (Issue 303) is its attitude, that of a ship level where it
/// is (ADR 0020, D20): the shortest turn from the third axis of the body to straight up there, or,
/// for an up below the plane of the first two, half a turn about the first and then the shortest.
#[test]
fn a_ship_that_has_jumped_faces_as_a_level_ship_does_there() {
    let level = |place: &Position| {
        let [x, y, z] = unit(place.coordinates);
        let turn = if z >= 0.0 {
            [-y, x, 0.0, 1.0 + z]
        } else {
            [1.0 - z, 0.0, x, -y]
        };
        let length = turn.iter().map(|x| x * x).sum::<f64>().sqrt();
        turn.map(|x| x / length)
    };
    let direction = |core: &Core| {
        let ship = core.entity(&id(TERN)).unwrap().unwrap();
        ship.direction.expect("the ship faces somewhere")
    };
    let apart = |a: [f64; 4], b: [f64; 4]| (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
    let targets = prop::sample::select(vec![EMBER, CRAG, MOONS[0], MOONS[1]]);
    proptest!(ProptestConfig::with_cases(48), |(
        jumps in vec((targets, 0..40 * GameTime::HOUR.0), 1..4),
    )| {
        let mut core = in_flight(&JUMP, 7);
        for (target, pause) in jumps {
            if core.player().position.body == id(target) {
                continue;
            }
            // Turned before the jump, so that it is not level on arrival by itself.
            core.set_flight_input(Input {
                thrust: [0.0; 3],
                turn: [0.3, 0.7, 0.2],
                assistance: true,
            });
            for _ in 0..30 {
                core.step().unwrap();
            }
            wait(&mut core, pause);
            prop_assert!(apart(direction(&core), level(&core.player().position)) > 1.0e-3);
            jump_to(&mut core, target);
            prop_assert_eq!(&core.player().position.body, &id(target));
            let found = direction(&core);
            let expected = level(&core.player().position);
            prop_assert!(apart(found, expected) < 1.0e-9, "{:?} {:?}", found, expected);
            prop_assert_eq!(found, core.flight().unwrap().unwrap().attitude);
        }
    });
}

/// R2: a ship can be at a star, and a player on foot cannot.
#[test]
fn a_teleport_to_a_star_takes_the_ship_and_not_a_player_on_foot() {
    let mut core = new_game(&JUMP, 7);
    let over = at(EMBER, [0.0, 300_000.0, 0.0]);
    let no_body = || CommandError::NoSuchBody(id(EMBER));
    refused_unchanged(&mut core, Command::Teleport { to: over.clone() }, no_body());
    take_off(&mut core);
    teleport(&mut core, &over);
    assert_eq!(wren(&core).position, over);
    let centre = at(EMBER, [0.0; 3]);
    let command = Command::Teleport { to: centre };
    refused_unchanged(&mut core, command, CommandError::NoSuchPlace);
    let replayed = replay(&JUMP, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// R1 and A3 of issue 292. The query for the plan refuses as the command does, except that a
/// player on the ground can ask too.
#[test]
fn a_jump_that_cannot_be_is_refused_and_changes_nothing() {
    let refused = |core: &mut Core, body: &str, error: CommandError| {
        let command = Command::JumpTo { body: id(body) };
        refused_unchanged(core, command, error);
    };
    let unplanned = |core: &Core, body: &str, error: CommandError| {
        let before = all(core);
        assert_eq!(core.jump_plan(&id(body)), Err(error), "{body}");
        assert_eq!(all(core), before, "{body}");
    };

    // On foot, before a take-off and after a landing.
    let mut core = new_game(&JUMP, 7);
    refused(&mut core, MOONS[1], CommandError::NotAboard);
    assert!(core.jump_plan(&id(MOONS[1])).is_ok());
    let here = CommandError::AlreadyThere(id(MOONS[0]));
    unplanned(&core, MOONS[0], here.clone());
    take_off(&mut core);
    land(&mut core, CAMP);
    refused(&mut core, MOONS[1], CommandError::NotAboard);

    core.command(Command::TakeOff).unwrap();
    let nothing = |body| CommandError::NoSuchBody(id(body));
    for (body, error) in [
        (MOONS[0], here),
        ("auth:/rim/far/rock", CommandError::NoJumpDrive),
        ("auth:/rim/lode/gone", nothing("auth:/rim/lode/gone")),
        ("auth:/rim/lode", nothing("auth:/rim/lode")),
        ("auth:/rim/player", nothing("auth:/rim/player")),
        ("gen:/rim/lode/pebble", nothing("gen:/rim/lode/pebble")),
    ] {
        refused(&mut core, body, error.clone());
        unplanned(&core, body, error);
    }

    // A body without `gm`, and one so large that no place above it is a number.
    let lacks = CommandError::Lacks {
        body: id(MOONS[1]),
        field: "gm",
    };
    let weak = with_ship("jump-no-gm", 6_000.0, [Some(G1), None]);
    let records = format!(
        "{}[[body]]\nid = 'auth:/rim/lode/giant'\nname = 'Giant'\nkind = 'star'\n\
         radius = 1.7e308\ngm = 1.0\n",
        ship_records(6_000.0, [Some(G1), Some(G1)])
    );
    let giant = setting_of("jump-giant", &records);
    for (setting, body, error) in [
        (weak, MOONS[1], lacks),
        (giant, "auth:/rim/lode/giant", CommandError::NoSuchPlace),
    ] {
        let mut core = in_flight(&setting, 7);
        refused(&mut core, body, error.clone());
        unplanned(&core, body, error);
    }

    // A game without a ship.
    let core = new_game(&setting_of("jump-no-ship", SMALL), 7);
    unplanned(&core, MOONS[1], CommandError::NoShip);
}

/// R2 of issue 292 for a generated star, which has no regions either.
#[test]
fn a_ship_jumps_to_a_generated_star_and_flies_there() {
    let made = system_bodies(GEN_SYSTEM);
    let star = made.iter().find(|body| body.region_grid.is_none());
    let star = star.unwrap().id.to_string();
    let mut core = in_flight(&GENERATED, 7);
    let above = system_body(GEN_MOON).radius * 2.0;
    teleport(&mut core, &at(GEN_MOON, [0.0, 0.0, above]));
    jump_to(&mut core, &star);
    let found = core.body(&id(&star)).unwrap();
    let arrival = arrival_radius(found.gm.unwrap(), found.radius.unwrap());
    let height = from_centre(&core.player().position);
    assert!(
        (height - arrival).abs() < 1.0e-12 * arrival,
        "{height} {arrival}"
    );
    assert!(!core.sky().unwrap().is_empty());
    core.set_flight_input(Input {
        thrust: [0.0, 1.0, 0.0],
        turn: [0.0; 3],
        assistance: true,
    });
    for _ in 0..100 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    wait(&mut core, 1);
    let save = core.save().unwrap();
    let (loaded, report) = Core::load(GENERATED.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, []);
    assert_eq!(loaded.state_hash(), core.state_hash());
    let replayed = replay(&GENERATED, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// A replay checks a jump as the command does: it follows a wait of 2 hours or more, aboard. The
/// fact of each log here says what a jump at its time would, so that nothing else refuses it.
#[test]
fn a_log_with_a_jump_that_no_game_can_have_is_not_replayed() {
    const END: u64 = 10 * GameTime::HOUR.0;
    let mut core = in_flight(&JUMP, 7);
    let pause = END - core.time().0 - 2 * GameTime::HOUR.0;
    wait(&mut core, pause);
    jump_to(&mut core, MOONS[1]);
    assert_eq!(core.time(), GameTime(END));
    let jumped = PlayerFact::Jumped {
        to: core.player().position.clone(),
        fuel: wren(&core).fuel,
    };
    let refused = |mut facts: Vec<Fact>| {
        let seq = facts.len() as u64;
        facts.push(Fact::by_player(seq, GameTime(END), jumped.clone()));
        let found = replay(&JUMP, 7, &facts).map(drop);
        assert_eq!(found, Err(ReplayError::Fact { seq }), "{facts:?}");
    };
    // On foot, after a landing.
    let mut landed = in_flight(&JUMP, 7);
    let site = landed.landing_sites().unwrap().remove(0).id;
    landed.command(Command::Land { site }).unwrap();
    let pause = END - landed.time().0;
    wait(&mut landed, pause);
    refused(landed.facts().to_vec());
    // Aboard, with a move between the wait and the jump.
    let mut flown = in_flight(&JUMP, 7);
    let pause = END - flown.time().0;
    wait(&mut flown, pause);
    let to = flown.player().position.clone();
    teleport(&mut flown, &to);
    refused(flown.facts().to_vec());
}

// Jumps between systems (Issue 308).

/// A ship, with a drive of `range` if one is given and a tank of `tank` units, at the camp of
/// [`SMALL`], whose realm has generated systems, with Lode at the origin of their frame.
fn far_records(tank: u32, range: Option<f64>) -> String {
    let mut records = SMALL
        .replacen("name = 'Rim'\n", "name = 'Rim'\nsystem_grid = 16\n", 1)
        .replacen(
            "name = 'Lode'\n",
            "name = 'Lode'\nposition = [0.0, 0.0, 0.0]\n",
            1,
        );
    for (moon, gm) in [("Pebble", G1), ("Pebble 2", G1)] {
        let named = format!("name = '{moon}'\n");
        records = records.replacen(&named, &format!("{named}gm = {gm:?}\n"), 1);
    }
    let drive = range.map_or(String::new(), |range| {
        format!(
            "[[module_kind]]\nid = 'drive'\nname = 'Drive'\nrole = 'jump-drive'\nmass = 500.0\n\
             price = 7\nsize = [1, 1, 1]\njoins = ['front', 'back']\njump_range = {range:?}\n"
        )
    });
    let fitted = if range.is_some() { ", 'drive'" } else { "" };
    format!(
        "{records}[[ship]]
id = 'auth:/rim/tern'
name = 'Tern'
site = 'auth:/rim/lode/pebble/r0-3-3/site-1'
position = [-20.0, 0.0]
mass = 1_000.0
bays = 4
modules = ['tank'{fitted}, 'engine']
[[module_kind]]
id = 'engine'
name = 'Engine'
role = 'engine'
mass = 1_000.0
price = 1
size = [1, 1, 1]
joins = ['front']
thrust = 30_000.0
[[module_kind]]
id = 'tank'
name = 'Tank'
role = 'fuel-tank'
mass = 500.0
price = 1
size = [1, 1, 1]
joins = ['front', 'back']
fuel_capacity = {tank}
{drive}"
    )
}

/// A system of a pack this many light years from Lode, with a moon, `rock`.
fn system_at(name: &str, light_years: f64) -> String {
    let x = light_years * LIGHT_YEAR;
    format!(
        "{}[[system]]\nid = 'auth:/rim/{name}'\nname = '{name}'\nposition = [{x:?}, 0.0, 0.0]\n",
        moon_of(name)
    )
}

/// A moon of the system of a pack with this name.
fn moon_of(system: &str) -> String {
    format!(
        "[[body]]\nid = 'auth:/rim/{system}/rock'\nname = 'Rock'\nkind = 'moon'\n\
         radius = 1_500.0\nregion_grid = 5\ngm = 2.25e6\n"
    )
}

fn rock(system: &str) -> PathId {
    id(&format!("auth:/rim/{system}/rock"))
}

/// What a plan of a jump between systems has to give for this many hours and units.
fn takes(core: &Core, body: &PathId) -> (u64, u32) {
    let plan = core
        .jump_plan(body)
        .unwrap_or_else(|e| panic!("{body}: {e}"));
    (plan.time.0, plan.fuel)
}

/// Checks that the plan and the command refuse a jump to `body` with this, and change nothing.
fn no_jump(core: &mut Core, body: &PathId, error: CommandError) {
    let before = all(core);
    assert_eq!(core.jump_plan(body), Err(error.clone()), "{body}");
    assert_eq!(all(core), before, "{body}");
    refused_unchanged(core, Command::JumpTo { body: body.clone() }, error);
}

#[test]
fn a_jump_between_systems_takes_12_hours_and_6_more_and_a_unit_for_each_light_year() {
    const HOUR: u64 = GameTime::HOUR.0;
    for (name, distance, hours, fuel) in [
        ("none", 0.0, 12 * HOUR, 0),
        ("a-quarter", 0.25, 13 * HOUR + HOUR / 2, 1),
        ("four", 4.0, 36 * HOUR, 4),
        ("the-range", 20.0, 132 * HOUR, 20),
    ] {
        let records = far_records(40, Some(20.0)) + &system_at("near", distance);
        let setting = setting_of(&format!("far-{name}"), &records);
        let mut core = in_flight(&setting, 7);
        let near = core.systems_near(distance).unwrap();
        let found = near.iter().find(|near| near.id == id("auth:/rim/near"));
        assert_eq!(found.map(|near| near.distance), Some(distance), "{name}");
        let [before, had] = [core.time().0, u64::from(wren(&core).fuel)];

        assert_eq!(takes(&core, &rock("near")), (hours, fuel), "{name}");
        jump_to(&mut core, "auth:/rim/near/rock");
        assert_eq!(core.time().0, before + hours, "{name}");
        assert_eq!(u64::from(wren(&core).fuel), had - u64::from(fuel), "{name}");
        assert_eq!(core.player().position.body, rock("near"), "{name}");
        let last = core.facts().last().unwrap().kind().clone();
        let jumped = PlayerFact::Jumped {
            to: core.player().position.clone(),
            fuel: 40 - fuel,
        };
        assert_eq!(last, FactKind::Player(jumped), "{name}");
        let replayed = replay(&setting, 7, core.facts()).unwrap();
        assert_eq!(replayed.state_hash(), core.state_hash(), "{name}");
    }
}

/// The places of two systems are not in one frame, so the ship arrives over the same place of the
/// goal as it was over the body that it left.
#[test]
fn a_jump_between_systems_arrives_over_the_same_place_of_the_goal() {
    let records = far_records(40, Some(20.0)) + &system_at("near", 3.0);
    let setting = setting_of("far-place", &records);
    let mut core = in_flight(&setting, 7);
    for coordinates in [[900.0, -2_000.0, 300.0], [0.0, 0.0, -5_000.0]] {
        // The bodies of a pack here are all at the origin of their system, and a line between
        // two of those cannot be told in any case: the generated planet is not.
        for (from, to) in [
            (MOONS[0], "auth:/rim/near/rock"),
            ("auth:/rim/near/rock", MOONS[0]),
            ("auth:/rim/near/rock", "gen:/rim/s0-0/planet-1"),
        ] {
            teleport(&mut core, &at(from, coordinates));
            jump_to(&mut core, to);
            let arrived = core.player().position.clone();
            let expected = arrival_along(&core, to, unit(coordinates));
            assert_eq!(arrived.body, expected.body);
            let apart = distance(arrived.coordinates, expected.coordinates);
            assert!(apart < 1.0e-9, "{arrived:?} {expected:?}");
        }
    }
}

/// R5 and A6: why a jump is not possible, one answer for each case.
#[test]
fn a_jump_between_systems_that_cannot_be_says_why_and_changes_nothing() {
    let away = format!(
        "{}[[system]]\nid = 'auth:/rim/dark'\nname = 'Dark'\n\
         [[realm]]\nid = 'auth:/other'\nname = 'Other'\n\
         [[system]]\nid = 'auth:/other/there'\nname = 'There'\nposition = [0.0, 0.0, 0.0]\n\
         [[body]]\nid = 'auth:/other/there/rock'\nname = 'Rock'\nkind = 'moon'\n\
         radius = 1_500.0\ngm = 1.0\n",
        moon_of("dark")
    );
    let systems = system_at("near", 8.0) + &system_at("edge", 20.0) + &system_at("past", 20.5);
    let records = far_records(40, Some(20.0)) + &systems + &away;
    let setting = setting_of("far-refused", &records);
    let mut core = in_flight(&setting, 7);

    let off_the_map = |body: &str| (id(body), CommandError::OffTheMap(id(body)));
    let past = CommandError::OutOfRange {
        body: rock("past"),
        distance: LightYears(20.5),
        range: LightYears(20.0),
    };
    for (body, error) in [
        (rock("past"), past),
        off_the_map("auth:/rim/dark/rock"),
        off_the_map("auth:/other/there/rock"),
    ] {
        no_jump(&mut core, &body, error);
    }
    assert_eq!(takes(&core, &rock("edge")).1, 20);

    // The tank holds 40: 16 are gone, and 20 more, and 8 do not fit into the 4 that are left.
    jump_to(&mut core, "auth:/rim/near/rock");
    jump_to(&mut core, MOONS[0]);
    jump_to(&mut core, "auth:/rim/edge/rock");
    let before = all(&core);
    for body in [id(MOONS[0]), rock("near")] {
        let needed = if body == id(MOONS[0]) { 20 } else { 12 };
        let found = core.jump_plan(&body);
        assert!(
            matches!(found, Err(CommandError::TooLittleFuel { needed: n, there: 4, .. }) if n == needed),
            "{found:?}"
        );
        assert_eq!(all(&core), before);
    }

    // The system that the ship is in is not on the map.
    teleport(&mut core, &at("auth:/rim/dark/rock", [0.0, 0.0, 5_000.0]));
    let not_on_map = CommandError::Map(MapError::NotOnMap);
    // The player can be elsewhere than the ship, so the text speaks of the ship.
    let said = "the system that the ship is in is not on the map";
    assert_eq!(not_on_map.to_string(), said);
    no_jump(&mut core, &rock("near"), not_on_map);

    // No drive: another system is out of reach, and a body of the own one is not.
    let records = far_records(40, None) + &system_at("near", 3.0) + &away;
    let setting = setting_of("far-no-drive", &records);
    let mut core = in_flight(&setting, 7);
    for body in [rock("near"), rock("dark")] {
        no_jump(&mut core, &body, CommandError::NoJumpDrive);
    }
    assert_eq!(takes(&core, &id(MOONS[1])), (jump::IN_SYSTEM.0, 0));
}

/// A plan from the ground measures from the system of the ship, not from that of the player.
#[test]
fn a_plan_measures_from_the_system_of_the_ship_also_when_the_player_is_elsewhere() {
    let systems = system_at("near", 8.0) + &system_at("far", 27.0);
    let setting = setting_of("far-away", &(far_records(40, Some(20.0)) + &systems));
    let mut core = new_game(&setting, 7);
    let above = at("auth:/rim/near/rock", [0.0, 0.0, 1_600.0]);
    let to = core.ground(&above).unwrap().unwrap();
    teleport(&mut core, &to);
    assert_eq!(takes(&core, &rock("near")).1, 8);
    let here = CommandError::AlreadyThere(id(MOONS[0]));
    assert_eq!(core.jump_plan(&id(MOONS[0])), Err(here));
    // 19 light years from the player, 27 from the ship.
    assert!(matches!(
        core.jump_plan(&rock("far")),
        Err(CommandError::OutOfRange { distance, .. }) if distance == LightYears(27.0)
    ));
}

/// The furthest that a drive reaches takes less than the longest wait, in one fact of each.
#[test]
fn the_longest_jump_takes_less_than_the_longest_wait() {
    let records = far_records(100, Some(100.0)) + &system_at("far", 100.0);
    let setting = setting_of("far-longest", &records);
    let mut core = in_flight(&setting, 7);
    let longest = (12 + 6 * 100) * GameTime::HOUR.0;
    assert_eq!(takes(&core, &rock("far")), (longest, 100));
    assert!(longest < MOST_WAIT.0);
    jump_to(&mut core, "auth:/rim/far/rock");
    assert_eq!(wren(&core).fuel, 0);
    let replayed = replay(&setting, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// A2: the macro ticks that a jump between systems covers ran, in order and before its fact, and
/// a replay reaches the same state.
#[test]
fn a_jump_between_systems_runs_the_ticks_that_it_covers_and_replays_to_the_same_state() {
    let records = far_records(40, Some(20.0))
        + &system_at("near", 4.25)
        + "[[item_kind]]\nid = 'ore'\nname = 'Ore'\n"
        + &market_text(
            "auth:/rim/lode/pebble/r0-3-3/site-1/market",
            [50, 50, 100, 3, 1, 10, 5, 20],
        );
    let setting = setting_of("far-ticks", &records);
    let [mut jumping, mut waiting] = [in_flight(&setting, 7), in_flight(&setting, 7)];
    // 37.5 hours, from the half hour at which the take-off ends: the hours 1 to 38.
    let ticks = jumping.macro_ticks();
    let facts = jumping.facts().len();
    jump_to(&mut jumping, "auth:/rim/near/rock");
    wait(&mut waiting, 37 * GameTime::HOUR.0 + GameTime::HOUR.0 / 2);
    assert_eq!(jumping.macro_ticks(), ticks + 38);
    let (last, before) = jumping.facts()[facts..].split_last().unwrap();
    assert_eq!(before, &waiting.facts()[facts..]);
    assert!(before.len() > 2, "the ticks made no facts: {before:?}");
    let times: Vec<_> = before.iter().map(Fact::time).collect();
    assert!(times.is_sorted(), "{times:?}");
    assert!(matches!(
        last.kind(),
        FactKind::Player(PlayerFact::Jumped { .. })
    ));
    let replayed = replay(&setting, 7, jumping.facts()).unwrap();
    assert_eq!(replayed.state_hash(), jumping.state_hash());
    assert_eq!(replayed.facts(), jumping.facts());
}

/// The demo's ship, from the demo's start: to a generated star and back.
#[test]
fn the_demo_ship_jumps_from_the_demos_system_to_a_generated_star_and_back() {
    let mut core = in_flight(&DEMO, 7);
    let home = core.player().position.body.clone();
    let range = wren(&core).jump_range.expect("the demo's ship has a drive");
    let near = core.systems_near(range).unwrap();
    let there = near
        .iter()
        .find(|near| near.id.layer() == Layer::Gen)
        .unwrap();
    let (star, distance) = (there.id.child("star").unwrap(), there.distance);
    assert_eq!(core.body(&star).unwrap().region_grid, None);
    for target in [star.clone(), home.clone()] {
        let fuel = wren(&core).fuel;
        jump_to(&mut core, target.as_str());
        assert_eq!(core.player().position.body, target);
        assert_eq!(fuel - wren(&core).fuel, distance.ceil() as u32);
    }
    let replayed = replay(&DEMO, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// An empty tank fills in 10 standard days.
const FULL: u64 = 10 * GameTime::DAY.0;

/// What a tank of `capacity` that held `fuel` has `time` units later (ADR 0020, D38).
fn filled(fuel: u32, capacity: u32, time: u64) -> u32 {
    let more = u128::from(time) * u128::from(capacity) / u128::from(FULL);
    let all = u128::from(fuel) + more;
    all.min(u128::from(capacity.max(fuel))) as u32
}

/// [`far_records`] without generated systems, so that any tank and range load.
fn lone_records(tank: u32, range: f64) -> String {
    far_records(tank, Some(range)).replacen("system_grid = 16\n", "", 1)
}

/// The last second before a unit is there, and the one at which it is. The tank fills while the
/// player does nothing, and the plan says when it has what a jump needs.
#[test]
fn an_empty_tank_gets_each_unit_at_its_time_and_is_full_after_10_days() {
    let systems = system_at("near", 13.0) + &system_at("far", 13.5) + &system_at("mid", 8.0);
    let setting = setting_of("fill-units", &(far_records(13, Some(20.0)) + &systems));
    let mut core = in_flight(&setting, 7);
    let never = CommandError::TooLittleFuel {
        needed: 14,
        there: 13,
        ready: None,
    };
    no_jump(&mut core, &rock("far"), never);
    jump_to(&mut core, "auth:/rim/near/rock");
    assert_eq!(wren(&core).fuel, 0);
    let empty = core.time().0;
    // The time at which unit k is there: 10 days in 13 parts, which do not divide them.
    let at = |k: u32| empty + (u64::from(k) * FULL).div_ceil(13);
    let back = MOONS[0];
    let short = |there| CommandError::TooLittleFuel {
        needed: 13,
        there,
        ready: Some(GameTime(at(13))),
    };
    no_jump(&mut core, &id(back), short(0));
    // Fewer than the tank holds: the time is rounded up.
    let five = CommandError::TooLittleFuel {
        needed: 5,
        there: 0,
        ready: Some(GameTime(at(5))),
    };
    no_jump(&mut core, &rock("mid"), five);
    for k in 1..=13 {
        let units = at(k) - 1 - core.time().0;
        wait(&mut core, units);
        assert_eq!(wren(&core).fuel, k - 1, "{k}");
        no_jump(&mut core, &id(back), short(k - 1));
        wait(&mut core, 1);
        assert_eq!(wren(&core).fuel, k, "{k}");
    }
    assert_eq!(core.time().0, empty + FULL);
    wait(&mut core, FULL);
    assert_eq!(wren(&core).fuel, 13);
    jump_to(&mut core, back);
    assert_eq!(wren(&core).fuel, 0);
}

/// A jump takes from the tank what its distance gives, whether the tank is full or filling, and
/// the tank does not fill in a jump. One inside a system takes nothing.
#[test]
fn a_jump_takes_its_fuel_from_a_filling_tank_and_the_tank_does_not_fill_in_it() {
    let records = far_records(40, Some(20.0)) + &system_at("near", 20.0);
    let setting = setting_of("fill-in-jump", &records);
    let mut core = in_flight(&setting, 7);
    jump_to(&mut core, "auth:/rim/near/rock");
    jump_to(&mut core, MOONS[0]);
    assert_eq!(wren(&core).fuel, 0);
    // 100 hours give 16 units and two thirds of one.
    wait(&mut core, 100 * GameTime::HOUR.0);
    assert_eq!(wren(&core).fuel, 16);
    jump_to(&mut core, MOONS[1]);
    assert_eq!(wren(&core).fuel, 16);
    // The 2 units of the third that had started are lost with the fact.
    wait(&mut core, 30 * GameTime::HOUR.0);
    assert_eq!(wren(&core).fuel, 21);
    jump_to(&mut core, "auth:/rim/near/rock");
    assert_eq!(wren(&core).fuel, 1);
    let replayed = replay(&setting, 7, core.facts()).unwrap();
    assert_eq!(replayed.ship().unwrap(), core.ship().unwrap());
    let save = core.save().unwrap();
    let (loaded, _) = Core::load(setting, &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.ship().unwrap(), core.ship().unwrap());
    assert_eq!(
        loaded.jump_plan(&id(MOONS[0])),
        core.jump_plan(&id(MOONS[0]))
    );
}

/// What the fuel is after waits and jumps, by a model: the fuel of the last jump and the time
/// since it.
#[test]
fn the_fuel_follows_from_the_last_jump_and_the_time_since() {
    // Where the ship can be, and how far along one line from Lode.
    const PLACES: [(&str, f64); 4] = [
        ("auth:/rim/lode/pebble", 0.0),
        ("auth:/rim/lode/pebble-2", 0.0),
        ("auth:/rim/a/rock", 3.0),
        ("auth:/rim/b/rock", 13.0),
    ];
    let tank = prop_oneof![0..60_u32, Just(u32::MAX), any::<u32>()];
    // A wait, or a jump to one of the places.
    let part = prop_oneof![1..=4 * GameTime::DAY.0, 0..200 * GameTime::HOUR.0];
    let act = prop_oneof![part.prop_map(Err), (0..4_usize).prop_map(Ok)];
    let acts = vec(act, 0..20);
    proptest!(ProptestConfig::with_cases(64), |(tank in tank, acts in acts)| {
        let systems = system_at("a", 3.0) + &system_at("b", 13.0);
        let setting = setting_of("fill-model", &(lone_records(tank, 100.0) + &systems));
        let mut core = in_flight(&setting, 7);
        let (mut fuel, mut since, mut here) = (tank, 0, 0);
        for act in acts {
            let now = core.time().0;
            match act {
                Err(units) => wait(&mut core, units),
                Ok(there) if there == here => {}
                Ok(there) => {
                    let had = filled(fuel, tank, now - since);
                    let cost = (PLACES[there].1 - PLACES[here].1).abs().ceil() as u32;
                    let command = Command::JumpTo { body: id(PLACES[there].0) };
                    if had < cost {
                        let refused = core.command(command);
                        let refused_for_fuel = matches!(
                            refused,
                            Err(CommandError::TooLittleFuel { needed, there, .. })
                                if needed == cost && there == had
                        );
                        prop_assert!(refused_for_fuel, "{:?}", refused);
                        prop_assert_eq!(core.time().0, now);
                    } else {
                        prop_assert!(core.command(command).is_ok());
                        (fuel, since, here) = (had - cost, core.time().0, there);
                    }
                }
            }
            let expected = filled(fuel, tank, core.time().0 - since);
            prop_assert_eq!(wren(&core).fuel, expected);
        }
        let replayed = replay(&setting, 7, core.facts()).unwrap();
        prop_assert_eq!(replayed.state_hash(), core.state_hash());
        prop_assert_eq!(replayed.ship().unwrap(), core.ship().unwrap());
    });
}

/// A changed pack: a tank that is smaller than what it holds keeps it and does not fill, and a
/// larger one fills from the last jump. A ship that has only taken off has the fuel of its line,
/// and fills from the start of the game.
#[test]
fn a_tank_that_a_pack_made_smaller_keeps_its_fuel_and_a_larger_one_fills() {
    let systems = system_at("near", 5.0);
    let of = |name: &str, tank| setting_of(name, &(lone_records(tank, 20.0) + &systems));
    let [made, smaller, larger, none] = [
        of("tank-made", 40),
        of("tank-smaller", 13),
        of("tank-larger", u32::MAX),
        of("tank-none", 0),
    ];
    let load = |setting: &Setting, core: &Core| {
        let save = core.save().unwrap();
        Core::load(setting.clone(), &save).unwrap().0
    };

    // Only taken off: the line says 40.
    let mut core = in_flight(&made, 7);
    wait(&mut core, GameTime::DAY.0);
    for (setting, tank) in [(&smaller, 13), (&larger, u32::MAX), (&none, 0)] {
        let found = wren(&load(setting, &core));
        assert_eq!(found.fuel_capacity, tank);
        assert_eq!(found.fuel, filled(40, tank, core.time().0), "{tank}");
    }

    // 35 are left after a jump.
    jump_to(&mut core, "auth:/rim/near/rock");
    let jumped = core.time().0;
    for (setting, tank) in [(&smaller, 13), (&larger, u32::MAX), (&none, 0)] {
        let mut found = load(setting, &core);
        assert_eq!(wren(&found).fuel, 35, "{tank}");
        wait(&mut found, 3 * GameTime::DAY.0);
        let since = found.time().0 - jumped;
        assert_eq!(wren(&found).fuel, filled(35, tank, since), "{tank}");
        // What is left over a smaller tank is spent, and then the tank fills to its own size.
        jump_to(&mut found, MOONS[0]);
        let left = wren(&found).fuel;
        assert_eq!(left, filled(35, tank, since) - 5, "{tank}");
        let again = load(setting, &found);
        assert_eq!(wren(&again).fuel, left);
    }
}

/// A clock near the end of time: nothing runs over, and a time that the clock cannot count to is
/// not given.
#[test]
fn a_tank_near_the_end_of_time_is_full_and_gives_no_time_that_the_clock_cannot_count_to() {
    let records = far_records(13, Some(20.0)) + &system_at("near", 13.0);
    let setting = setting_of("fill-end", &records);
    // A jump takes 90 hours, and the tank 240 to fill: the jump ends 100 hours before the end.
    let mut core = in_flight(&setting, 7);
    let jump = 90 * GameTime::HOUR.0;
    let starts = u64::MAX - 100 * GameTime::HOUR.0 - jump;
    core = at_the_time(&setting, &mut core, starts);
    jump_to(&mut core, "auth:/rim/near/rock");
    assert_eq!(wren(&core).fuel, 0);
    let never = CommandError::TooLittleFuel {
        needed: 13,
        there: 0,
        ready: None,
    };
    no_jump(&mut core, &id(MOONS[0]), never);
    wait(&mut core, 100 * GameTime::HOUR.0);
    assert_eq!(core.time().0, u64::MAX);
    assert_eq!(wren(&core).fuel, 5);
    assert_eq!(core.jump_plan(&id(MOONS[0])), Err(CommandError::EndOfTime));

    // The largest tank that there is, over the whole of time.
    let setting = setting_of(
        "fill-largest",
        &(lone_records(u32::MAX, 20.0) + &system_at("near", 13.0)),
    );
    let mut core = in_flight(&setting, 7);
    jump_to(&mut core, "auth:/rim/near/rock");
    let core = at_the_time(&setting, &mut core, u64::MAX);
    assert_eq!(wren(&core).fuel, u32::MAX);
}

/// A settlement and a site of another kind on the second moon of [`far_records`].
const YARD_AND_PIT: &str = "
[[site]]
id = 'auth:/rim/lode/pebble-2/r0-3-3/yard'
name = 'Yard'
kind = 'settlement'
position = [0.5, 0.5]
[[site]]
id = 'auth:/rim/lode/pebble-2/r0-2-2/pit'
name = 'Pit'
kind = 'wild'
position = [0.5, 0.5]
";

/// A landing at a settlement fills the tank, and its fact holds that. Elsewhere it does not, and
/// the fact holds what the tank has when the ship is down.
#[test]
fn a_landing_at_a_settlement_fills_the_tank_and_one_elsewhere_does_not() {
    let records = far_records(40, Some(20.0)) + &system_at("near", 20.0) + YARD_AND_PIT;
    let setting = setting_of("fill-landing", &records);
    for (site, settlement) in [
        ("auth:/rim/lode/pebble-2/r0-3-3/yard", true),
        ("auth:/rim/lode/pebble-2/r0-2-2/pit", false),
    ] {
        let mut core = in_flight(&setting, 7);
        jump_to(&mut core, "auth:/rim/near/rock");
        jump_to(&mut core, MOONS[0]);
        jump_to(&mut core, MOONS[1]);
        let found = core.landing_sites().unwrap();
        assert!(found.iter().any(|found| found.id == id(site)), "{found:?}");
        // A unit comes in 6 hours: the second one comes while the ship lands.
        wait(&mut core, 12 * GameTime::HOUR.0 - GameTime::HOUR.0 / 4);
        assert_eq!(wren(&core).fuel, 1);
        land(&mut core, site);
        let expected = if settlement {
            40
        } else {
            filled(0, 40, 12 * GameTime::HOUR.0 + GameTime::HOUR.0 / 4)
        };
        assert_eq!(wren(&core).fuel, expected, "{site}");
        let Some(FactKind::Player(PlayerFact::SetDown { fuel, .. })) =
            core.facts().last().map(Fact::kind)
        else {
            panic!("{:?}", core.facts())
        };
        assert_eq!(*fuel, expected, "{site}");
        let replayed = replay(&setting, 7, core.facts()).unwrap();
        assert_eq!(replayed.ship().unwrap(), core.ship().unwrap());
        let save = core.save().unwrap();
        let (loaded, _) = Core::load(setting.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(loaded.ship().unwrap(), core.ship().unwrap());
    }
}

/// The IDs of the systems that [`Core::jump_goals`] gives, by name where a pack has them.
fn goals(core: &Core) -> Result<Vec<String>, CommandError> {
    let found = core.jump_goals()?;
    Ok(found.iter().map(|near| near.id.to_string()).collect())
}

/// R5: the systems that a full tank reaches from the system of the ship, and with none of them
/// the reason, never an empty list.
#[test]
fn the_systems_in_reach_of_the_drive_are_given_from_the_system_of_the_ship_or_why_there_is_none() {
    let bare = format!(
        "[[system]]\nid = 'auth:/rim/bare'\nname = 'Bare'\nposition = [{:?}, 0.0, 0.0]\n",
        2.0 * LIGHT_YEAR
    );
    let systems = system_at("near", 3.0) + &system_at("edge", 13.0) + &system_at("past", 13.5);
    // The tank reaches 13 light years, and the drive 20.
    let setting = setting_of("goals", &(far_records(13, Some(20.0)) + &systems + &bare));
    let mut core = new_game(&setting, 7);
    let found = core.jump_goals().unwrap();
    // Those of the map, but for its own and for one without a body.
    let mut expected = core.systems_near(13.0).unwrap();
    expected.retain(|near| !["auth:/rim/lode", "auth:/rim/bare"].contains(&near.id.as_str()));
    assert_eq!(found, expected);
    let found = goals(&core).unwrap();
    assert!(found.iter().any(|id| id == "auth:/rim/near"), "{found:?}");
    assert!(found.iter().any(|id| id == "auth:/rim/edge"), "{found:?}");
    assert!(found.iter().any(|id| id.starts_with("gen:")), "{found:?}");
    assert!(found.iter().all(|id| id != "auth:/rim/past"), "{found:?}");
    // The same when the player is in another system, and after a jump with what is left.
    let above = at("auth:/rim/near/rock", [0.0, 0.0, 1_600.0]);
    let to = core.ground(&above).unwrap().unwrap();
    teleport(&mut core, &to);
    assert_eq!(goals(&core), Ok(found.clone()));

    // With a ship that cannot give a goal, why.
    let none = |reach| {
        Err(CommandError::NothingInReach {
            reach: LightYears(reach),
        })
    };
    let far = system_at("past", 20.5) + &bare;
    let lonely = setting_of("goals-none", &(lone_records(40, 20.0) + &far));
    let core = new_game(&lonely, 7);
    let before = all(&core);
    assert_eq!(goals(&core), none(20.0));
    assert_eq!(all(&core), before);
    // The tank is what is short.
    let small = lone_records(13, 20.0) + &system_at("past", 13.5);
    let core2 = new_game(&setting_of("goals-small", &small), 7);
    assert_eq!(goals(&core2), none(13.0));

    // A full tank reaches over more cells than a query reads: 100 light years are 189 of these.
    let wide = far_records(100, Some(100.0)).replacen("system_grid = 16", "system_grid = 1000", 1)
        + "[[generator_params]]\nid = 'galaxy'\nparams.cell_size = 5.0e15\n";
    let core = new_game(&setting_of("goals-wide", &wide), 7);
    assert_eq!(goals(&core), Err(CommandError::Map(MapError::TooWide)));

    // In a system that is not on the map.
    let dark = "[[system]]\nid = 'auth:/rim/dark'\nname = 'Dark'\n".to_owned() + &moon_of("dark");
    let setting = setting_of("goals-dark", &(far_records(40, Some(20.0)) + &dark));
    let mut core = in_flight(&setting, 7);
    teleport(&mut core, &at("auth:/rim/dark/rock", [0.0, 0.0, 5_000.0]));
    assert_eq!(goals(&core), Err(CommandError::Map(MapError::NotOnMap)));

    let core = new_game(&setting_of("goals-no-drive", &far_records(40, None)), 7);
    assert_eq!(goals(&core), Err(CommandError::NoJumpDrive));
    let core = new_game(&setting_of("goals-no-ship", SMALL), 7);
    assert_eq!(goals(&core), Err(CommandError::NoShip));
}

/// The plan of a refit gives the reach of the drive after it: the smaller of the range and of the
/// light years that a full tank holds.
#[test]
fn the_plan_of_a_refit_gives_the_reach_of_the_drive_after_it() {
    let tank = |id: &str, capacity: u32| {
        format!(
            "[[module_kind]]\nid = '{id}'\nname = 'Tank'\nrole = 'fuel-tank'\nmass = 500.0\n\
             price = 0\nsize = [1, 1, 1]\njoins = ['front', 'back']\nfuel_capacity = {capacity}\n"
        )
    };
    let records =
        far_records(40, Some(20.0)) + &tank("small", 13) + &tank("huge", u32::MAX) + YARD_AND_PIT;
    let setting = setting_of("refit-reach", &records);
    let mut core = in_flight(&setting, 7);
    jump_to(&mut core, MOONS[1]);
    land(&mut core, "auth:/rim/lode/pebble-2/r0-3-3/yard");
    let plan = |bay, module: &str| core.refit_plan(bay, module).unwrap();
    // The tank is in bay 0, and the drive in bay 1.
    for (bay, module, range, reach) in [
        (0, "small", Some(20.0), Some(13.0)),
        (0, "huge", Some(20.0), Some(20.0)),
        (0, "", Some(20.0), Some(0.0)),
        (1, "", None, None),
    ] {
        let found = plan(bay, module);
        assert_eq!(
            (found.jump_range, found.reach),
            (range, reach),
            "{bay} {module}"
        );
    }
}

// -- animals that act (docs/adr/0022-life-wildlife-and-combat.md) ------------------------

/// The setting of `fixtures/fight/` with one species of pack hunter, of this size and density,
/// which goes at 0.5 m/s, in place of its species.
fn hunted(size: f64, density: f64) -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fight");
    let records = include_str!("fixtures/fight/pack/records/world.toml");
    let (start, rest) = records.split_once("[[species]]").unwrap();
    let (_, end) = rest.split_once("[[item_kind]]").unwrap();
    let crowd = format!(
        "[[species]]\nid = 'auth:/run/home/flat/stalker'\nbody_plan = 'quadruped'\n\
         size = {size:?}\ndiet = 'meat'\nbehaviour = 'pack-hunter'\nspeed = 0.5\n\
         density = {density:?}\nbiomes = ['equatorial-lowland']\n\
         proportions = [0.4, 0.5, 0.3]\ncolour = 1\n\n"
    );
    let text = format!("{start}{crowd}[[item_kind]]{end}");
    let path = fixtures.join("setting.toml");
    let setting = Setting::load_with_text(&path, "fight", "records/world.toml", &text);
    setting.unwrap_or_else(|error| panic!("{error}"))
}

/// Small hunters, which a blow without a weapon kills and of which many hits are needed to kill
/// the player, and huge ones, which attack from 51 m, so that many are in reach and the first hit
/// comes in a few steps, and which kill with one.
static HUNTED: LazyLock<[Setting; 2]> =
    LazyLock::new(|| [hunted(0.2, 100.0), hunted(100.0, 10_000.0)]);

/// Issue 314, A3: a fight leaves the same log and the same state wherever the commits fell. In
/// each the player is hurt. With small hunters they are hurt once or more and then kill one; huge
/// ones kill them. About half of the cases have each.
#[test]
fn the_log_of_a_fight_does_not_depend_on_where_the_commits_fell() {
    // A count of its own, which the gate's does not reach: a long fight takes half a second in a
    // debug build. The gate's seed reaches it.
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: 56,
        source_file: Some(file!()),
        ..ProptestConfig::default()
    });
    let inputs = (
        any::<u64>(),
        proptest::bool::weighted(0.5),
        0.0..std::f64::consts::TAU,
        0.0..0.9,
        1..200 * STEP,
        1..40_u32,
        vec((0..70_u32, any::<bool>()), 2..4),
        any::<bool>(),
        any::<f64>().prop_filter("finite", |x| x.is_finite()),
        any::<bool>(),
    );
    let result = runner.run(
        &inputs,
        |(seed, small, way, by, before, every, parts, twice, heading, walks)| {
            let setting = &HUNTED[usize::from(!small)];
            let run = |commits: bool| {
                let mut core = new_game(setting, seed);
                let now = core.time().0;
                wait(&mut core, 2 * HOUR - now % HOUR - before);
                // Beside the nearest of the crowd, as it is now.
                let here = core.player().position.coordinates;
                let off = |one: &Entity| {
                    let [a, b] = [one.position.coordinates, here];
                    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>()
                };
                let near = core.nearby(300.0).unwrap().into_iter();
                let hunters = near.filter(|one| one.kind == EntityKind::Animal);
                let mut to = hunters
                    .min_by(|a, b| off(a).total_cmp(&off(b)))
                    .unwrap()
                    .position;
                to.coordinates[1] += by * way.cos();
                to.coordinates[2] += by * way.sin();
                let to = core.ground(&to).unwrap().unwrap();
                teleport(&mut core, &to);
                if walks {
                    core.set_move_input([0.0, 0.1], heading);
                }
                let cut = |core: &mut Core| {
                    if commits {
                        // A command that is refused still logs the steps before it, and ends no
                        // fight. A dead player is refused it too.
                        assert!(core.command(refused()).is_err());
                        core.save().unwrap();
                    }
                };
                let mut steps = 0;
                let mut step = |core: &mut Core| {
                    let events = core.step().unwrap();
                    steps += 1;
                    if steps % every == 0 {
                        cut(core);
                    }
                    events
                };
                let hurts = |events: Vec<Event>| {
                    let hurt = |one: &&Event| matches!(one, Event::Hurt { .. });
                    events.iter().filter(hurt).count()
                };
                let mut hurt = 0;
                let wanted = if small && twice { 2 } else { 1 };
                for _ in 0..3_000 {
                    if hurt < wanted && !core.condition().dead {
                        hurt += hurts(step(&mut core));
                    }
                }
                assert!(hurt >= wanted);
                for &(count, commit) in &parts {
                    for _ in 0..count {
                        if !core.condition().dead {
                            step(&mut core);
                        }
                    }
                    if commit {
                        cut(&mut core);
                    }
                }
                let mut kills = 0;
                if !core.condition().dead {
                    // Without a weapon, at the nearest in reach.
                    core.attack(None, 0.0, 0.0).unwrap();
                    let events = step(&mut core);
                    let killed = |one: &&Event| matches!(one, Event::Killed { .. });
                    kills += events.iter().filter(killed).count();
                }
                if small {
                    assert_eq!((kills, core.condition().dead), (1, false));
                } else {
                    assert_eq!((kills, core.condition().dead), (0, true));
                }
                assert!(core.command(refused()).is_err());
                core
            };
            let (whole, cut) = (run(false), run(true));
            prop_assert_eq!(cut.facts(), whole.facts());
            prop_assert_eq!(cut.state_hash(), whole.state_hash());
            prop_assert_eq!(cut.save().unwrap(), whole.save().unwrap());
            prop_assert_eq!(cut.nearby(300.0), whole.nearby(300.0));
            let replayed = replay(setting, seed, whole.facts()).unwrap();
            prop_assert_eq!(replayed.state_hash(), whole.state_hash());
            Ok(())
        },
    );
    result.unwrap_or_else(|error| panic!("{error}"));
}
