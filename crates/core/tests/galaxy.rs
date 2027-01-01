//! The systems in reach and the bodies to choose from, through the core's API. The decisions are
//! in `docs/adr/0019-generated-systems.md`.

use std::{collections::BTreeMap, fs, path::Path, process, sync::LazyLock};

use palimpsest_core::{
    command::{Command, Core},
    fact::Position,
    galaxy_map::{LIGHT_YEAR, MOST_CELLS, MapError, NearSystem},
    generators::{Cell, Content, GenerateError, Generator, GeneratorSet, Params},
    path_id::PathId,
    record::RecordType,
    setting::Setting,
};
use proptest::prelude::*;

fn load(path: &str) -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    Setting::load(&root.join(path)).unwrap_or_else(|e| panic!("{e}"))
}

static DEMO: LazyLock<Setting> = LazyLock::new(|| load("../../settings/demo/setting.toml"));
/// A realm `auth:/rim` with a grid of 16.
static GENERATED: LazyLock<Setting> =
    LazyLock::new(|| load("tests/fixtures/saves/v1-generated/setting.toml"));

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn new_game(setting: &Setting, seed: u64) -> Core {
    Core::new_game(setting.clone(), seed).unwrap_or_else(|e| panic!("{e}"))
}

/// A2 of #297.
#[test]
fn the_home_system_of_the_demo_is_in_reach_at_the_place_of_its_record() {
    let core = new_game(&DEMO, 7);
    let record = DEMO
        .record(RecordType::System, "auth:/corrowan/dassery")
        .unwrap();
    let said = record
        .get("position")
        .and_then(|at| at.as_array())
        .expect("a position");
    let said: Vec<_> = said.iter().filter_map(|x| x.as_float()).collect();

    let found = core.systems_near(0.0).unwrap();
    let [home] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(home.id, id("auth:/corrowan/dassery"));
    assert_eq!(home.name, "Dassery");
    assert_eq!(home.position.to_vec(), said);
    assert_eq!(home.distance, 0.0);

    // The demo starts inside its lattice, with generated systems around it.
    let near = core.systems_near(20.0).unwrap();
    assert_eq!(near[0], *home);
    let generated = |near: &NearSystem| near.id.path().starts_with("corrowan/s");
    assert!(
        near.len() > 1 && near[1..].iter().all(generated),
        "{near:?}"
    );
}

/// R3: the second realm gets no galaxy.
#[test]
fn the_second_realm_of_the_demo_has_no_generated_systems() {
    assert!(DEMO.system_grid("auth:/corrowan").is_some());
    assert!(DEMO.system_grid("auth:/ullendry").is_none());
}

/// R2: each body of a system, of a pack or generated, has what a player chooses by.
#[test]
fn the_bodies_of_a_system_have_a_name_a_kind_and_whether_they_have_regions() {
    let demo = new_game(&DEMO, 7);
    for (name, record) in DEMO.records(RecordType::Body) {
        let body = demo.body(&id(name)).unwrap();
        let said = record.get("name").and_then(|name| name.as_str());
        assert_eq!(Some(body.name.as_str()), said, "{name}");
        let regions = record.get("region_grid").is_some();
        assert_eq!(body.region_grid.is_some(), regions, "{name}");
    }

    let core = new_game(&GENERATED, 7);
    let bodies = core.system(&id("gen:/rim/s0-1"));
    assert!(bodies.len() > 2, "{bodies:?}");
    for body in &bodies {
        let slot = body.id.path().strip_prefix("rim/s0-1/").unwrap();
        assert_eq!(body.name, format!("RIM 0-1 {slot}"), "{}", body.id);
        assert_eq!(core.body(&body.id).as_ref(), Some(body));
        // Only a star has no regions.
        assert_eq!(body.region_grid.is_none(), slot == "star", "{}", body.id);
    }
}

/// A terrain that fits the small moons here and every generated body.
const TERRAIN: &str = "[[generator_params]]
id = 'terrain'
params.amplitude = 200.0
params.wavelength = 2_000.0
params.octaves = 4
";

