//! What must be the same on every architecture. The gate runs this target
//! natively and for x86_64, under qemu.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    determinism::{ContentHasher, Rng, SplitMix64, child_seed, siphash24},
    fact::Position,
    flight::Input,
    generators::GeneratorSet,
    lookup::EntityKind,
    path_id::PathId,
    record::RecordType,
    save::Difference,
    setting::Setting,
    sky,
};

/// The golden comparison of generated content: the acceptance test itself.
#[path = "acceptance/a1_deterministic_generation.rs"]
mod a1_deterministic_generation;

#[test]
fn random_numbers_match_their_reference_vectors() {
    let mut splitmix = SplitMix64::new(1_234_567);
    assert_eq!(splitmix.next_u64(), 6457827717110365317);
    assert_eq!(splitmix.next_u64(), 3203168211198807973);

    let mut xoshiro = Rng::from_state([1, 2, 3, 4]);
    assert_eq!(
        [(); 10].map(|()| xoshiro.next_u64()),
        [
            11520,
            0,
            1509978240,
            1215971899390074240,
            1216172134540287360,
            607988272756665600,
            16172922978634559625,
            8476171486693032832,
            10595114339597558777,
            2904607092377533576,
        ]
    );
}

/// The unit tests of `determinism` say where these values come from.
#[test]
fn unit_and_below_give_the_recorded_results() {
    let mut rng = Rng::from_seed(42);
    assert_eq!(
        [(); 4].map(|()| rng.unit().to_bits()),
        [
            0x3fb5780b2e0c2ec0,
            0x3fd84136619b444e,
            0x3fe5c2ea66473c93,
            0x3fed9715a8e0766c,
        ]
    );

    let mut rng = Rng::from_seed(42);
    assert_eq!(
        [(); 4].map(|()| rng.below((1 << 63) + 1)),
        [
            773499382201279371,
            3495475846482271551,
            6272293381124279505,
            8528787054591062097,
        ]
    );
}

#[test]
fn hashes_match_their_reference_vectors() {
    let input: Vec<u8> = (0..15).collect();
    let paper = siphash24(0x0706050403020100, 0x0f0e0d0c0b0a0908, &input);
    assert_eq!(paper, 0xa129ca6149be45e5);
    assert_eq!(
        child_seed(7, "gen:/prime", "system", "sol-7"),
        0xf2444a32f0edec56
    );
}

/// The unit tests of `determinism` say where this value comes from.
#[test]
fn content_hash_keeps_every_bit_and_length() {
    let mut hasher = ContentHasher::default();
    hasher.u64(0x0123_4567_89ab_cdef);
    hasher.i64(i64::MIN + 1);
    hasher.f64(-0.0).unwrap();
    hasher.str("grå malm");
    hasher.str("");
    hasher.len(2);
    hasher.str("tin");
    hasher.str("zinc");
    assert_eq!(hasher.finish(), "63a4680e8288f06f");
}

/// A change here means that a new `libm` or compiler changes generated worlds.
#[test]
fn libm_gives_the_recorded_results() {
    let mut hasher = ContentHasher::default();
    for i in -500..500 {
        // Between grid points that are round numbers, where errors hide.
        let x = f64::from(i) * 0.037 + 0.011;
        let positive = x * x + 0.001;
        for value in [
            libm::sin(x),
            libm::cos(x),
            libm::tan(x),
            libm::atan2(x, 1.7 - x),
            libm::exp(x),
            libm::log(positive),
            libm::pow(positive, x * 0.25),
            libm::sqrt(positive),
            libm::cbrt(x),
            libm::hypot(x, positive),
        ] {
            hasher.f64(value).unwrap();
        }
    }
    assert_eq!(hasher.finish(), "0acf1a8c01cba4d1");
}

/// Where the bodies of a realm of the demo are, how they are turned, and the sky over a place on
/// one of them. A change here means that a game shows another sky than before, and other values in
/// the demo pack change it too.
#[test]
fn the_bodies_of_the_demo_are_at_the_recorded_places() {
    let tannerow = "auth:/corrowan/dassery/tannerow";
    let hash = hash_of_bodies("corrowan", tannerow, [-189_247.0, 3_888_720.0, 228_133.0]);
    assert_eq!(hash, "fb26f6767b89aabd");
}

/// The same of the second realm. Each has a hash of its own, so that a change of one realm does not
/// hide one of the other.
#[test]
fn the_bodies_of_the_second_realm_are_at_the_recorded_places() {
    let stennick = "auth:/ullendry/cawdry/stennick";
    let hash = hash_of_bodies("ullendry", stennick, [0.0, 2_400_000.0, 0.0]);
    assert_eq!(hash, "8313d861481471f0");
}

