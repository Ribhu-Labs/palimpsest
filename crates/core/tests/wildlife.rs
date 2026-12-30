//! The species of a body and its biomes: the generator `species` and the queries
//! `Core::species` and `Core::biome`. The decisions are in
//! `docs/adr/0022-life-wildlife-and-combat.md`, "Wildlife".

use std::{collections::BTreeSet, path::Path};

use palimpsest_core::{
    command::Core,
    determinism::{Rng, child_seed},
    environment::Environment,
    generators::{
        Behaviour, Biome, BiomeKind, BodyPlan, Content, Diet, GeneratorSet, MOST_SPECIES, Params,
        Species, SpeciesParams, Wildlife,
    },
    path_id::PathId,
    record::RecordType,
    setting::Setting,
};
use proptest::{array::uniform3, prelude::*};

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