/// A setting of one pack with these records and [`TERRAIN`]. `name` is that of its directory, one for each test.
fn setting_of(name: &str, records: &str) -> Setting {
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("galaxy-{name}-{}", process::id()));
    // A process that was killed can have left one, and its ID can come back.
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    fs::write(dir.join("setting.toml"), "id = 'scratch'\npacks = ['pack']").unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'pack'\nversion = '1.0.0'").unwrap();
    fs::write(
        dir.join("pack/records/a.toml"),
        format!("{records}{TERRAIN}"),
    )
    .unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// The place that a direct call of `galaxy` gives a cell of this realm.
fn place_of_cell(setting: &Setting, seed: u64, realm: &str, cell: Cell) -> [f64; 3] {
    let params = Params::Galaxy {
        grid: setting.system_grid(realm).unwrap(),
        cell,
        params: setting.generator_params().galaxy.clone(),
    };
    match GeneratorSet::standard().generate(seed, &id(realm), &params) {
        Ok(Content::Galaxy(system)) => system.position,
        other => panic!("{other:?}"),
    }
}

/// The distance in light years, as a straight line.
fn light_years(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [x, y, z] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (x * x + y * y + z * z).sqrt() / LIGHT_YEAR
}

fn listed(found: &[NearSystem]) -> Vec<(String, String, [f64; 3], f64)> {
    let listed = |near: &NearSystem| {
        let (id, name) = (near.id.as_str().to_owned(), near.name.clone());
        (id, name, near.position, near.distance)
    };
    found.iter().map(listed).collect()
}

/// Where the player of a case of the property is.
#[derive(Clone, Debug)]
enum Home {
    /// In `auth:/rim/lode`, at no cell, with this `position` if it has one.
    Lone(Option<[f64; 3]>),
    /// In the authored system at a cell, with a place in the cell for its `position` if it has one.
    Slot((u32, u32), Option<[f64; 3]>),
    /// On a generated body of the system of a cell.
    Generated((u32, u32)),
}

/// A `position` in a cell, from the part of the cell that it may be in, from 0 to 1 on each axis.
fn in_cell((i, j): (u32, u32), part: [f64; 3], size: f64) -> [f64; 3] {
    let across = |index: u32, part: f64| (f64::from(index) + 0.2 + 0.6 * part) * size;
    [
        across(i, part[0]),
        across(j, part[1]),
        (part[2] - 0.5) * 0.2 * size,
    ]
}

fn part() -> impl Strategy<Value = [f64; 3]> {
    let one = || prop_oneof![Just(0.0), Just(1.0), 0.0..1.0];
    [one(), one(), one()]
}

/// A place anywhere in units of cells: in a small lattice, on its edge or far outside it.
fn anywhere() -> impl Strategy<Value = [f64; 3]> {
    let one = || prop_oneof![Just(0.0), Just(8.0), -2.0..10.0, -1.0e6..1.0e6];
    (one(), one(), prop_oneof![Just(0.0), -1.0..1.0]).prop_map(|(x, y, z)| [x, y, z])
}

#[derive(Clone, Copy, Debug)]
enum Range {
    /// In units of cells.
    Cells(f64),
    Exactly(f64),
    /// The very distance of one of the systems, so that it is on the edge of the range.
    Of(prop::sample::Index),
}

fn range() -> impl Strategy<Value = Range> {
    prop_oneof![
        (0.0..12.0).prop_map(Range::Cells),
        any::<prop::sample::Index>().prop_map(Range::Of),
        prop_oneof![
            Just(0.0),
            Just(-0.0),
            Just(-1.0),
            Just(f64::NAN),
            Just(f64::INFINITY),
            any::<f64>(),
        ]
        .prop_map(Range::Exactly),
    ]
}