fn hash_of_bodies(realm: &str, body: &str, coordinates: [f64; 3]) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let bodies = setting.records(RecordType::Body);
    let bodies = bodies.filter(|(id, _)| id.starts_with(&format!("auth:/{realm}/")));
    let bodies: Vec<PathId> = bodies.map(|(id, _)| id.parse().unwrap()).collect();
    let here = Position {
        body: body.parse().unwrap(),
        coordinates,
    };
    let mut hasher = ContentHasher::default();
    // The last one is 10,000 years of 365.25 standard days.
    for time in [0, 1, 77_777, 1_234_567_891, 18_934_560_000_000] {
        let time = GameTime(time);
        for body in &bodies {
            let place = sky::position(&setting, body, time).unwrap();
            let axes = sky::orientation(&setting, body, time).unwrap();
            for x in place.position.iter().chain(axes.as_flattened()) {
                hasher.f64(*x).unwrap();
            }
        }
        let sky = sky::sky(&setting, &here, time).unwrap();
        hasher.len(sky.len());
        for seen in sky {
            hasher.str(seen.body.as_str());
            for x in seen.direction.iter().chain([&seen.angular_radius]) {
                hasher.f64(*x).unwrap();
            }
        }
    }
    hasher.finish()
}

/// A3 of issue 297: the systems in reach of a generated body of the setting of the sample save
/// with generated systems, with one authored system at a cell, which has the place of the cell.
#[test]
fn the_systems_in_reach_are_the_recorded_ones() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let records = include_str!("fixtures/saves/v1-generated/pack/records/galaxy.toml").to_owned()
        + "[[system]]\nid = 'auth:/rim/s3-4'\nname = 'Own'\n";
    let path = fixtures.join("saves/v1-generated/setting.toml");
    let setting = Setting::load_with_text(&path, "galaxy", "records/galaxy.toml", &records);
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = Position {
        body: "gen:/rim/s0-1/planet-1".parse().unwrap(),
        coordinates: [0.0, 0.0, 1.0e7],
    };
    core.command(Command::Teleport { to }).unwrap();
    let mut hasher = ContentHasher::default();
    for (range, count) in [(0.0, 1), (20.0, 19), (f64::INFINITY, 256)] {
        let found = core.systems_near(range).unwrap();
        assert_eq!(found.len(), count, "{range}");
        for near in found {
            hasher.str(near.id.as_str());
            hasher.str(&near.name);
            for x in near.position.iter().chain([&near.distance]) {
                hasher.f64(*x).unwrap();
            }
        }
    }
    assert_eq!(hasher.finish(), "293531da815bb6f9");
}

/// Where the vehicles of two lines are and what leaves their stop, with the seats taken. The
/// lines are of this test, so that another line in the demo pack leaves it as it is: one on the
/// ground of the demo's planet, whose vehicles do not divide the round trip, and one to its moon.
#[test]
fn the_vehicles_of_a_line_are_at_the_recorded_places() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let home = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    let records = format!(
        "[[site]]
id = 'auth:/corrowan/dassery/pellerby/r0-1-1/pad'
name = 'Pad'
kind = 'wild'
position = [0.5, 0.5]
[[line]]
id = 'auth:/corrowan/dassery/tannerow/ground'
name = 'Ground'
kind = 'tram'
stops = ['{home}', 'auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly']
minutes = 7
vehicles = 11
capacity = 90
fare = 1
[[line]]
id = 'auth:/corrowan/dassery/sky'
name = 'Sky'
kind = 'shuttle'
stops = ['{home}', 'auth:/corrowan/dassery/pellerby/r0-1-1/pad']
minutes = 100
vehicles = 3
capacity = 12
fare = 1
"
    );
    let path = root.join("settings/demo/setting.toml");
    let setting = Setting::load_with_text(&path, "demo", "records/transport.toml", &records);
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let mut hasher = ContentHasher::default();
    for wait in [0, 77_777, 29 * GameTime::DAY.0] {
        let duration = GameTime(wait);
        core.command(Command::Wait { duration }).unwrap();
        for (line, vehicles) in [("tannerow/ground", 11), ("sky", 3)] {
            let line = format!("auth:/corrowan/dassery/{line}").parse().unwrap();
            for number in 0..vehicles {
                for time in [core.time().0, 1_234_567_891, 18_934_560_000_000] {
                    let found = core.vehicle(&line, number, GameTime(time)).unwrap();
                    let found = found.unwrap();
                    hasher.str(found.from.as_str());
                    hasher.str(found.to.as_str());
                    let on_ground = found.position.map(|position| position.coordinates);
                    hasher.len(on_ground.iter().len());
                    for x in on_ground.iter().flatten().chain([&found.part]) {
                        hasher.f64(*x).unwrap();
                    }
                }
            }
        }
        let departures = core.departures(&home.parse().unwrap(), 20);
        hasher.len(departures.len());
        for departure in departures {
            hasher.str(departure.line.as_str());
            hasher.str(departure.to.as_str());
            hasher.u64(departure.time.0);
            hasher.u64(departure.vehicle.into());
            hasher.u64(departure.seats_taken.into());
        }
    }
    assert_eq!(hasher.finish(), "0df285b2e23f3454");
}

