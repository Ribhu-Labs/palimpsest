//! The species of a body and its biomes: the generator `species` and the queries
//! `Core::species` and `Core::biome`. The decisions are in
//! `docs/adr/0022-life-wildlife-and-combat.md`, "Wildlife".

use std::{collections::BTreeSet, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, MOST_WAIT},
    determinism::{Rng, child_seed},
    environment::Environment,
    fact::Position,
    generators::{
        Behaviour, Biome, BiomeKind, BodyPlan, Content, Diet, GeneratorSet, MOST_SPECIES, Params,
        Species, SpeciesParams, Wildlife,
    },
    lookup::{Entity, EntityKind, within},
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    setting::Setting,
    wildlife::{ANIMAL_DISTANCE, Herd, MOST_ANIMALS},
};
use proptest::{array::uniform3, prelude::*, sample::subsequence};

const BODY: &str = "auth:/rim/lode/anvil";

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

/// With air, and warm enough for life in every band.
const MILD: Environment = Environment {
    pressure: 60_000.0,
    oxygen: 0.1,
    temperature: 280.0,
    radiation: 0.002,
    toxicity: 0.3,
};

fn made(seed: u64, environment: Environment, species: u32) -> Wildlife {
    let params = Params::Species {
        environment,
        params: SpeciesParams { species },
    };
    match GeneratorSet::standard().generate(seed, &id(BODY), &params) {
        Ok(Content::Species(wildlife)) => wildlife,
        other => panic!("{other:?}"),
    }
}

/// Of many seeds, every slot.
fn many() -> impl Iterator<Item = Species> {
    (0..100).flat_map(|seed| made(seed, MILD, MOST_SPECIES).species)
}

fn slots(species: &[Species]) -> Vec<String> {
    species.iter().map(|one| one.id.to_string()).collect()
}

#[test]
fn a_body_has_a_species_in_each_slot() {
    let expected = |count| {
        let slots = (1..=count).map(|k| format!("gen:/rim/lode/anvil/species-{k}"));
        slots.collect::<Vec<_>>()
    };
    assert_eq!(SpeciesParams::default().species, 6);
    assert_eq!(MOST_SPECIES, 32);
    for count in [0, 1, 6, 32] {
        assert_eq!(slots(&made(7, MILD, count).species), expected(count));
    }
    for count in [33, u32::MAX] {
        let params = Params::Species {
            environment: MILD,
            params: SpeciesParams { species: count },
        };
        let error = GeneratorSet::standard().generate(7, &id(BODY), &params);
        let error = error.unwrap_err().to_string();
        assert_eq!(
            error,
            format!("a body has at most 32 species slots, not {count}")
        );
    }
}

/// The first number of a slot's own stream is its colour.
#[test]
fn a_slot_draws_from_its_own_child_seed() {
    for seed in [0, 7, u64::MAX] {
        let species = made(seed, MILD, 6).species;
        assert_eq!(species.len(), 6);
        for (k, one) in (1..).zip(species) {
            let slot = format!("species-{k}");
            let mut rng = Rng::from_seed(child_seed(seed, BODY, "species", &slot));
            assert_eq!(u64::from(one.colour), rng.below(1 << 24), "{seed} {slot}");
        }
    }
}

/// The rules of a generated species: what its behaviour says of its body plan, its diet and its
/// numbers.
#[test]
fn a_species_is_what_its_behaviour_says() {
    let mut plans = BTreeSet::new();
    let mut diets = BTreeSet::new();
    let mut behaviours = BTreeSet::new();
    for one in many() {
        let (sizes, speeds, densities) = match one.behaviour {
            Behaviour::Grazer => (0.3..4.0, 1.0..8.0, 1.0..20.0),
            Behaviour::Herd => (0.5..3.0, 2.0..12.0, 5.0..50.0),
            Behaviour::PackHunter => (0.5..2.5, 4.0..15.0, 0.1..2.0),
            Behaviour::Flier => (0.1..1.5, 5.0..20.0, 1.0..30.0),
        };
        assert!(sizes.contains(&one.size), "{one:?}");
        assert!(speeds.contains(&one.speed), "{one:?}");
        assert!(densities.contains(&one.density), "{one:?}");
        let fits = |x: &f64| (0.2..1.0).contains(x);
        assert!(one.proportions.iter().all(fits), "{one:?}");
        assert!(one.colour < 1 << 24, "{one:?}");
        let flies = one.behaviour == Behaviour::Flier;
        assert_eq!(one.body_plan == BodyPlan::Winged, flies, "{one:?}");
        match one.behaviour {
            Behaviour::Grazer | Behaviour::Herd => assert_eq!(one.diet, Diet::Plants),
            Behaviour::PackHunter => assert_eq!(one.diet, Diet::Meat),
            Behaviour::Flier => {}
        }
        plans.insert(one.body_plan.name());
        diets.insert((flies, one.diet.name()));
        behaviours.insert(one.behaviour.name());
    }
    assert_eq!(plans.len(), BodyPlan::ALL.len(), "{plans:?}");
    assert_eq!(behaviours.len(), Behaviour::ALL.len(), "{behaviours:?}");
    // A flier eats any of the three.
    assert!(Diet::ALL.iter().all(|d| diets.contains(&(true, d.name()))));
}

#[test]
fn species_live_in_several_biomes_each_once_and_in_order() {
    let mut homes = BTreeSet::new();
    let mut most = 0;
    for one in many() {
        let places: Vec<_> = BiomeKind::ALL
            .iter()
            .filter(|kind| one.biomes.contains(kind))
            .copied()
            .collect();
        assert_eq!(one.biomes, places, "{one:?}");
        assert!(!places.is_empty(), "{one:?}");
        homes.extend(places.iter().map(|kind| kind.name()));
        most = most.max(places.len());
    }
    assert_eq!(homes.len(), 6, "{homes:?}");
    assert!(most > 2, "{most}");
    // The first biome is drawn too: no biome has all the species of these seeds.
    for kind in &BiomeKind::ALL {
        assert!(many().any(|one| !one.biomes.contains(kind)), "{kind}");
    }
}