proptest! {
    /// A1 of #297, with R4: the systems that the query gives are those whose place is within the
    /// range, by a search of every cell here.
    #[test]
    fn systems_near_gives_the_systems_whose_place_is_within_the_range(
        seed: u64,
        // 0 is a realm without generated systems.
        grid in prop_oneof![Just(0u32), 1..=8u32],
        cell_size in prop_oneof![Just(5.0e16), 1.0..=1.0e18],
        home in prop_oneof![
            proptest::option::weighted(0.9, anywhere()).prop_map(Home::Lone),
            ((0..8u32, 0..8u32), proptest::option::of(part())).prop_map(|(c, p)| Home::Slot(c, p)),
            (0..8u32, 0..8u32).prop_map(Home::Generated),
        ],
        others in proptest::collection::btree_map(
            (0..8u32, 0..8u32), proptest::option::of(part()), 0..4),
        far in anywhere(),
        range in range(),
    ) {
        // A cell that the grid has, or with no grid none.
        let inside = |(i, j): (u32, u32)| if grid > 0 { (i % grid, j % grid) } else { (i, j) };
        let at = |cells: [f64; 3]| cells.map(|x| x * cell_size);
        // The authored systems of the realm: their `position`, and their cell if they are at one.
        type Own = (Option<[f64; 3]>, Option<(u32, u32)>);
        let mut own: BTreeMap<String, Own> = BTreeMap::new();
        for (cell, part) in others {
            let (i, j) = inside(cell);
            let position = part.map(|part| in_cell((i, j), part, cell_size));
            own.insert(format!("rim/s{i}-{j}"), (position, (grid > 0).then_some((i, j))));
        }
        own.insert("rim/far".to_owned(), (Some(at(far)), None));
        own.insert("rim/unmapped".to_owned(), (None, None));
        let (home_path, teleports_to) = match &home {
            Home::Lone(position) => {
                own.insert("rim/lode".to_owned(), (position.map(at), None));
                ("rim/lode".to_owned(), None)
            }
            Home::Slot(cell, part) => {
                let (i, j) = inside(*cell);
                let position = part.map(|part| in_cell((i, j), part, cell_size));
                let path = format!("rim/s{i}-{j}");
                own.insert(path.clone(), (position, (grid > 0).then_some((i, j))));
                (path, None)
            }
            Home::Generated(cell) => {
                let (i, j) = inside(*cell);
                let path = format!("rim/s{i}-{j}");
                own.insert("rim/lode".to_owned(), (Some(at(far)), None));
                if grid > 0 && !own.contains_key(&path) {
                    (path.clone(), Some(path))
                } else {
                    ("rim/lode".to_owned(), None)
                }
            }
        };
        let start = match teleports_to {
            Some(_) => "rim/lode",
            None => &home_path,
        };

        let system_grid = if grid > 0 { format!("system_grid = {grid}\n") } else { String::new() };
        let mut records = format!(
            "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n{system_grid}\
             [[realm]]\nid = 'auth:/aft'\nname = 'Aft'\nsystem_grid = 2\n\
             [[system]]\nid = 'auth:/aft/near'\nname = 'Near'\nposition = {far:?}\n\
             [[body]]\nid = 'auth:/{start}/pebble'\nname = 'Pebble'\nkind = 'moon'\n\
             radius = 1_500.0\nregion_grid = 5\n\
             [[player]]\nid = 'auth:/rim/player'\nbody = 'auth:/{start}/pebble'\n\
             position = [0.0, 0.0, -1.0]\n\
             [[generator_params]]\nid = 'galaxy'\nparams.cell_size = {cell_size:?}\n\
             [[generator_params]]\nid = 'system'\nparams.planet_chance = 1.0\n"
        );
        for (path, (position, _)) in &own {
            records += &format!("[[system]]\nid = 'auth:/{path}'\nname = 'Own {path}'\n");
            if let Some(position) = position {
                records += &format!("position = {position:?}\n");
            }
        }
        let setting = setting_of("property", &records);
        let mut core = new_game(&setting, seed);
        if let Some(path) = &teleports_to {
            let bodies = core.system(&id(&format!("gen:/{path}")));
            let body = bodies.into_iter().find(|body| body.region_grid.is_some()).unwrap();
            let to = Position { body: body.id, coordinates: [0.0, 0.0, body.radius.unwrap()] };
            core.command(Command::Teleport { to }).unwrap();
        }

        // Every cell and every authored system.
        let cell = |(i, j)| place_of_cell(&setting, seed, "auth:/rim", Cell { i, j });
        let mut all: Vec<(String, String, [f64; 3])> = Vec::new();
        for (i, j) in (0..grid).flat_map(|i| (0..grid).map(move |j| (i, j))) {
            if !own.contains_key(&format!("rim/s{i}-{j}")) {
                let system = format!("gen:/rim/s{i}-{j}");
                all.push((system, format!("RIM {i}-{j}"), cell((i, j))));
            }
        }
        for (path, (position, slot)) in &own {
            if let Some(place) = position.or_else(|| slot.map(cell)) {
                all.push((format!("auth:/{path}"), format!("Own {path}"), place));
            }
        }
        let is_home = |system: &str| system.split_once(":/").unwrap().1 == home_path;
        let here = all.iter().find(|(system, ..)| is_home(system)).map(|(.., place)| *place);
        let range = match range {
            Range::Cells(cells) => cells * cell_size / LIGHT_YEAR,
            Range::Exactly(range) => range,
            Range::Of(of) => here.map_or(1.0, |here| light_years(here, of.get(&all).2)),
        };

        let found = core.systems_near(range);
        let Some(here) = here else {
            prop_assert_eq!(found, Err(MapError::NotOnMap));
            return Ok(());
        };
        let mut expected: Vec<_> = all
            .into_iter()
            .map(|(system, name, place)| (system, name, place, light_years(here, place)))
            .filter(|(.., distance)| *distance <= range)
            .collect();
        expected.sort_by(|a, b| a.3.total_cmp(&b.3).then_with(|| id(&a.0).cmp(&id(&b.0))));
        prop_assert_eq!(listed(&found.unwrap()), expected);
    }
}