/// The plans of trips: walks, whose times come from `libm` and are rounded to whole units, and
/// rides with a change and with full departures. The lines are of this test, on the demo's planet
/// and to its moon.
#[test]
fn trips_are_planned_as_recorded() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let home = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    let pad = "auth:/corrowan/dassery/pellerby/r0-1-1/pad";
    let [east, far] = ["r2-1103-960/east", "r2-1100-952/far"]
        .map(|slot| format!("auth:/corrowan/dassery/tannerow/{slot}"));
    let site = |id: &str| {
        format!("[[site]]\nid = '{id}'\nname = 'Stop'\nkind = 'wild'\nposition = [0.3, 0.7]\n")
    };
    let line = |id: &str, stops: [&str; 2], numbers: [u32; 4]| {
        let [minutes, vehicles, capacity, fare] = numbers;
        format!(
            "[[line]]\nid = '{id}'\nname = 'Line'\nkind = 'tram'\nstops = ['{}', '{}']\n\
             minutes = {minutes}\nvehicles = {vehicles}\ncapacity = {capacity}\nfare = {fare}\n",
            stops[0], stops[1]
        )
    };
    let records = [
        site(pad),
        site(&east),
        site(&far),
        line(
            "auth:/corrowan/dassery/tannerow/east",
            [home, &east],
            [7, 3, 1, 3],
        ),
        line(
            "auth:/corrowan/dassery/tannerow/far",
            [&east, &far],
            [11, 2, 2, 5],
        ),
        line("auth:/corrowan/dassery/sky", [home, pad], [100, 3, 12, 20]),
    ]
    .concat();
    let path = root.join("settings/demo/setting.toml");
    let setting = Setting::load_with_text(&path, "demo", "records/transport.toml", &records);
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let generated = "gen:/corrowan/dassery/tannerow/r2-1100-960/site-1";
    let mut hasher = ContentHasher::default();
    for wait in [0, 77_777, 29 * GameTime::DAY.0] {
        let duration = GameTime(wait);
        core.command(Command::Wait { duration }).unwrap();
        for to in [home, &east, &far, pad, generated] {
            let trip = core.trip(&to.parse().unwrap());
            let trip = trip.unwrap_or_else(|error| panic!("{to}: {error}"));
            hasher.u64(trip.fare);
            hasher.len(trip.legs.len());
            for leg in trip.legs {
                hasher.str(leg.line.as_ref().map_or("", |line| line.as_str()));
                hasher.str(leg.from.as_ref().map_or("", |from| from.as_str()));
                hasher.str(leg.to.as_str());
                hasher.u64(leg.departure.0);
                hasher.u64(leg.arrival.0);
            }
        }
    }
    assert_eq!(hasher.finish(), "4b59028b881599dc");
}

/// `saves.rs` checks what the sample save holds. This also checks that its load report has only the
/// generators that its header does not name, which fails first if a pack hash or the version of a
/// generator that it names is another one.
#[test]
fn the_sample_save_has_the_recorded_state_hash() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let save = include_str!("../../../golden/saves/v1.jsonl");
    let load = Core::load(setting, save.as_bytes());
    let (core, report) = load.unwrap_or_else(|error| panic!("{error}"));
    let (_, named) = save.split_once(r#""generators":{"#).unwrap();
    let (named, _) = named.split_once('}').unwrap();
    let set = GeneratorSet::standard();
    let added = set
        .iter()
        .filter(|g| !named.contains(&format!("\"{}\":", g.name())));
    let added = added.map(|g| Difference::Generator {
        name: g.name().to_owned(),
        saved: None,
        here: Some(g.version()),
    });
    assert_eq!(report.differences, Vec::from_iter(added));
    assert_eq!(core.state_hash(), "e823d25be53480b7");
}