#[test]
fn a_biome_has_the_temperature_of_its_band() {
    let biomes = made(7, MILD, 0).biomes;
    let found = biomes.map(|biome| (biome.kind, biome.temperature));
    let expected = [290.0, 280.0, 275.0, 265.0, 255.0, 245.0];
    assert_eq!(
        found.to_vec(),
        BiomeKind::ALL.into_iter().zip(expected).collect::<Vec<_>>()
    );
    // No kelvin is below 0.
    let cold = Environment {
        temperature: 5.0,
        ..MILD
    };
    let found = made(7, cold, 0).biomes.map(|biome| biome.temperature);
    assert_eq!(found, [15.0, 5.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(made(7, MILD, 6).biomes, biomes);
}

/// The biomes that the species of many seeds live in.
fn lived_in(environment: Environment) -> Vec<BiomeKind> {
    let found: Vec<_> = (0..40)
        .flat_map(|seed| made(seed, environment, MOST_SPECIES).species)
        .flat_map(|one| one.biomes)
        .collect();
    let all = BiomeKind::ALL.into_iter();
    all.filter(|kind| found.contains(kind)).collect()
}

/// Species live where there is air and the band is from 230 to 320 K.
#[test]
fn species_live_only_where_there_is_air_and_the_temperature_allows() {
    let at = |pressure, temperature| Environment {
        pressure,
        temperature,
        ..MILD
    };
    assert_eq!(lived_in(at(1_000.0, 280.0)), BiomeKind::ALL);
    assert_eq!(lived_in(at(1_000.0_f64.next_down(), 280.0)), []);
    // The warmest band alone is warm enough, and then not even that one.
    let warmest = [BiomeKind::EquatorialLowland];
    assert_eq!(lived_in(at(60_000.0, 220.0)), warmest);
    assert_eq!(lived_in(at(60_000.0, 220.0_f64.next_down())), []);
    // The coldest band alone is cold enough, and then not even that one.
    let coldest = [BiomeKind::PolarHighland];
    assert_eq!(lived_in(at(60_000.0, 355.0)), coldest);
    assert_eq!(lived_in(at(60_000.0, 355.000_1)), []);
    // With nowhere to live there are no species, and the biomes are still there.
    let none = made(7, at(0.0, 280.0), MOST_SPECIES);
    assert_eq!(none.species, []);
    assert_eq!(none.biomes, made(7, MILD, 0).biomes);
}

/// Any environment that a pack can give, drawn mostly from where something can live and from
/// around it.
fn environments() -> impl Strategy<Value = Environment> {
    (
        prop_oneof![9 => 1_000.0..=1.0e9, 1 => 0.0..1_000.0],
        0.0..=1.0,
        prop_oneof![9 => 200.0..375.0, 1 => 0.0..=1.0e5],
        0.0..=1.0e3,
        0.0..=1.0,
    )
        .prop_map(
            |(pressure, oxygen, temperature, radiation, toxicity)| Environment {
                pressure,
                oxygen,
                temperature,
                radiation,
                toxicity,
            },
        )
}

/// The biomes in which something can live, written out again.
fn livable(environment: Environment) -> Vec<BiomeKind> {
    let air = environment.pressure >= 1_000.0;
    let biomes = made(0, environment, 0).biomes.into_iter();
    let found = biomes.filter(|biome| air && (230.0..=320.0).contains(&biome.temperature));
    found.map(|biome| biome.kind).collect()
}

/// The first biome of the species of a slot: of those in which something can live, the one with
/// the highest child seed.
fn first(seed: u64, one: &Species, livable: &[BiomeKind]) -> Option<BiomeKind> {
    let kinds = livable.iter().copied();
    kinds.max_by_key(|kind| child_seed(seed, one.id.as_str(), "species", kind.name()))
}

// -- the biome at a place -----------------------------------------------------

#[test]
fn a_band_has_its_lower_edge_and_not_its_upper_one() {
    use BiomeKind::*;
    // The sine of the latitude of these is exactly 0.5 and 0.875.
    let temperate = [0.866_025_403_784_438_5, 0.0, 0.5];
    let polar = [0.484_122_918_275_926_74, 0.0, 0.875];
    let below = |[x, y, z]: [f64; 3]| [x, y, z - 1e-12];
    for (direction, height, expected) in [
        ([1.0, 0.0, 0.0], 0.0, EquatorialLowland),
        ([0.0, -1.0, 0.0], 0.0, EquatorialLowland),
        (below(temperate), 0.0, EquatorialLowland),
        (temperate, 0.0, TemperateLowland),
        (below(polar), 0.0, TemperateLowland),
        (polar, 0.0, PolarLowland),
        ([0.0, 0.0, 1.0], 0.0, PolarLowland),
        ([0.0, 0.0, -1.0], 0.0, PolarLowland),
        ([polar[0], 0.0, -polar[2]], 0.0, PolarLowland),
        ([1.0, 0.0, 0.0], 1_000.0_f64.next_down(), EquatorialLowland),
        ([1.0, 0.0, 0.0], 1_000.0, EquatorialHighland),
        (temperate, 1_000.0, TemperateHighland),
        ([0.0, 0.0, 1.0], 1_000.0, PolarHighland),
        ([1.0, 0.0, 0.0], -1e300, EquatorialLowland),
        ([1.0, 0.0, 0.0], 1e300, EquatorialHighland),
        // Any length is the same direction.
        ([0.0, 1e300, 1e300], 0.0, TemperateLowland),
        ([0.0, 1e-300, 1e-300], 0.0, TemperateLowland),
    ] {
        let found = BiomeKind::at(direction, height);
        assert_eq!(found, Some(expected), "{direction:?} {height}");
    }
    for direction in [
        [0.0; 3],
        [f64::NAN, 0.0, 1.0],
        [0.0, 0.0, f64::INFINITY],
        [f64::NEG_INFINITY, 1.0, 1.0],
    ] {
        assert_eq!(BiomeKind::at(direction, 0.0), None, "{direction:?}");
    }
}

/// Written out again: a test that took it from the code would follow a wrong one.
fn band(direction: [f64; 3], height: f64) -> Option<BiomeKind> {
    let [x, y, z] = direction;
    let sine = z.abs() / (x * x + y * y + z * z).sqrt();
    // Near an edge the two ways to work out the sine can round to the two sides of it.
    if (sine - 0.5).abs() < 1e-12 || (sine - 0.875).abs() < 1e-12 {
        return None;
    }
    let latitude = usize::from(sine > 0.5) + usize::from(sine > 0.875);
    Some(BiomeKind::ALL[2 * latitude + usize::from(height >= 1_000.0)])
}

proptest! {
    #[test]
    fn every_direction_and_height_is_in_one_band(
        direction in uniform3(-1.0..1.0),
        height in prop_oneof![-5_000.0..5_000.0, -1e12..1e12],
    ) {
        let found = BiomeKind::at(direction, height);
        prop_assert!(found.is_some(), "{:?}", direction);
        if let Some(expected) = band(direction, height) {
            prop_assert_eq!(found, Some(expected));
        }
    }

    /// A2 of #294.
    #[test]
    fn a_slot_does_not_depend_on_how_many_there_are(
        seed: u64,
        environment in environments(),
        few in 0..=MOST_SPECIES,
        many in 0..=MOST_SPECIES,
    ) {
        let (few, many) = (few.min(many), few.max(many));
        let all = made(seed, environment, many).species;
        // Where nothing can live, both are empty.
        let expected = &all[..all.len().min(few as usize)];
        prop_assert_eq!(made(seed, environment, few).species, expected);
    }

    /// A species lives only where something can, there is none where nothing can, and between
    /// two environments that have one, only its biomes differ.
    #[test]
    fn the_environment_decides_only_where_a_species_lives(
        seed: u64, one in environments(), other in environments(),
    ) {
        let (before, after) = (made(seed, one, 6).species, made(seed, other, 6).species);
        for (species, livable) in [(&before, livable(one)), (&after, livable(other))] {
            prop_assert_eq!(species.len(), if livable.is_empty() { 0 } else { 6 });
            let mut homes = species.iter().flat_map(|one| &one.biomes);
            prop_assert!(homes.all(|kind| livable.contains(kind)), "{species:?}");
        }
        for (a, b) in before.into_iter().zip(after) {
            prop_assert_eq!(Species { biomes: b.biomes.clone(), ..a }, b);
        }
    }

    #[test]
    fn a_biome_of_any_environment_has_a_temperature_in_kelvin(
        // Half of them so cold that an offset goes below 0 K.
        temperature in prop_oneof![0.0..=35.0, 0.0..=1.0e5],
    ) {
        for kind in BiomeKind::ALL {
            let found = Biome::new(kind, &Environment { temperature, ..MILD }).temperature;
            prop_assert!((0.0..=1.0e5 + 10.0).contains(&found), "{}", found);
        }
    }
}

proptest! {
    /// Of the biomes in which something can live after a change of the environment, the only one
    /// that a species can leave is its first, and only as its first moves to a biome in which
    /// nothing could live before. So where no biome becomes livable, it leaves none.
    #[test]
    fn a_species_leaves_a_livable_biome_only_as_its_first_moves_to_a_new_one(
        seed: u64, one in environments(), other in environments(),
    ) {
        let (was, is) = (livable(one), livable(other));
        let (before, after) = (made(seed, one, 6).species, made(seed, other, 6).species);
        for (a, b) in before.iter().zip(&after) {
            prop_assert_eq!(&a.id, &b.id);
            let left = a.biomes.iter().filter(|kind| is.contains(kind) && !b.biomes.contains(kind));
            for &kind in left {
                prop_assert_eq!(Some(kind), first(seed, a, &was), "{:?} {:?}", a, b);
                let moved = first(seed, a, &is).unwrap();
                prop_assert!(!was.contains(&moved), "{:?} {:?}", a, b);
            }
        }
    }
}

// -- the queries of a game ----------------------------------------------------

/// A setting of the fixture `species`: the world alone, or with the packs that add to it.
fn setting(name: &str) -> Setting {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs/species");
    Setting::load(&dir.join(name)).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_game_has_the_species_that_the_generator_makes_with_the_settings_count() {
    for seed in [0, 7, u64::MAX] {
        let core = Core::new_game(setting("generated.toml"), seed).unwrap();
        let expected = made(seed, MILD, 3).species;
        assert_eq!(expected.len(), 3);
        assert_eq!(core.species(&id(BODY)).unwrap(), expected);
    }
}

/// A4 of #294.
#[test]
fn a_body_without_an_environment_or_without_ground_has_no_wildlife() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/setting.toml");
    let demo = Setting::load(&demo).unwrap_or_else(|e| panic!("{e}"));
    let bodies: Vec<_> = demo
        .records(RecordType::Body)
        .map(|(body, _)| id(body))
        .collect();
    assert!(bodies.len() >= 3, "{bodies:?}");
    let fixture = ["pebble", "mote", "nowhere"].map(|name| id(&format!("auth:/rim/lode/{name}")));
    let layer = id("gen:/rim/lode/anvil");
    for (setting, bodies) in [
        (demo, bodies),
        (setting("generated.toml"), [&fixture[..], &[layer]].concat()),
    ] {
        let core = Core::new_game(setting, 7).unwrap();
        for body in bodies {
            assert_eq!(core.species(&body).unwrap(), [], "{body}");
            let found = core.biome(&body, [1.0, 0.0, 0.0]).unwrap();
            assert_eq!(found, None, "{body}");
        }
    }
}

#[test]
fn a_game_gives_the_biome_at_the_height_of_the_ground() {
    let setting = setting("generated.toml");
    let body = setting.body(BODY).unwrap();
    let params = Params::Terrain {
        body,
        params: setting.generator_params().terrain.clone(),
    };
    let core = Core::new_game(setting, 7).unwrap();
    let Ok(Content::Terrain(terrain)) = GeneratorSet::standard().generate(7, &id(BODY), &params)
    else {
        panic!("no terrain");
    };
    let mut found = BTreeSet::new();
    let biomes = made(7, MILD, 0).biomes;
    // All round a meridian that goes between the other two axes.
    for k in 0..400 {
        let turn = f64::from(k) / 400.0 * std::f64::consts::TAU;
        let way = [
            libm::cos(turn) * 0.8,
            libm::cos(turn) * 0.6,
            libm::sin(turn),
        ];
        let unit = way.map(|x| x / (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt());
        let kind = band(way, terrain.height(unit)).unwrap();
        let expected = biomes.iter().find(|biome| biome.kind == kind).copied();
        // Twice as far is the same place.
        for way in [way, way.map(|x| 2.0 * x)] {
            assert_eq!(core.biome(&id(BODY), way).unwrap(), expected, "{way:?}");
        }
        found.insert(kind.name());
    }
    // Both heights of all three latitudes, so that the height counts.
    assert_eq!(found.len(), 6, "{found:?}");
    for way in [[0.0; 3], [f64::NAN, 1.0, 0.0]] {
        assert_eq!(core.biome(&id(BODY), way).unwrap(), None, "{way:?}");
    }
}

/// The generated species of 20 seeds, written as `species` records, load, and a game then gives
/// them as they were.
#[test]
fn a_generated_species_written_as_a_record_loads_and_is_the_same() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs/species");
    for seed in 0..20 {
        let generated = made(seed, MILD, MOST_SPECIES).species;
        let mut records = String::new();
        for one in &generated {
            let biomes: Vec<_> = one.biomes.iter().map(|b| b.name()).collect();
            records += &format!(
                "[[species]]\nid = 'auth:/{}'\nbody_plan = '{}'\nsize = {:?}\ndiet = '{}'\n\
                 behaviour = '{}'\nspeed = {:?}\ndensity = {:?}\nbiomes = {biomes:?}\n\
                 proportions = {:?}\ncolour = {}\n",
                one.id.path(),
                one.body_plan.name(),
                one.size,
                one.diet.name(),
                one.behaviour.name(),
                one.speed,
                one.density,
                one.proportions,
                one.colour,
            );
        }
        let file = "records/creatures.toml";
        let setting =
            Setting::load_with_text(&dir.join("authored.toml"), "creatures", file, &records);
        let core = Core::new_game(setting.unwrap_or_else(|e| panic!("{e}")), seed).unwrap();
        let mut expected: Vec<_> = generated
            .into_iter()
            .map(|one| Species {
                id: id(&format!("auth:/{}", one.id.path())),
                ..one
            })
            .collect();
        expected.sort_by(|a, b| a.id.path().cmp(b.id.path()));
        assert_eq!(core.species(&id(BODY)).unwrap(), expected, "{seed}");
    }
}

// -- the herds of a region ----------------------------------------------------

/// The radius of the planet of the fixture `wildlife`, and how many regions a side of a face of
/// it has.
const ANVIL: f64 = 100_000.0;
const GRID: u32 = 100;
/// More records for it: flat ground, so that every place of it is lowland.
const FLAT: &str = "\n[[generator_params]]\nid = 'terrain'\nparams.octaves = 0\n";
const BIOMES: [&str; 6] = [
    "equatorial-lowland",
    "equatorial-highland",
    "temperate-lowland",
    "temperate-highland",
    "polar-lowland",
    "polar-highland",
];
const EQUATOR: [f64; 3] = [1.0, 0.012, 0.009];

/// The setting of the fixture `wildlife`, with more records.
fn herds_of(more: &str) -> Setting {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs/wildlife");
    let records = include_str!("fixtures/packs/wildlife/world/records/world.toml");
    let text = format!("{records}{more}");
    let path = dir.join("setting.toml");
    let setting = Setting::load_with_text(&path, "world", "records/world.toml", &text);
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// One more species of the planet.
fn record(slot: &str, density: f64, biomes: &[&str], speed: f64) -> String {
    format!(
        "\n[[species]]\nid = '{BODY}/{slot}'\nbody_plan = 'biped'\nsize = 1.0\ndiet = 'both'\n\
         behaviour = 'herd'\nspeed = {speed:?}\ndensity = {density:?}\nbiomes = {biomes:?}\n\
         proportions = [1.0, 1.0, 1.0]\ncolour = 0\n"
    )
}

fn game(setting: Setting, seed: u64) -> Core {
    Core::new_game(setting, seed).unwrap_or_else(|e| panic!("{e}"))
}

fn scaled(direction: [f64; 3], length: f64) -> [f64; 3] {
    let now = direction.iter().map(|x| x * x).sum::<f64>().sqrt();
    direction.map(|x| x / now * length)
}

fn region_at(core: &Core, body: &str, direction: [f64; 3]) -> PathId {
    let position = Position {
        body: id(body),
        coordinates: scaled(direction, 1_000.0),
    };
    core.region(&position).expect("a region")
}

fn herd(core: &Core, region: &PathId, slot: &str) -> Option<Herd> {
    let mut found = core.herds(region).unwrap().into_iter();
    let wanted = region.child(&format!("herd-{slot}")).unwrap();
    found.find(|herd| herd.id == wanted)
}

fn count(core: &Core, region: &PathId, slot: &str) -> u64 {
    herd(core, region, slot).map_or(0, |herd| herd.count)
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// The area of a region of the planet, in square metres: a region is bounded by great circles,
/// so two spherical triangles give it.
fn area(region: &PathId) -> f64 {
    let grid = std::num::NonZeroU32::new(GRID).unwrap();
    let region = Region::from_slot(region.slot(), grid).unwrap();
    let corner = |i, j| region.direction(grid, [i, j]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let angle = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        let cross = [
            b[1] * c[2] - b[2] * c[1],
            b[2] * c[0] - b[0] * c[2],
            b[0] * c[1] - b[1] * c[0],
        ];
        2.0 * libm::atan2(dot(a, cross).abs(), 1.0 + dot(a, b) + dot(b, c) + dot(c, a))
    };
    let [a, b, c, d] = [
        corner(0.0, 0.0),
        corner(1.0, 0.0),
        corner(1.0, 1.0),
        corner(0.0, 1.0),
    ];
    (angle(a, b, c) + angle(a, c, d)) * ANVIL * ANVIL
}

/// The counts of a herd at 12 times that are 30 days apart, which is one season.
fn over_a_season(core: &mut Core, region: &PathId, slot: &str) -> [u64; 12] {
    [(); 12].map(|()| {
        let found = count(core, region, slot);
        wait(core, MOST_WAIT.0);
        found
    })
}

fn mean(counts: [u64; 12]) -> f64 {
    counts.iter().sum::<u64>() as f64 / 12.0
}

#[test]
fn a_region_has_a_herd_of_each_species_that_lives_in_it() {
    for seed in [0, 7, u64::MAX] {
        let core = game(herds_of(FLAT), seed);
        let region = region_at(&core, BODY, EQUATOR);
        let species = core.species(&id(BODY)).unwrap();
        // Densities of 1 per square kilometre and more are sure to give an animal here.
        let lives: Vec<_> = species
            .iter()
            .filter(|one| one.biomes.contains(&BiomeKind::EquatorialLowland))
            .collect();
        assert!(lives.len() >= 2, "{species:?}");
        let herds = core.herds(&region).unwrap();
        for one in &lives {
            let found = herds.iter().find(|herd| herd.species == one.id);
            assert!(found.is_some() || one.density < 1.0, "{one:?}");
        }
        for herd in &herds {
            let one = lives.iter().find(|one| one.id == herd.species);
            let slot = one.expect("a species that lives there").id.slot();
            // Generated, whoever made the species.
            assert_eq!(herd.id, region.child(&format!("herd-{slot}")).unwrap());
            assert_eq!(herd.id.layer(), Layer::Gen);
            assert!(herd.count > 0, "{herd:?}");
            assert_eq!(core.population(&region, &herd.species), Ok(herd.count));
        }
        // In the order of the species.
        assert!(
            herds
                .windows(2)
                .all(|two| two[0].id.path() < two[1].id.path())
        );
    }
}

/// The count is the density times the area in the species' biomes, times a wave of the seasons
/// whose mean over a season is 1.
/// At the middle of a face, and near a corner of one, where a step of angle covers less.
#[test]
fn a_count_is_the_density_times_the_area_times_the_season() {
    let mut core = game(
        herds_of(&format!("{FLAT}{}", record("all", 1_000.0, &BIOMES, 1.0))),
        7,
    );
    let corner = region_at(&core, BODY, [1.0, 0.95, 0.9]);
    let expected = 1_000.0 * area(&corner) / 1.0e6;
    let found = mean(over_a_season(&mut core, &corner, "all"));
    assert!(
        (found - expected).abs() < 0.01 * expected,
        "{found} {expected}"
    );

    let region = region_at(&core, BODY, EQUATOR);
    let expected = 1_000.0 * area(&region) / 1.0e6;
    assert!(expected > 2_000.0, "{expected}");
    let counts = over_a_season(&mut core, &region, "all");
    let found = mean(counts);
    assert!(
        (found - expected).abs() < 0.01 * expected,
        "{found} {expected}"
    );
    // The wave: a quarter more and a quarter less.
    let [low, high] = [*counts.iter().min().unwrap(), *counts.iter().max().unwrap()];
    assert!((0.74..0.8).contains(&(low as f64 / found)), "{counts:?}");
    assert!((1.2..1.26).contains(&(high as f64 / found)), "{counts:?}");
    // A season of 360 standard days, after which the count is what it was.
    assert_eq!(over_a_season(&mut core, &region, "all"), counts);
}

#[test]
fn a_region_cut_by_the_edge_of_a_biome_counts_only_the_part_in_it() {
    let species = [
        record("here", 1_000.0, &["equatorial-lowland"], 1.0),
        record("there", 1_000.0, &["temperate-lowland"], 1.0),
    ];
    let mut core = game(herds_of(&format!("{FLAT}{}{}", species[0], species[1])), 7);
    // 30 degrees from the equator.
    let region = region_at(&core, BODY, [libm::sqrt(3.0), 0.0, 1.0]);
    let grid = std::num::NonZeroU32::new(GRID).unwrap();
    let cut = Region::from_slot(region.slot(), grid).unwrap();
    let sines = [0.0, 1.0].map(|j| cut.direction(grid, [0.5, j])[2]);
    let other = [0.0, 1.0].map(|i| cut.direction(grid, [i, 0.5])[2]);
    let all = [sines, other].concat();
    assert!(
        all.iter().any(|s| *s < 0.499) && all.iter().any(|s| *s > 0.501),
        "{all:?}"
    );
    let whole = 1_000.0 * area(&region) / 1.0e6;
    let parts = ["here", "there"].map(|slot| mean(over_a_season(&mut core, &region, slot)));
    assert!(
        parts.iter().all(|part| *part > 0.1 * whole),
        "{parts:?} {whole}"
    );
    let both = parts[0] + parts[1];
    assert!((both - whole).abs() < 0.01 * whole, "{parts:?} {whole}");
}

/// The wave of a species starts where the species draws it.
#[test]
fn two_species_have_their_seasons_at_their_own_times() {
    let both = ["one", "other"].map(|slot| record(slot, 1_000.0, &BIOMES, 1.0));
    let setting = herds_of(&format!("{FLAT}{}", both.concat()));
    let [one, other] = ["one", "other"].map(|slot| {
        let mut core = game(setting.clone(), 7);
        let region = region_at(&core, BODY, EQUATOR);
        over_a_season(&mut core, &region, slot)
    });
    assert_ne!(one, other);
}

/// A species of which a region has less than one animal in the mean lives in some regions.
#[test]
fn a_sparse_species_lives_in_some_regions() {
    let sparse = record("sparse", 0.1, &BIOMES, 1.0);
    let core = game(herds_of(&format!("{FLAT}{sparse}")), 7);
    let counts: Vec<u64> = (0..100)
        .map(|k| {
            let direction = [
                1.0,
                f64::from(k % 10) / 40.0,
                f64::from(k / 10) / 40.0 + 0.01,
            ];
            count(&core, &region_at(&core, BODY, direction), "sparse")
        })
        .collect();
    // 0.1 per km^2 of about 2.4 km^2.
    let found = counts.iter().filter(|count| **count > 0).count();
    assert!((5..60).contains(&found), "{found}");
}

/// The biome of a place takes the height of its ground: here are highlands.
#[test]
fn a_species_of_the_highlands_lives_where_the_ground_is_high() {
    let high = record("high", 1_000.0, &["equatorial-highland"], 1.0);
    let core = game(herds_of(&high), 7);
    // All round the equator.
    let found = (0..200).any(|k| {
        let (sin, cos) = libm::sincos(f64::from(k) * 0.1);
        let direction = [cos, sin, f64::from(k % 7) / 20.0];
        count(&core, &region_at(&core, BODY, direction), "high") > 0
    });
    assert!(found);
}

#[test]
fn a_count_of_zero_has_no_herd() {
    let more = [
        record("none", 0.0, &BIOMES, 1.0),
        record("polar", 1_000.0, &["polar-lowland", "polar-highland"], 1.0),
        record("high", 1_000.0, &["equatorial-highland"], 1.0),
    ];
    let core = game(herds_of(&format!("{FLAT}{}", more.concat())), 7);
    let region = region_at(&core, BODY, EQUATOR);
    for slot in ["none", "polar", "high"] {
        assert_eq!(herd(&core, &region, slot), None, "{slot}");
        let species = id(&format!("{BODY}/{slot}"));
        assert_eq!(core.population(&region, &species), Ok(0), "{slot}");
    }
    let bounder = id(&format!("{BODY}/bounder"));
    assert!(core.population(&region, &bounder).unwrap() > 0);
    // A species of another body, and the generated one whose place a record took.
    for species in [
        "auth:/rim/lode/pebble/bounder",
        "gen:/rim/lode/anvil/species-2",
    ] {
        assert_eq!(core.population(&region, &id(species)), Ok(0), "{species}");
    }
    // What has no environment, what is not there and what is no region.
    let slot = region.slot();
    for other in [
        region_at(&core, "auth:/rim/lode/pebble", EQUATOR).to_string(),
        "gen:/rim/lode/gone/r0-1-1".to_owned(),
        "gen:/rim/lode/anvil".to_owned(),
        "gen:/rim/lode/anvil/r6-0-0".to_owned(),
        format!("gen:/rim/lode/anvil/r0-{GRID}-0"),
        format!("auth:/rim/lode/anvil/{slot}"),
        format!("{region}/site-1"),
    ] {
        assert_eq!(core.herds(&id(&other)), Ok(Vec::new()), "{other}");
        assert_eq!(core.population(&id(&other), &bounder), Ok(0), "{other}");
    }
}

/// A5: the packs of the demo give its bodies no environment.
#[test]
fn the_demo_has_no_herd_on_its_planet_or_moon() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/setting.toml");
    let core = game(Setting::load(&demo).unwrap_or_else(|e| panic!("{e}")), 7);
    let bodies: Vec<_> = core
        .setting()
        .records(RecordType::Body)
        .map(|(body, _)| body.to_owned())
        .collect();
    assert!(bodies.len() >= 3, "{bodies:?}");
    for body in bodies
        .iter()
        .filter(|body| core.setting().body(body).is_some())
    {
        for direction in [EQUATOR, [0.0, 0.0, 1.0], [-1.0, 1.0, 0.3]] {
            let region = region_at(&core, body, direction);
            assert_eq!(core.herds(&region), Ok(Vec::new()), "{region}");
        }
    }
    let near = core.nearby(300.0).unwrap();
    assert!(!near.is_empty());
    assert!(
        near.iter().all(|one| one.kind != EntityKind::Animal),
        "{near:?}"
    );
}

#[test]
fn a_generated_body_has_herds() {
    let core = game(herds_of(""), 7);
    let mut found = 0;
    for (i, j) in (0..4).flat_map(|i| (0..4).map(move |j| (i, j))) {
        for body in core.system(&id(&format!("gen:/rim/s{i}-{j}"))) {
            let species = core.species(&body.id).unwrap();
            if body.region_grid.is_none() || species.is_empty() {
                continue;
            }
            for direction in [EQUATOR, [1.0, 0.0, 0.7], [0.1, 0.1, 1.0]] {
                let region = region_at(&core, body.id.as_str(), direction);
                for herd in core.herds(&region).unwrap() {
                    let one = species.iter().find(|one| one.id == herd.species);
                    let slot = one.expect("a species of the body").id.slot();
                    assert_eq!(herd.id, region.child(&format!("herd-{slot}")).unwrap());
                    assert_eq!(core.population(&region, &herd.species), Ok(herd.count));
                    found += 1;
                }
            }
        }
    }
    assert!(found > 10, "{found}");
}

/// A pack can name a site as a herd is named. It takes the place of the herd (ADR 0003, D2).
#[test]
fn an_authored_site_at_the_path_of_a_herd_replaces_it() {
    let core = game(herds_of(FLAT), 7);
    let region = region_at(&core, BODY, EQUATOR);
    assert!(count(&core, &region, "bounder") > 0);
    let others = count(&core, &region, "species-2");
    let slot = region.slot();
    let site = format!(
        "\n[[site]]\nid = '{BODY}/{slot}/herd-bounder'\nname = 'Camp'\nkind = 'wild'\n\
         position = [0.5, 0.5]\n"
    );
    let core = game(herds_of(&format!("{FLAT}{site}")), 7);
    assert_eq!(herd(&core, &region, "bounder"), None);
    let bounder = id(&format!("{BODY}/bounder"));
    assert_eq!(core.population(&region, &bounder), Ok(0));
    assert_eq!(count(&core, &region, "species-2"), others);
    let site = core
        .entity(&id(&format!("{BODY}/{slot}/herd-bounder")))
        .unwrap();
    assert!(matches!(
        site.map(|one| one.kind),
        Some(EntityKind::Site(_))
    ));
    // No animal is under the site.
    let under = id(&format!("{BODY}/{slot}/herd-bounder/0"));
    assert_eq!(core.entity(&under), Ok(None));
}

/// A slot of an ID has at most 64 bytes, and `herd-` takes 5 of them.
#[test]
fn a_species_with_a_slot_too_long_for_a_herd_has_none() {
    let [most, more] = [59, 60].map(|length| "a".repeat(length));
    let records = [&most, &more].map(|slot| record(slot, 1_000.0, &BIOMES, 1.0));
    let core = game(herds_of(&format!("{FLAT}{}", records.concat())), 7);
    let region = region_at(&core, BODY, EQUATOR);
    assert!(count(&core, &region, &most) > 0);
    let species = id(&format!("{BODY}/{more}"));
    assert_eq!(core.population(&region, &species), Ok(0));
    let herds = core.herds(&region).unwrap();
    assert!(
        herds.iter().all(|herd| herd.species != species),
        "{herds:?}"
    );
}

/// Any direction, and often one where something is special: the poles, the equator, an edge
/// of a face and a corner.
fn direction() -> impl Strategy<Value = [f64; 3]> {
    let special = prop_oneof![
        Just([0.0, 0.0, 1.0]),
        Just([0.0, 0.0, -1.0]),
        Just(EQUATOR),
        Just([1.0, 1.0, 0.0]),
        Just([1.0, -1.0, 1.0]),
        Just([libm::sqrt(3.0), 0.0, 1.0]),
    ];
    let any = uniform3(-1.0..1.0).prop_filter("a direction", |d: &[f64; 3]| {
        d.iter().map(|x| x * x).sum::<f64>() > 0.01
    });
    prop_oneof![3 => any, 2 => special]
}

fn density() -> impl Strategy<Value = f64> {
    prop_oneof![Just(0.0), Just(1.0e-9), 0.0..2.0, 0.0..1.0e4, Just(1.0e4)]
}

fn biomes() -> impl Strategy<Value = Vec<&'static str>> {
    subsequence(BIOMES.to_vec(), 1..=6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// A count that is zero stays zero, and one that is not stays so.
    #[test]
    fn a_count_that_is_zero_stays_zero(
        seed: u64,
        place in direction(),
        density in density(),
        biomes in biomes(),
        flat: bool,
        waits in prop::collection::vec(0..=MOST_WAIT.0, 1..12),
    ) {
        let flat = if flat { FLAT } else { "" };
        let more = format!("{flat}{}", record("one", density, &biomes, 1.0));
        let mut core = game(herds_of(&more), seed);
        let region = region_at(&core, BODY, place);
        let empty = |core: &Core| core.herds(&region).unwrap().iter().all(|h| h.count > 0)
            && herd(core, &region, "one").is_none();
        let first = empty(&core);
        for units in waits {
            wait(&mut core, units);
            prop_assert_eq!(empty(&core), first, "{}", core.time().0);
        }
    }

    /// A1: split waits.
    #[test]
    fn a_count_is_the_same_after_one_wait_or_many_short_ones(
        seed: u64,
        place in direction(),
        waits in prop::collection::vec(0..=MOST_WAIT.0 / 10, 1..10),
    ) {
        let [mut once, mut split] = [(); 2].map(|()| game(herds_of(""), seed));
        let region = region_at(&once, BODY, place);
        wait(&mut once, waits.iter().sum());
        for units in waits {
            // Looking in between changes nothing.
            split.herds(&region).unwrap();
            wait(&mut split, units);
        }
        prop_assert_eq!(once.time(), split.time());
        prop_assert_eq!(once.herds(&region), split.herds(&region));
    }
}

// -- the animals ---------------------------------------------------------------

/// The most that a roaming animal moves, in metres per second over the sphere of its body,
/// whatever its species can do: it keeps to a circle of 20 m and takes a minute or more for it.
const ROAMING: f64 = 20.0 * std::f64::consts::TAU / 60.0;

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|k| a[k] - b[k]))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The axis `k` of an entity: 0 to its right, 1 ahead and 2 up, along the axes of its body.
fn axis([x, y, z, w]: [f64; 4], k: usize) -> [f64; 3] {
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + w * x),
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ][k]
}

