//! B11, issue 277: after a wait of any length, every vehicle is where its timetable puts it, and
//! the core did not step through the time in between. Where the timetable puts it is worked out
//! here from the records of the lines, from where their stops are and from what the terrain
//! generator gives (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::{fs, path::Path, process};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, MOST_WAIT},
    generators::{Content, GeneratorSet, Params},
    path_id::PathId,
    setting::Setting,
};

const SEED: u64 = 7;
const PLANET: &str = "auth:/rim/lode/anvil";
const MOON: &str = "auth:/rim/lode/pebble";
const A: &str = "auth:/rim/lode/anvil/r0-500-500/a";
const B: &str = "auth:/rim/lode/anvil/r0-520-500/b";
const C: &str = "auth:/rim/lode/anvil/r0-520-530/c";
const PAD: &str = "auth:/rim/lode/pebble/r0-50-50/pad";

struct TestLine {
    id: &'static str,
    kind: &'static str,
    stops: &'static [&'static str],
    minutes: u64,
    vehicles: u64,
}

/// One line on the ground with three stops, and one to the moon whose round trip its vehicles do
/// not divide evenly.
const LINES: [TestLine; 2] = [
    TestLine {
        id: "auth:/rim/lode/anvil/tram",
        kind: "tram",
        stops: &[A, B, C],
        minutes: 7,
        vehicles: 3,
    },
    TestLine {
        id: "auth:/rim/lode/ferry",
        kind: "ferry",
        stops: &[A, PAD],
        minutes: 45,
        vehicles: 7,
    },
];