/// D6 of issue 32. The setting is that of a sample save, and not the demo, whose log changes with
/// the game. The pack says why its market changes in every tick.
#[test]
fn a_month_of_macro_ticks_gives_the_recorded_facts() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-market/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let duration = GameTime(30 * GameTime::DAY.0);
    core.command(Command::Wait { duration }).unwrap();
    // The wait, and one for each tick.
    assert_eq!(hash_of_facts(&core), (721, "de3875c4d02bae86".to_owned()));
}

/// R7 of issue 232, in the setting of the other sample save. Without a provider the fallback runs at
/// once, and the ticks after it use its shift.
#[test]
fn consults_without_a_provider_give_the_recorded_facts() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-narrator/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let site = "auth:/rim/lode/pebble/r0-3-3/site-1";
    let lamp = core.entity(&format!("{site}/lamp").parse().unwrap());
    let to = lamp.unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    for _ in 0..24 {
        let market = format!("{site}/market").parse().unwrap();
        core.command(Command::ConsultNarrator { market }).unwrap();
        let duration = GameTime(2 * GameTime::HOUR.0);
        core.command(Command::Wait { duration }).unwrap();
    }
    // The teleport, and for each round the consult, the fallback, the wait and two ticks.
    assert_eq!(hash_of_facts(&core), (121, "8c768da5b77d8757".to_owned()));
}

/// How many facts the log has, and one hash of their lines in a save.
fn hash_of_facts(core: &Core) -> (usize, String) {
    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let mut hasher = ContentHasher::default();
    let facts = save.lines().filter(|line| line.starts_with(r#"{"fact":"#));
    let count = facts.inspect(|fact| hasher.str(fact)).count();
    (count, hasher.finish())
}

/// A3 of issue 281: where thrown items land. The setting is that of a sample save. Each throw is
/// from another place, the poles included, with another aim.
#[test]
fn throws_land_at_the_recorded_places() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-throw/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let lamp: PathId = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp".parse().unwrap();
    for (direction, heading, pitch) in [
        ([1.0, 2.0, 3.0], 1.0, 0.7),
        ([0.0, 0.0, 1.0], 2.5, 1.2),
        ([0.0, 0.0, -1.0], -0.4, 0.3),
        ([-3.0, 0.5, -0.2], 4.0, -0.2),
        ([0.2, -1.0, 0.1], 0.0, std::f64::consts::FRAC_PI_2),
        ([-1.0, -1.0, 2.0], 5.5, 2.3),
    ] {
        let to = core.entity(&lamp).unwrap().unwrap().position;
        core.command(Command::Teleport { to }).unwrap();
        let item = lamp.clone();
        core.command(Command::Take { item }).unwrap();
        let body = "auth:/rim/lode/pebble".parse().unwrap();
        let above = Position {
            body,
            coordinates: direction,
        };
        let to = core.ground(&above).unwrap().unwrap();
        core.command(Command::Teleport { to }).unwrap();
        core.throw(lamp.clone(), heading, pitch).unwrap();
        let landed = (0..10_000).any(|_| !core.step().unwrap().is_empty());
        assert!(landed);
    }
    assert_eq!(hash_of_facts(&core), (30, "d927ae52abba34b4".to_owned()));
}

/// B6 of milestone 2: where a ship lifts off to and comes down. The setting is that of a sample
/// save. Each landing is at the last of the sites that can be landed at from one of several places
/// above the two moons, the poles of one included.
#[test]
fn a_ship_takes_off_and_lands_at_the_recorded_places() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ship/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    for (body, coordinates) in [
        ("pebble", [1.0, 2.0, 3.0]),
        ("pebble", [0.0, 0.0, 1.0]),
        ("pebble", [0.0, 0.0, -1.0]),
        ("pebble-2", [-3.0, 0.5, -0.2]),
        ("pebble-2", [1.0, 1.0, 1.0]),
        ("pebble-2", [0.2, -1.0, 0.1]),
    ] {
        let to = Position {
            body: format!("auth:/rim/lode/{body}").parse().unwrap(),
            coordinates: coordinates.map(|x: f64| x * 1_000.0),
        };
        core.command(Command::Teleport { to }).unwrap();
        let site = core.landing_sites().unwrap().pop().expect("a site").id;
        core.command(Command::Land { site }).unwrap();
        core.command(Command::TakeOff).unwrap();
    }
    assert_eq!(hash_of_facts(&core), (33, "5ce5331b02eea58d".to_owned()));
    assert_eq!(core.state_hash(), "bdaa141e08e1554b");
}