fn individual(herd: &PathId, k: u64) -> PathId {
    herd.child(&k.to_string()).unwrap()
}

fn entity(core: &Core, id: &PathId) -> Option<Entity> {
    core.entity(id).unwrap()
}

/// The animal with this ID, which the game has.
fn animal(core: &Core, id: &PathId) -> Entity {
    entity(core, id).unwrap_or_else(|| panic!("no {id}"))
}

/// Puts the player this high above the ground of a body, in a direction from its centre.
fn stand(core: &mut Core, body: &str, direction: [f64; 3], height: f64) -> Position {
    let mut to = Position {
        body: id(body),
        coordinates: scaled(direction, 1_000.0),
    };
    let ground = core.ground(&to).unwrap().expect("ground");
    to.coordinates = scaled(direction, length(ground.coordinates) + height);
    core.command(Command::Teleport { to: to.clone() }).unwrap();
    to
}

/// The animals of every herd of the regions about a place, each as `entity` gives it: those of
/// the regions that a square of 880 m about it touches.
fn all_about(core: &Core, at: &Position) -> Vec<Entity> {
    let radius = core.body(&at.body).unwrap().radius.unwrap();
    let up = scaled(at.coordinates, 1.0);
    let other = if up[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [0, 1, 2].map(|k| a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3])
    };
    let first = scaled(cross(up, other), 1.0);
    let second = cross(up, first);
    let steps = || (-22..=22).map(|k| f64::from(k) * 20.0 / radius);
    let regions: BTreeSet<PathId> = steps()
        .flat_map(|a| steps().map(move |b| (a, b)))
        .map(|(a, b)| {
            let direction = [0, 1, 2].map(|k| up[k] + first[k] * a + second[k] * b);
            region_at(core, at.body.as_str(), direction)
        })
        .collect();
    let mut found = Vec::new();
    for region in regions {
        for herd in core.herds(&region).unwrap() {
            found.extend((0..herd.count).map(|k| animal(core, &individual(&herd.id, k))));
        }
    }
    found
}