/// A realm with this grid and default cells, and the player in a system at this place, in cells.
fn lattice(name: &str, grid: u32, at: [f64; 3]) -> Core {
    new_game(&setting_of(name, &records_of_lattice(grid, at)), 7)
}

fn records_of_lattice(grid: u32, at: [f64; 3]) -> String {
    let position = at.map(|x| x * 5.0e16);
    format!(
        "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\nsystem_grid = {grid}\n\
         [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\nposition = {position:?}\n\
         [[body]]\nid = 'auth:/rim/lode/pebble'\nname = 'Pebble'\nkind = 'moon'\n\
         radius = 1_500.0\nregion_grid = 5\n\
         [[player]]\nid = 'auth:/rim/player'\nbody = 'auth:/rim/lode/pebble'\n\
         position = [0.0, 0.0, -1.0]\n"
    )
}

/// A6 of #297.
#[test]
fn an_authored_system_at_a_slot_without_a_position_has_the_place_of_its_cell() {
    let records = records_of_lattice(8, [4.0, 4.0, 0.0])
        + "[[system]]\nid = 'auth:/rim/s3-4'\nname = 'Own'\n";
    let setting = setting_of("slot", &records);
    let cell = Cell { i: 3, j: 4 };
    for seed in [0, 7, 8, u64::MAX] {
        let found = new_game(&setting, seed)
            .systems_near(f64::INFINITY)
            .unwrap();
        let own: Vec<_> = found
            .iter()
            .filter(|near| near.id.path() == "rim/s3-4")
            .map(|near| (near.id.clone(), near.name.as_str(), near.position))
            .collect();
        let place = place_of_cell(&setting, seed, "auth:/rim", cell);
        assert_eq!(own, [(id("auth:/rim/s3-4"), "Own", place)], "{seed}");
    }
}

/// R1: one query reads at most `MOST_CELLS` cells, and refuses a range that needs more.
#[test]
fn a_range_that_needs_too_many_cells_is_refused() {
    let side = 100;
    assert_eq!(u64::from(side) * u64::from(side), MOST_CELLS);
    let all = lattice("widest", side, [50.0, 50.0, 0.0]).systems_near(f64::INFINITY);
    // Every cell and the player's own system.
    assert_eq!(all.unwrap().len() as u64, MOST_CELLS + 1);
    let wider = lattice("wider", side + 1, [50.0, 50.0, 0.0]);
    assert_eq!(wider.systems_near(f64::INFINITY), Err(MapError::TooWide));
    assert_eq!(wider.systems_near(1.0e4), Err(MapError::TooWide));
    // What the range does not reach is not read: a large grid is no hindrance.
    for at in [[0.0, 0.0, 0.0], [2.0e9, 2.0e9, 0.0]] {
        let large = lattice("large", u32::MAX, at);
        assert_eq!(large.systems_near(f64::INFINITY), Err(MapError::TooWide));
        let near = large.systems_near(20.0).unwrap();
        assert!(near.len() > 3, "{near:?}");
        assert!(near.iter().all(|near| near.distance <= 20.0));
        for nothing in [f64::NAN, -20.0, f64::NEG_INFINITY] {
            assert_eq!(large.systems_near(nothing), Ok(vec![]), "{nothing}");
        }
    }
    // The far corner of the largest grid, and far outside it.
    let edge = f64::from(u32::MAX);
    let at_edge = lattice("edge", u32::MAX, [edge, edge, 0.0]);
    let near = at_edge.systems_near(20.0).unwrap();
    assert!(near.len() > 1, "{near:?}");
    let outside = lattice("outside", u32::MAX, [-1.0e30, 1.0e30, 0.0]);
    assert_eq!(outside.systems_near(20.0).unwrap().len(), 1);
}