/// As `the_sample_save_has_the_recorded_state_hash`, for the line of a ship.
#[test]
fn the_sample_save_with_a_ship_has_the_recorded_state_hash() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ship/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let save = include_str!("../../../golden/saves/v1-ship.jsonl");
    let load = Core::load(setting, save.as_bytes());
    let (core, _) = load.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(core.state_hash(), "1b10fc2d290b537b");
}

/// A4 of issue 301. The replay runs the rules of each tick itself and compares their facts with
/// those of the save, which were recorded: at the third hour both rules have one, and the line of
/// the setting is suspended at the end.
#[test]
fn the_sample_save_with_lines_has_the_recorded_state_hash() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-lines/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let save = include_str!("../../../golden/saves/v1-lines.jsonl");
    let load = Core::load(setting.clone(), save.as_bytes());
    let (core, _) = load.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(core.state_hash(), "550079f61b56e1c4");
    let replayed = Core::replay(setting, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), "550079f61b56e1c4");
}

/// Issue 290: a game on generated bodies. It lands the ship at a settlement of a generated moon
/// and walks there, then takes an item on a generated planet and throws it there. The setting is
/// that of a sample save. Since issue 286 the log also says what harmed the player on the way.
#[test]
fn a_game_on_generated_bodies_has_the_recorded_facts() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-generated/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    let to = Position {
        body: "gen:/rim/s0-1/planet-1-moon-1".parse().unwrap(),
        coordinates: [0.0, 0.0, 438_000.0],
    };
    core.command(Command::Teleport { to }).unwrap();
    let site = core.landing_sites().unwrap().pop().expect("a site").id;
    core.command(Command::Land { site }).unwrap();
    core.set_move_input([0.6, -0.8], 0.4);
    for _ in 0..120 {
        core.step().unwrap();
    }
    let item: PathId = "gen:/rim/s0-1/planet-1/r0-0-773/site-2/house-5/locker-1/item-1"
        .parse()
        .unwrap();
    let to = core.entity(&item).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::Take { item: item.clone() }).unwrap();
    core.throw(item, 1.0, 0.7).unwrap();
    let landed = (0..10_000).any(|_| !core.step().unwrap().is_empty());
    assert!(landed);
    assert_eq!(hash_of_facts(&core), (15, "9d5f89c0c55bd7ad".to_owned()));
    assert_eq!(core.state_hash(), "8c25175b4d248549");
}

/// Issue 286: a harm of a generated moon. The ship lands there, and the player waits and walks
/// beside it, unprotected. The setting is that of a sample save.
#[test]
fn a_harm_of_a_generated_body_leaves_the_recorded_health() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-generated/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    let to = Position {
        body: "gen:/rim/s0-1/planet-1-moon-1".parse().unwrap(),
        coordinates: [0.0, 0.0, 438_000.0],
    };
    core.command(Command::Teleport { to }).unwrap();
    let site = core.landing_sites().unwrap().pop().expect("a site").id;
    core.command(Command::Land { site }).unwrap();
    let duration = GameTime(5 * GameTime::HOUR.0 / 60);
    core.command(Command::Wait { duration }).unwrap();
    core.set_move_input([0.6, -0.8], 0.4);
    for _ in 0..600 {
        core.step().unwrap();
    }
    let condition = core.condition();
    let harms = [
        condition.oxygen,
        condition.temperature,
        condition.radiation,
        condition.toxins,
    ];
    // No oxygen, 441 K and radiation. The ceiling is 99 at the landing, and the harm takes 279
    // points per hour for 9 minutes.
    assert_eq!((condition.health, harms), (58, [120, 122, 37, 0]));
    assert_eq!(hash_of_facts(&core), (9, "f87f6e2e61a78d8f".to_owned()));
    assert_eq!(core.state_hash(), "2a7ee68b2d8b33fa");
}