/// What `nearby` is to give of these: the `MOST_ANIMALS` that are nearest under the player, and
/// of those the ones within the distance and the radius, in the order of their IDs.
fn expected(mut all: Vec<Entity>, at: &Position, radius: f64) -> Vec<Entity> {
    let under = |one: &Entity| {
        apart(
            scaled(one.position.coordinates, 1.0),
            scaled(at.coordinates, 1.0),
        )
    };
    all.sort_by(|a, b| under(a).total_cmp(&under(b)).then(a.id.cmp(&b.id)));
    all.truncate(MOST_ANIMALS);
    let radius = if radius < ANIMAL_DISTANCE {
        radius
    } else {
        ANIMAL_DISTANCE
    };
    all.retain(|one| within(&one.position, at, radius));
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

fn animals_near(core: &Core, radius: f64) -> Vec<Entity> {
    let near = core.nearby(radius).unwrap().into_iter();
    near.filter(|one| one.kind == EntityKind::Animal).collect()
}

#[test]
fn the_bounds_are_as_decided() {
    assert_eq!((ANIMAL_DISTANCE, MOST_ANIMALS), (300.0, 64));
}

/// Each number below the count of a herd is an animal of it, on the ground, level there.
#[test]
fn each_number_below_the_count_is_an_animal() {
    for (setting, directions) in [
        (herds_of(""), [EQUATOR, [0.0, 0.0, 1.0], [1.0, 1.0, 0.0]]),
        (
            herds_of(FLAT),
            [EQUATOR, [0.0, 0.0, -1.0], [1.0, -1.0, 1.0]],
        ),
    ] {
        let core = game(setting, 7);
        let mut found = 0;
        for direction in directions {
            let region = region_at(&core, BODY, direction);
            for herd in core.herds(&region).unwrap() {
                for k in [0, 1, herd.count / 2, herd.count - 1] {
                    if k >= herd.count {
                        continue;
                    }
                    let id = individual(&herd.id, k);
                    let one = animal(&core, &id);
                    assert_eq!((&one.id, &one.parent), (&id, &herd.id));
                    assert_eq!(one.kind, EntityKind::Animal);
                    let ground = core.ground(&one.position).unwrap().unwrap();
                    assert!(apart(ground.coordinates, one.position.coordinates) < 1e-3);
                    let turn = one.direction.expect("an animal faces somewhere");
                    let size: f64 = turn.iter().map(|x| x * x).sum();
                    assert!((size - 1.0).abs() < 1e-12, "{turn:?}");
                    let up = scaled(one.position.coordinates, 1.0);
                    assert!(apart(axis(turn, 2), up) < 1e-9, "{id}");
                    assert!(dot(axis(turn, 1), up).abs() < 1e-9, "{id}");
                    found += 1;
                }
                let count = herd.count;
                for k in [count, count + 1, u64::MAX] {
                    assert_eq!(entity(&core, &individual(&herd.id, k)), None, "{k}");
                }
                // No other text is a number of an animal.
                for slot in ["00", "01", "x", "1-0", "18446744073709551616"] {
                    let id = herd.id.child(slot).unwrap();
                    assert_eq!(entity(&core, &id), None, "{id}");
                }
                for other in [
                    herd.id.to_string(),
                    format!("auth:/{}/0", herd.id.path()),
                    format!("{}/0/0", herd.id),
                    format!("{region}/herd-nothing/0"),
                    format!("{region}/species-2/0"),
                ] {
                    assert_eq!(entity(&core, &id(&other)), None, "{other}");
                }
                assert_eq!(core.contents(&herd.id), Ok(Vec::new()));
            }
            assert_eq!(
                core.contents(&region)
                    .unwrap()
                    .iter()
                    .filter(|e| e.kind == EntityKind::Animal)
                    .count(),
                0
            );
        }
        assert!(found >= 16, "{found}");
    }
}

/// The direction of an animal (ADR 0018, D10), on a body of the pack and on a generated one: it
/// is there, level where the animal is, and along the way that the animal goes over the ground.
#[test]
fn an_animal_faces_level_along_the_way_that_it_goes() {
    for body in [BODY, "gen:/rim/s1-3/planet-2"] {
        let mut core = game(herds_of(""), 7);
        let region = region_at(&core, body, EQUATOR);
        let ids: Vec<PathId> = (core.herds(&region).unwrap().iter())
            .flat_map(|herd| (0..herd.count.min(5)).map(|k| individual(&herd.id, k)))
            .collect();
        let before: Vec<Entity> = ids.iter().map(|id| animal(&core, id)).collect();
        wait(&mut core, GameTime::SECOND.0);
        let mut going = 0;
        for (id, was) in ids.iter().zip(before) {
            let is = animal(&core, id);
            let turn = is.direction.expect("an animal faces somewhere");
            let up = scaled(is.position.coordinates, 1.0);
            assert!(apart(axis(turn, 2), up) < 1e-9, "{id}");
            let step = [0, 1, 2].map(|i| is.position.coordinates[i] - was.position.coordinates[i]);
            let climbed = dot(step, up);
            let over = [0, 1, 2].map(|i| step[i] - up[i] * climbed);
            if length(over) > 0.01 {
                assert!(dot(axis(turn, 1), over) > 0.9 * length(over), "{id}");
                going += 1;
            }
        }
        assert!(going > 0, "{body}");
    }
}

const FLINT: &str = "auth:/rim/lode/flint";

/// A body of small regions, so that a search of every animal about stays short and crosses many
/// edges. Besides the generated ones it has a species that moves, with this density, and one
/// that stands still on the equator's lowland.
fn flint(density: f64) -> String {
    let body = "\n[[body]]\nid = 'auth:/rim/lode/flint'\nname = 'Flint'\nkind = 'moon'\n\
                radius = 100_000.0\nregion_grid = 400\n[body.environment]\npressure = 60_000.0\n\
                oxygen = 0.21\ntemperature = 285.0\nradiation = 0.0\ntoxicity = 0.0\n";
    let species = [
        record("runner", density, &BIOMES, 9.0),
        record("post", 40.0, &["equatorial-lowland"], 0.0),
    ];
    format!("{body}{}", species.concat().replace("/anvil/", "/flint/"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A2: what `nearby` gives of the animals is what a search of every animal about finds, and
    /// `entity` gives each the same.
    #[test]
    fn nearby_gives_the_animals_near_the_player(
        seed in prop_oneof![Just(7), any::<u64>()],
        direction in direction(),
        height in prop_oneof![
            Just(0.0), Just(1.7), Just(-50.0), Just(299.0), Just(301.0), Just(5_000.0),
            -100.0..400.0,
        ],
        radius in prop_oneof![Just(300.0), Just(1_000.0), 0.0..320.0, 0.0..30.0],
        units in prop_oneof![Just(0), 0..MOST_WAIT.0],
        // Fewer animals near than the bound, and more.
        density in prop_oneof![Just(0.0), 1.0..200.0, Just(1_000.0)],
    ) {
        let mut core = game(herds_of(&format!("{FLAT}{}", flint(density))), seed);
        wait(&mut core, units);
        let at = stand(&mut core, FLINT, direction, height);
        let found = animals_near(&core, radius);
        prop_assert!(found.len() <= MOST_ANIMALS);
        for one in &found {
            prop_assert_eq!(entity(&core, &one.id), Some(one.clone()));
            prop_assert!(within(&one.position, &at, ANIMAL_DISTANCE));
        }
        prop_assert_eq!(found, expected(all_about(&core, &at), &at, radius));
    }
}

/// The same where the terrain has heights, and on a generated body.
#[test]
fn nearby_gives_the_animals_near_the_player_on_hills_and_on_a_generated_body() {
    let mut core = game(herds_of(""), 7);
    let generated = (0..4)
        .flat_map(|i| (0..4).map(move |j| format!("gen:/rim/s{i}-{j}")))
        .flat_map(|system| core.system(&id(&system)))
        .filter(|body| body.region_grid.is_some())
        .find(|body| {
            let species = core.species(&body.id).unwrap();
            let lowland = |one: &&Species| one.biomes.contains(&BiomeKind::EquatorialLowland);
            species
                .iter()
                .filter(lowland)
                .map(|one| one.density)
                .sum::<f64>()
                > 20.0
        })
        .expect("a generated body with much life")
        .id
        .to_string();
    for body in [BODY, &generated] {
        for direction in [EQUATOR, [1.0, 0.3, 0.2]] {
            let at = stand(&mut core, body, direction, 1.0);
            let found = animals_near(&core, 300.0);
            assert!(!found.is_empty(), "{body}");
            assert_eq!(found, expected(all_about(&core, &at), &at, 300.0), "{body}");
        }
    }
}

#[test]
fn nearby_gives_no_more_than_the_bound_and_none_beyond_the_distance() {
    let dense = record("dense", 1.0e4, &BIOMES, 9.0);
    let mut core = game(herds_of(&format!("{FLAT}{dense}")), 7);
    let at = stand(&mut core, BODY, EQUATOR, 0.0);
    let wide = animals_near(&core, 10_000.0);
    assert_eq!(wide.len(), MOST_ANIMALS);
    assert_eq!(wide, animals_near(&core, ANIMAL_DISTANCE));
    for radius in [0.0, 5.0, 25.0, 45.0, 200.0] {
        let cut: Vec<_> = wide
            .iter()
            .filter(|one| within(&one.position, &at, radius))
            .cloned()
            .collect();
        assert_eq!(animals_near(&core, radius), cut, "{radius}");
    }
    assert!(animals_near(&core, 25.0).len() > 5);
    for radius in [-1.0, f64::NAN] {
        assert_eq!(animals_near(&core, radius), [], "{radius}");
    }
}

/// A body whose regions are so small that 300 m reach more of them than a query reads has no
/// animal near anyone, and a query is not refused for it.
#[test]
fn animals_never_make_a_query_too_wide() {
    let tiny = format!(
        "\n[[body]]\nid = 'auth:/rim/lode/tiny'\nname = 'Tiny'\nkind = 'moon'\nradius = 100_000.0\n\
         region_grid = 8_000\n[body.environment]\npressure = 60_000.0\noxygen = 0.21\n\
         temperature = 285.0\nradiation = 0.0\ntoxicity = 0.0\n{}",
        record("dense", 1.0e4, &BIOMES, 9.0).replace("/anvil/", "/tiny/")
    );
    let mut core = game(herds_of(&format!("{FLAT}{tiny}")), 7);
    stand(&mut core, "auth:/rim/lode/tiny", EQUATOR, 0.0);
    assert_eq!(animals_near(&core, 3.0), []);
    assert_eq!(animals_near(&core, 50.0), []);
    let region = region_at(&core, "auth:/rim/lode/tiny", EQUATOR);
    assert!(count(&core, &region, "dense") > 0);
}

/// The work of a query is bounded, not only its answer: a herd of more animals than anything
/// could walk through. And the largest count that there is.
#[test]
fn a_herd_of_any_size_is_looked_at_near_the_player_alone() {
    let vast = |name: &str, radius: &str| {
        format!(
            "\n[[body]]\nid = 'auth:/rim/lode/{name}'\nname = 'Vast'\nkind = 'planet'\n\
             radius = {radius}\nregion_grid = 1\n[body.environment]\npressure = 60_000.0\n\
             oxygen = 0.21\ntemperature = 285.0\nradiation = 0.0\ntoxicity = 0.0\n{}",
            record("dense", 1.0e4, &BIOMES, 9.0).replace("/anvil/", &format!("/{name}/"))
        )
    };
    let more = format!(
        "{FLAT}{}{}",
        vast("vast", "1.0e7"),
        vast("vaster", "2.0e11")
    );
    let mut core = game(herds_of(&more), 7);
    for (name, least, most) in [
        ("vast", 1_u64 << 40, 1 << 45),
        // The largest: 64 tiles of 2^24 by 2^24 cells with 4 animals.
        ("vaster", 1 << 56, 1 << 56),
    ] {
        let body = format!("auth:/rim/lode/{name}");
        stand(&mut core, &body, EQUATOR, 0.0);
        let region = region_at(&core, &body, EQUATOR);
        let herd = herd(&core, &region, "dense").unwrap();
        assert!(
            (least..=most).contains(&herd.count),
            "{name}: {}",
            herd.count
        );
        for k in [0, herd.count / 3, herd.count - 1] {
            assert!(
                entity(&core, &individual(&herd.id, k)).is_some(),
                "{name}: {k}"
            );
        }
        let near = animals_near(&core, 300.0);
        assert!(near.len() <= MOST_ANIMALS, "{name}");
        if name == "vast" {
            assert_eq!(near.len(), MOST_ANIMALS);
        }
    }
}

/// The animals of a herd that stands still and of one that moves, at the start of the game.
#[test]
fn an_animal_roams_slower_than_its_species_can_move() {
    let slow = record("slow", 300.0, &BIOMES, 0.4);
    let mut core = game(herds_of(&format!("{FLAT}{slow}")), 7);
    let region = region_at(&core, BODY, EQUATOR);
    let speeds = [("species-2", 6.0), ("slow", 0.4), ("bounder", 0.0)];
    let herds = speeds.map(|(slot, speed)| (herd(&core, &region, slot).unwrap().id, speed));
    let look = |core: &Core| {
        herds
            .clone()
            .map(|(herd, _)| [0, 1, 2, 3, 4].map(|k| animal(core, &individual(&herd, k))))
    };
    let first = look(&core);
    let mut before = first.clone();
    let mut moved = [0.0; 3];
    // Two minutes, a second at a time: every round and more.
    for _ in 0..120 {
        wait(&mut core, GameTime::SECOND.0);
        let now = look(&core);
        for (kind, ((was, is), (_, speed))) in before.iter().zip(&now).zip(&herds).enumerate() {
            let most = if speed / 4.0 < ROAMING {
                speed / 4.0
            } else {
                ROAMING
            };
            for (k, (was, is)) in was.iter().zip(is).enumerate() {
                let way = apart(was.position.coordinates, is.position.coordinates);
                assert!(way <= most + 1e-6, "{kind} {k}: {way}");
                moved[kind] += way;
                // It faces where it goes.
                if way > 0.01 {
                    let ahead = axis(is.direction.unwrap(), 1);
                    let step =
                        [0, 1, 2].map(|k| is.position.coordinates[k] - was.position.coordinates[k]);
                    assert!(dot(ahead, step) > 0.9 * way, "{kind} {k}");
                }
                // It keeps to a circle of 20 m about its home.
                let home = first[kind][k].position.coordinates;
                assert!(apart(home, is.position.coordinates) <= 40.0 + 1e-6);
            }
        }
        before = now;
    }
    assert!(moved[0] > 100.0 && moved[1] > 10.0, "{moved:?}");
    assert_eq!(moved[2], 0.0);
    assert_eq!(before[2], first[2]);
}

/// The home of an animal is its own, whatever its herd counts at the time.
#[test]
fn an_animal_keeps_its_home_when_the_count_changes() {
    let mut core = game(herds_of(FLAT), 7);
    let region = region_at(&core, BODY, EQUATOR);
    let herd_id = herd(&core, &region, "species-2").unwrap().id;
    let first: Vec<_> = (0..20)
        .map(|k| animal(&core, &individual(&herd_id, k)).position.coordinates)
        .collect();
    let mut counts = BTreeSet::new();
    for _ in 0..12 {
        wait(&mut core, MOST_WAIT.0);
        counts.insert(count(&core, &region, "species-2"));
        for (k, first) in (0..).zip(&first) {
            let now = animal(&core, &individual(&herd_id, k)).position.coordinates;
            assert!(apart(*first, now) <= 40.0 + 1e-6, "{k}");
        }
    }
    assert!(counts.len() > 6, "{counts:?}");
}

/// The game of a new save with its clock put at `time`: one wait that long.
fn at_time(setting: Setting, time: u64) -> Core {
    let mut core = game(setting.clone(), 7);
    wait(&mut core, 1);
    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let save = save
        .replacen("\"time\":1,", &format!("\"time\":{time},"), 1)
        .replacen("\"duration\":1}", &format!("\"duration\":{time}}}"), 1);
    let core = Core::load(setting, save.as_bytes()).unwrap().0;
    assert_eq!(core.time().0, time);
    core
}

/// At the start of the game, far into it and at the last time that there is, an animal goes on
/// from where it was, a step of 24 units after another.
#[test]
fn an_animal_does_not_jump_between_two_steps() {
    for time in [0, 1 << 60, u64::MAX - 48] {
        let mut core = at_time(herds_of(FLAT), time);
        let region = region_at(&core, BODY, EQUATOR);
        let id = individual(&herd(&core, &region, "species-2").unwrap().id, 0);
        let mut before = animal(&core, &id).position.coordinates;
        for _ in 0..2 {
            core.step().unwrap();
            let now = animal(&core, &id).position.coordinates;
            let way = apart(before, now);
            assert!(way > 0.0 && way <= ROAMING * 24.0 / 60.0, "{time}: {way}");
            before = now;
        }
        assert!(!animals_near(&core, 300.0).is_empty(), "{time}");
    }
}

/// The biomes of a species decide how many animals a region has, and in which of its tiles they
/// are at home. An animal keeps to its circle, also over the edge of a biome.
#[test]
fn an_animal_lives_in_the_tiles_of_its_species_biomes() {
    let here = record("here", 1_000.0, &["equatorial-lowland"], 8.0);
    let core = game(herds_of(&format!("{FLAT}{here}")), 7);
    let region = region_at(&core, BODY, [libm::sqrt(3.0), 0.0, 1.0]);
    let herd = herd(&core, &region, "here").unwrap();
    let latitude = |k| {
        let place = animal(&core, &individual(&herd.id, k)).position.coordinates;
        libm::asin(place[2] / length(place))
    };
    // A tile and the circle, past 30 degrees.
    let grid = std::f64::consts::FRAC_PI_2 / f64::from(GRID);
    let most = std::f64::consts::FRAC_PI_6 + grid / 8.0 + 20.0 / ANVIL;
    let over = (0..herd.count).map(latitude).fold(0.0, f64::max);
    assert!(over <= most, "{over} {most}");
    assert!(over > std::f64::consts::FRAC_PI_6, "{over}");
}

/// A3.
#[test]
fn looking_at_the_animals_of_100_regions_writes_no_fact() {
    let mut core = game(herds_of(""), 7);
    let mut regions = BTreeSet::new();
    let mut after = None;
    for k in 0..100 {
        let direction = [
            1.0,
            f64::from(k % 10) / 40.0,
            f64::from(k / 10) / 40.0 + 0.01,
        ];
        stand(&mut core, BODY, direction, 0.0);
        assert!(!animals_near(&core, 300.0).is_empty(), "{k}");
        let region = region_at(&core, BODY, direction);
        assert!(!core.herds(&region).unwrap().is_empty(), "{k}");
        regions.insert(region);
        let read = (core.facts().len(), core.state_hash(), core.save().unwrap());
        animals_near(&core, 300.0);
        assert_eq!(
            read,
            (core.facts().len(), core.state_hash(), core.save().unwrap())
        );
        let lines = String::from_utf8(read.2).unwrap().lines().count();
        assert_eq!(
            *after.get_or_insert((read.0, lines)),
            (read.0, lines),
            "{k}"
        );
    }
    assert_eq!(regions.len(), 100);
}