/// A setting of this test alone, with these lines.
fn setting(name: &str, lines: &[TestLine]) -> Setting {
    let mut records = format!(
        "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
         [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n\
         [[body]]\nid = '{PLANET}'\nname = 'Anvil'\nkind = 'planet'\nradius = 3_000_000.0\n\
         region_grid = 1000\n\
         [[body]]\nid = '{MOON}'\nname = 'Pebble'\nkind = 'moon'\nradius = 1_000_000.0\n\
         region_grid = 100\n\
         [[player]]\nid = 'auth:/rim/player'\nbody = '{PLANET}'\n\
         position = [3_000_000.0, 0.0, 0.0]\n"
    );
    for site in [A, B, C, PAD] {
        records += &format!(
            "[[site]]\nid = '{site}'\nname = 'Stop'\nkind = 'wild'\nposition = [0.5, 0.5]\n"
        );
    }
    for line in lines {
        let stops: Vec<_> = line.stops.iter().map(|stop| format!("'{stop}'")).collect();
        records += &format!(
            "[[line]]\nid = '{}'\nname = 'Line'\nkind = '{}'\nstops = [{}]\nminutes = {}\n\
             vehicles = {}\ncapacity = 20\nfare = 2\n",
            line.id,
            line.kind,
            stops.join(", "),
            line.minutes,
            line.vehicles,
        );
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b11-{name}-{}", process::id()));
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

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

/// What the timetable says of one vehicle at a game time: the stops that it is between, and how
/// much of the way it has behind it.
fn timetable(line: &TestLine, number: u64, time: u64) -> (&'static str, &'static str, f64) {
    // There and back.
    let back = line.stops[..line.stops.len() - 1].iter().rev();
    let round: Vec<_> = line.stops.iter().chain(back).copied().collect();
    let leg = line.minutes * 60 * GameTime::SECOND.0;
    let whole = leg * (round.len() as u64 - 1);
    // Departure `n` of the first stop is at `n` headways, and the vehicles take turns.
    let headway = whole.div_ceil(line.vehicles);
    let since = (i128::from(time) - i128::from(number * headway))
        .rem_euclid(i128::from(headway * line.vehicles)) as u64;
    if since >= whole {
        return (round[0], round[1], 0.0);
    }
    let at = (since / leg) as usize;
    (round[at], round[at + 1], (since % leg) as f64 / leg as f64)
}

/// The direction of a place from the centre of its body.
fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.map(|x| x / length)
}

/// Where the ground of the planet is, `part` of the way along the great circle from one stop to
/// another. A stop is at the centre of its site.
fn on_the_way(core: &Core, from: &str, to: &str, part: f64) -> [f64; 3] {
    let centre = |site| {
        let found = core.entity(&id(site)).unwrap().unwrap();
        unit(found.position.coordinates)
    };
    let (a, b) = (centre(from), centre(to));
    let angle = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).acos();
    let weight = |part: f64| (part * angle).sin() / angle.sin();
    let way = [0, 1, 2].map(|k| a[k] * weight(1.0 - part) + b[k] * weight(part));
    let setting = core.setting();
    let body = setting.body(PLANET).unwrap();
    let params = Params::Terrain {
        body,
        params: setting.generator_params().terrain.clone(),
    };
    let set = GeneratorSet::standard();
    let Content::Terrain(terrain) = set.generate(SEED, &id(PLANET), &params).unwrap() else {
        panic!("not a terrain");
    };
    way.map(|x| x * (body.radius + terrain.height(way)))
}

/// Checks every vehicle of every line against the timetable at the time of the game, and gives
/// how many were on a ground and how many were not.
fn check_every_vehicle(core: &Core) -> (usize, usize) {
    let time = core.time();
    let (mut ground, mut space) = (0, 0);
    for line in &LINES {
        for number in 0..line.vehicles {
            let what = format!("{} {number} at {}", line.id, time.0);
            let (from, to, part) = timetable(line, number, time.0);
            let found = core.vehicle(&id(line.id), number as u32, time).unwrap();
            let found = found.unwrap_or_else(|| panic!("{what}: none"));
            assert_eq!((found.from, found.to), (id(from), id(to)), "{what}");
            assert_eq!(found.part, part, "{what}");
            let slot = id(&format!(
                "gen:/{}/vehicle-{number}",
                &line.id["auth:/".len()..]
            ));
            let entity = core.entity(&slot).unwrap();
            // On a leg between the planet and the moon it is on neither.
            let on_the_planet = from.starts_with(PLANET) && to.starts_with(PLANET);
            if !on_the_planet {
                assert_eq!((found.position, entity), (None, None), "{what}");
                space += 1;
                continue;
            }
            let position = found.position.unwrap_or_else(|| panic!("{what}: nowhere"));
            let expected = on_the_way(core, from, to, part);
            let off = (0..3).map(|k| (position.coordinates[k] - expected[k]).powi(2));
            assert!(off.sum::<f64>().sqrt() < 0.01, "{what}: {position:?}");
            assert_eq!(position.body, id(PLANET), "{what}");
            // The world has it there too.
            assert_eq!(entity.map(|it| it.position), Some(position), "{what}");
            ground += 1;
        }
    }
    (ground, space)
}

#[test]
fn after_a_wait_every_vehicle_is_where_its_timetable_puts_it_and_nothing_was_stepped() {
    let start = |name, lines| Core::new_game(setting(name, lines), SEED).unwrap();
    let mut core = start("lines", &LINES[..]);
    // The same world without lines, to show that the lines add nothing to what is stored.
    let mut bare = start("bare", &[]);
    check_every_vehicle(&core);

    let minute = 60 * GameTime::SECOND.0;
    let waits = [
        1,
        7 * minute - 1,
        13 * minute + 17,
        GameTime::DAY.0 * 3 + 12_345,
        MOST_WAIT.0,
        MOST_WAIT.0,
    ];
    let (mut ground, mut space) = (0, 0);
    for units in waits {
        let duration = GameTime(units);
        for game in [&mut core, &mut bare] {
            game.command(Command::Wait { duration }).unwrap();
        }
        let (on, off) = check_every_vehicle(&core);
        (ground, space) = (ground + on, space + off);
        // Nothing was stepped: the wait made no fact but the player's, and evaluated nothing.
        assert_eq!(core.facts(), bare.facts());
        assert_eq!(core.state_hash(), bare.state_hash());
        assert_eq!(core.schedule_evaluations(), 0);
    }
    assert!(ground > 0 && space > 0, "{ground} {space}");

    // A time that no wait in steps could reach is answered at once, as every time is.
    let last = GameTime(u64::MAX);
    let tram = &LINES[0];
    let (from, to, part) = timetable(tram, 1, last.0);
    let found = core.vehicle(&id(tram.id), 1, last).unwrap().unwrap();
    assert_eq!((found.from, found.to, found.part), (id(from), id(to), part));
}