/// A2 of issue 291: a scripted flight on both moons of the setting of the sample save with a ship,
/// with and without assistance.
#[test]
fn a_scripted_flight_ends_in_the_recorded_state() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ship/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    let mut hasher = ContentHasher::default();
    let mut fly = |core: &mut Core, thrust, turn, assistance, steps| {
        core.set_flight_input(Input {
            thrust,
            turn,
            assistance,
        });
        for _ in 0..steps {
            core.step().unwrap();
            let flight = core.flight().unwrap().unwrap();
            let place = core.player().position.coordinates;
            let height = flight.height.unwrap();
            let numbers = place.iter().chain(&flight.velocity).chain(&flight.attitude);
            for x in numbers.chain([&height]) {
                hasher.f64(*x).unwrap();
            }
        }
    };
    fly(&mut core, [0.0, 0.5, 0.7], [0.0; 3], true, 200);
    fly(&mut core, [0.8, 0.0, 0.0], [0.9, 0.3, -0.4], true, 300);
    fly(&mut core, [0.0; 3], [-0.2, 1.0, 0.1], false, 1_200);
    fly(&mut core, [0.5, -0.3, -0.2], [0.0; 3], false, 300);
    fly(&mut core, [0.0; 3], [0.0; 3], true, 300);
    for (body, coordinates) in [
        ("pebble", [3_000.0, 9_000.0, 11_700.0]),
        ("pebble-2", [0.0, 0.0, -1_000.0]),
    ] {
        let to = Position {
            body: format!("auth:/rim/lode/{body}").parse().unwrap(),
            coordinates,
        };
        core.command(Command::Teleport { to }).unwrap();
        fly(&mut core, [0.0, 1.0, 1.0], [0.1, 0.0, 0.0], false, 400);
        fly(&mut core, [-0.6, 0.0, 0.8], [0.0, -0.5, 0.7], true, 400);
    }
    assert_eq!(hasher.finish(), "b5ef8dfbf8d3f83f");
    assert_eq!(hash_of_facts(&core), (5, "2b7f8dd44b8cc58b".to_owned()));
    assert_eq!(core.state_hash(), "dd3dced0ff312c01");
}

/// A2 of issue 291: a scripted walk on `pebble`, with jumps, from each of its poles.
#[test]
fn a_scripted_walk_ends_in_the_recorded_state() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-ship/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let mut hasher = ContentHasher::default();
    let pole = Position {
        body: "auth:/rim/lode/pebble".parse().unwrap(),
        coordinates: [0.0, 0.0, 1_700.0],
    };
    for start in [None, Some(pole)] {
        if let Some(to) = start {
            core.command(Command::Teleport { to }).unwrap();
        }
        for (direction, heading) in [
            ([0.0, 1.0], 0.0),
            ([0.7, 0.2], 1.9),
            ([-0.3, -0.9], 4.4),
            ([0.0, 0.0], 0.0),
            ([3.0, 4.0], -2.5),
        ] {
            core.set_move_input(direction, heading);
            core.jump();
            for _ in 0..300 {
                core.step().unwrap();
                for x in core.player().position.coordinates {
                    hasher.f64(x).unwrap();
                }
            }
        }
    }
    assert_eq!(hasher.finish(), "e864857be71b863c");
    assert_eq!(hash_of_facts(&core), (2, "7715e78c2ec17801".to_owned()));
    assert_eq!(core.state_hash(), "b35a4673a1dbd3e5");
}

/// Issue 292: where jumps put a ship, on the line between bodies in motion. The setting is that of
/// a sample save.
#[test]
fn a_ship_jumps_to_the_recorded_places() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-jump/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    for (body, hours) in [
        ("pebble-2", 0),
        ("ember", 7),
        ("crag", 100),
        ("pebble", 1),
        ("crag", 0),
        ("ember", 500),
    ] {
        let duration = GameTime(hours * GameTime::HOUR.0 + 1);
        core.command(Command::Wait { duration }).unwrap();
        let body = format!("auth:/rim/lode/{body}").parse().unwrap();
        core.command(Command::JumpTo { body }).unwrap();
    }
    assert_eq!(hash_of_facts(&core), (639, "23396f4f5042ce5f".to_owned()));
    assert_eq!(core.state_hash(), "ec7782435a56acda");
}