#[test]
fn systems_at_one_distance_are_in_the_order_of_their_ids() {
    // So far off that every cell is at the same distance, as `f64` has it.
    let core = lattice("one-distance", 12, [2.0e23, 0.0, 0.0]);
    let found = core.systems_near(f64::INFINITY).unwrap();
    let (home, cells) = found.split_first().unwrap();
    assert_eq!(home.id, id("auth:/rim/lode"));
    assert_eq!(cells.len(), 144);
    assert!(cells.iter().all(|near| near.distance == cells[0].distance));
    // As text, so `s10-0` is before `s2-0`.
    assert!(
        cells.windows(2).all(|two| two[0].id < two[1].id),
        "{cells:?}"
    );
}

#[test]
fn a_player_whose_system_is_not_on_the_map_gets_that_reason_and_no_list() {
    // Lode has no `position` and is at no cell, although its realm has a grid.
    let core = new_game(&GENERATED, 7);
    for range in [0.0, 20.0, -1.0] {
        assert_eq!(core.systems_near(range), Err(MapError::NotOnMap), "{range}");
    }
    let said = MapError::NotOnMap.to_string();
    assert!(said.contains("not on the map"), "{said}");
}

/// A `galaxy` generator of another version that only fails.
struct Fails;

impl Generator for Fails {
    fn name(&self) -> &'static str {
        "galaxy"
    }

    fn version(&self) -> u32 {
        2
    }

    fn generate(&self, _: u64, _: &PathId, _: &Params) -> Result<Content, GenerateError> {
        Err("no path".parse::<PathId>().unwrap_err().into())
    }
}

/// A game of [`GENERATED`] with the player on a generated planet, after some live steps.
fn on_a_generated_planet() -> Core {
    let mut core = new_game(&GENERATED, 7);
    let body = core.body(&id("gen:/rim/s0-1/planet-1")).unwrap();
    let to = Position {
        body: body.id,
        coordinates: [0.0, 0.0, body.radius.unwrap()],
    };
    core.command(Command::Teleport { to }).unwrap();
    core.set_move_input([1.0, 0.0], 0.0);
    for _ in 0..30 {
        core.step().unwrap();
    }
    core
}

#[test]
fn a_failing_galaxy_generator_is_an_error_of_the_query() {
    // For the player's own system, and where only the cells around it need the generator.
    let around = setting_of("fails", &records_of_lattice(8, [4.0, 4.0, 0.0]));
    let of_a_pack = new_game(&around, 7);
    for (setting, core) in [(&*GENERATED, on_a_generated_planet()), (&around, of_a_pack)] {
        let mut set = GeneratorSet::standard();
        set.insert(Box::new(Fails));
        let save = core.save().unwrap();
        let (core, _) = Core::load_with(setting.clone(), set, &save).unwrap();
        let error = "no path".parse::<PathId>().unwrap_err().into();
        assert_eq!(core.systems_near(20.0), Err(MapError::Generate(error)));
    }
}

/// A4 of #297.
#[test]
fn asking_for_the_systems_in_reach_writes_no_fact_and_does_not_grow_the_save() {
    let core = on_a_generated_planet();
    let before = (
        core.save().unwrap(),
        core.facts().to_vec(),
        core.state_hash(),
    );
    let mut found = 0;
    for range in [0.0, 20.0, 1_000.0] {
        found += core.systems_near(range).unwrap().len();
        let after = (
            core.save().unwrap(),
            core.facts().to_vec(),
            core.state_hash(),
        );
        assert!(after == before, "{range}");
    }
    assert!(found > 256, "{found}");
}