/// Issue 304: the herds and the animals of the fixture `wildlife`, on a body of the pack and on a
/// generated one, at the start and later in a game.
#[test]
fn animals_are_counted_and_placed_as_recorded() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("packs/wildlife/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut hasher = ContentHasher::default();
    let mut animals = 0;
    for units in [1, 1_234_567] {
        let mut core = Core::new_game(setting.clone(), 7).unwrap();
        let duration = GameTime(units);
        core.command(Command::Wait { duration }).unwrap();
        for body in ["auth:/rim/lode/anvil", "gen:/rim/s1-3/planet-2"] {
            let body: PathId = body.parse().unwrap();
            for direction in [[1.0, 0.012, 0.009], [0.0, 0.0, 1.0], [1.0, -1.0, 1.0]] {
                let above = Position {
                    body: body.clone(),
                    coordinates: direction.map(|x| x * 1_000.0),
                };
                let to = core.ground(&above).unwrap().unwrap();
                core.command(Command::Teleport { to: to.clone() }).unwrap();
                let herds = core.herds(&core.region(&to).unwrap()).unwrap();
                hasher.len(herds.len());
                for herd in herds {
                    hasher.str(herd.id.as_str());
                    hasher.u64(herd.count);
                }
                for one in core.nearby(300.0).unwrap() {
                    let Some(turn) = one.direction else { continue };
                    animals += 1;
                    hasher.str(one.id.as_str());
                    for x in one.position.coordinates.iter().chain(&turn) {
                        hasher.f64(*x).unwrap();
                    }
                }
            }
        }
    }
    assert_eq!(
        (animals, hasher.finish()),
        (301, "5f3bee16193c2546".to_owned())
    );
}

/// A2 of Issue 310: what blows and shots hit. The setting is that of a sample save, where a
/// weapon kills with one hit. The shots go all round from where a grazer stood, with no aim worked
/// out, so that which of them hit hangs on the drawn place of each shot in its cone.
#[test]
fn a_fight_hits_and_kills_what_is_recorded() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-kill/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let gun: PathId = "auth:/rim/lode/pebble/r0-3-3/site-1/stud-driver"
        .parse()
        .unwrap();
    let to = core.entity(&gun).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::Take { item: gun.clone() }).unwrap();
    let near = core.nearby(300.0).unwrap();
    let grazer = near
        .into_iter()
        .find(|one| one.kind == EntityKind::Animal)
        .unwrap();
    let to = grazer.position;
    core.command(Command::Teleport { to }).unwrap();
    let mut events = ContentHasher::default();
    let mut hits = 0;
    let blows = (0..3).map(|_| (None, 0.0, 0.0));
    let shots = (0..140).map(|k| {
        (
            Some(&gun),
            f64::from(k / 2) * 0.09,
            -0.03 * f64::from(1 + k % 2),
        )
    });
    for (weapon, heading, pitch) in blows.chain(shots) {
        core.attack(weapon.cloned(), heading, pitch).unwrap();
        for event in core.step().unwrap() {
            hits += 1;
            events.str(&format!("{event:?}"));
        }
    }
    assert_eq!((hits, events.finish()), (7, "cb85c3d80f47e514".to_owned()));
    assert_eq!(hash_of_facts(&core), (16, "ed27e7ba0df77eae".to_owned()));
    assert_eq!(core.state_hash(), "9adf2564be9936c2");
}

/// A2 of Issue 310 for targets that walk, each of which is hit where it is at the end of the
/// step: blows at an animal of the species that walks, as long as they reach it, at a resident
/// on their way, and at an animal of a generated body.
#[test]
fn a_fight_with_targets_that_walk_hits_and_kills_what_is_recorded() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("packs/wildlife/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let near = core.nearby(300.0).unwrap();
    let animal = near
        .into_iter()
        .find(|one| one.kind == EntityKind::Animal && one.parent.slot() == "herd-species-2")
        .unwrap();
    let mut events = ContentHasher::default();
    let mut said = 0;
    let mut fight = |core: &mut Core, at: Position| {
        core.command(Command::Teleport { to: at }).unwrap();
        for _ in 0..12 {
            core.attack(None, 0.0, 0.0).unwrap();
            for event in core.step().unwrap() {
                said += 1;
                events.str(&format!("{event:?}"));
            }
        }
    };
    fight(&mut core, animal.position);

    let site: PathId = "gen:/rim/lode/anvil/r0-42-43/site-3".parse().unwrap();
    let to = core.entity(&site).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    // Directly in the site is who walks between home and work.
    let walker = loop {
        let inside = core.contents(&site).unwrap().into_iter();
        let mut walkers = inside.filter(|one| one.kind == EntityKind::Resident);
        if let Some(walker) = walkers.next() {
            break walker;
        }
        assert!(core.time().0 < 2 * GameTime::DAY.0, "nobody walks");
        let duration = GameTime(GameTime::HOUR.0 / 12);
        core.command(Command::Wait { duration }).unwrap();
    };
    fight(&mut core, walker.position);

    // And at an animal of a generated body.
    let above = Position {
        body: "gen:/rim/s1-3/planet-2".parse().unwrap(),
        coordinates: [1_000.0, 12.0, 9.0],
    };
    let to = core.ground(&above).unwrap().unwrap();
    core.command(Command::Teleport { to }).unwrap();
    let near = core.nearby(300.0).unwrap();
    let animal = near.into_iter().find(|one| one.kind == EntityKind::Animal);
    fight(&mut core, animal.unwrap().position);

    assert_eq!((said, events.finish()), (23, "64d3f84652f50289".to_owned()));
    assert_eq!(hash_of_facts(&core), (13, "dca73c2cc2fe0716".to_owned()));
    assert_eq!(core.state_hash(), "2b3d75237b875e5d");
}

/// A2 of Issue 314: where the animals that act are, every tenth step, and what they do to the
/// player (ADR 0022, "Animals near the player"). In the setting of `fixtures/fight/`, with hills,
/// beside a herd, a grazer, a flier and a pack hunter in turn, and then where the hunter kills.
#[test]
fn animals_that_act_do_what_is_recorded() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fight");
    let records = include_str!("fixtures/fight/pack/records/world.toml");
    assert_eq!(records.matches("amplitude = 0.0").count(), 1);
    let records = records.replace("amplitude = 0.0", "amplitude = 30.0");
    let path = fixtures.join("setting.toml");
    let setting = Setting::load_with_text(&path, "fight", "records/world.toml", &records);
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let mut places = ContentHasher::default();
    let mut said = 0;
    for herd in ["herd-drover", "herd-browser", "herd-glider", "herd-stalker"] {
        let animal = loop {
            let near = core.nearby(300.0).unwrap().into_iter();
            if let Some(animal) = near.into_iter().find(|one| one.parent.slot() == herd) {
                break animal;
            }
            let mut to = core.player().position.clone();
            to.coordinates[1] += 400.0;
            let to = core.ground(&to).unwrap().unwrap();
            core.command(Command::Teleport { to }).unwrap();
        };
        let mut to = animal.position;
        to.coordinates[1] += 8.0;
        let to = core.ground(&to).unwrap().unwrap();
        core.command(Command::Teleport { to }).unwrap();
        for step in 0..if herd == "herd-stalker" { 3_000 } else { 200 } {
            if core.condition().dead {
                break;
            }
            for event in core.step().unwrap() {
                said += 1;
                places.str(&format!("{event:?}"));
            }
            let near = if step % 10 == 0 {
                core.nearby(40.0).unwrap()
            } else {
                vec![]
            };
            for one in near {
                places.str(one.id.as_str());
                let direction = one.direction.into_iter().flatten();
                for x in one.position.coordinates.into_iter().chain(direction) {
                    places.f64(x).unwrap();
                }
            }
        }
    }
    assert!(core.condition().dead);
    assert_eq!((said, places.finish()), (5, "b4f2d13800bf34e0".to_owned()));
    assert_eq!(hash_of_facts(&core), (3, "a975b6a1473431bf".to_owned()));
    assert_eq!(core.state_hash(), "372a881641d63a55");
}

/// A4 of Issue 308: what jumps between systems take and where they put the ship. The setting is
/// that of a sample save. Generated systems of several distances, one from another, with a
/// wait before each and from a tank that a jump before can have left low.
#[test]
fn a_ship_jumps_between_systems_to_the_recorded_places() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1-far/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    let mut hasher = ContentHasher::default();
    for (system, hours) in [
        ("gen:/rim/s8-8", 0),
        ("gen:/rim/s7-7", 0),
        ("gen:/rim/s6-6", 0),
        ("auth:/rim/lode", 0),
        ("gen:/rim/s8-5", 50),
        ("gen:/rim/s9-7", 250),
    ] {
        let duration = GameTime(hours * GameTime::HOUR.0 + 1);
        core.command(Command::Wait { duration }).unwrap();
        let slot = if system == "auth:/rim/lode" {
            "pebble"
        } else {
            "star"
        };
        let body: PathId = format!("{system}/{slot}").parse().unwrap();
        let plan = core
            .jump_plan(&body)
            .unwrap_or_else(|e| panic!("{body}: {e}"));
        hasher.u64(plan.time.0);
        hasher.u64(plan.fuel.into());
        core.command(Command::JumpTo { body }).unwrap();
        hasher.u64(core.ship().unwrap().unwrap().fuel.into());
    }
    assert_eq!(hasher.finish(), "97ebc4e21375a1ed");
    assert_eq!(hash_of_facts(&core), (15, "bd5c688b89e302a2".to_owned()));
    assert_eq!(core.state_hash(), "6c3108fc520c7096");
}
