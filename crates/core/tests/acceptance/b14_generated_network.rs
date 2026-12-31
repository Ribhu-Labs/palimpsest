//! B14, issue 295: the same seed and versions give the same ports of a body and the same lines
//! between them, a trip can be planned between two ports of one body, and asking for either does
//! not grow the save (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::{collections::BTreeSet, fs, path::Path, process};

use palimpsest_core::{
    command::{Command, Core},
    path_id::{Layer, PathId},
    setting::Setting,
    transport::{Line, Port},
};

const SEED: u64 = 7;
const PLANET: &str = "auth:/rim/lode/anvil";

/// A setting of this test alone: a planet with regions and no line, settlement or ship of a
/// pack. The defaults of the generators make its settlements.
fn setting(name: &str) -> Setting {
    let records = format!(
        "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
         [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n\
         [[body]]\nid = '{PLANET}'\nname = 'Anvil'\nkind = 'planet'\nradius = 3_000_000.0\n\
         region_grid = 1000\n\
         [[player]]\nid = 'auth:/rim/player'\nbody = '{PLANET}'\n\
         position = [3_000_000.0, 0.0, 0.0]\n"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b14-{name}-{}", process::id()));
    // A process that was killed can have left one, and its ID can come back.
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    fs::write(dir.join("setting.toml"), "id = 'b14'\npacks = ['pack']").unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'b14'\nversion = '1.0.0'").unwrap();
    fs::write(dir.join("pack/records/a.toml"), records).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn game(name: &str) -> Core {
    Core::new_game(setting(name), SEED).unwrap_or_else(|e| panic!("{e}"))
}

fn ports(core: &Core) -> Vec<Port> {
    core.ports(&PLANET.parse().unwrap()).unwrap()
}

/// The lines that leave a port of the planet, in the order of their IDs.
fn lines(core: &Core) -> Vec<Line> {
    let ids: BTreeSet<PathId> = ports(core)
        .iter()
        .flat_map(|port| core.departures(&port.site, 100))
        .map(|departure| departure.line)
        .collect();
    let line = |id| core.line(id).unwrap_or_else(|| panic!("no line {id}"));
    ids.iter().map(line).collect()
}

#[test]
fn the_same_seed_and_versions_give_the_same_ports_and_the_same_generated_lines() {
    let [first, second] = ["first", "second"].map(game);
    let found = ports(&first);
    assert!(found.len() > 1, "{found:?}");
    assert_eq!(ports(&second), found);

    let made = lines(&first);
    // Each port is a stop of a generated line that goes to another port.
    for port in &found {
        let joins = |line: &Line| {
            line.id.layer() == Layer::Gen
                && line.stops.contains(&port.site)
                && line
                    .stops
                    .iter()
                    .any(|stop| *stop != port.site && found.iter().any(|other| other.site == *stop))
        };
        assert!(
            made.iter().any(joins),
            "{} has no line: {made:?}",
            port.site
        );
    }
    assert_eq!(lines(&second), made);
}

#[test]
fn a_trip_can_be_planned_between_two_ports_of_one_body_and_rides_a_generated_line() {
    let mut core = game("trip");
    let found = ports(&core);
    let (from, to) = (&found[0].site, &found[found.len() - 1].site);
    assert_ne!(from, to);
    let start = core
        .entity(from)
        .unwrap()
        .expect("a port is a site")
        .position;
    core.command(Command::Teleport { to: start }).unwrap();

    let trip = core.trip(to).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(trip.legs.last().map(|leg| &leg.to), Some(to));
    let generated: BTreeSet<_> = lines(&core).into_iter().map(|line| line.id).collect();
    let rides = |line: &Option<PathId>| line.as_ref().is_some_and(|l| generated.contains(l));
    assert!(trip.legs.iter().any(|leg| rides(&leg.line)), "{trip:?}");
}

#[test]
fn asking_for_the_ports_the_lines_and_a_trip_does_not_grow_the_save() {
    let mut core = game("save");
    let found = ports(&core);
    let start = core
        .entity(&found[0].site)
        .unwrap()
        .expect("a port is a site");
    let to = start.position;
    core.command(Command::Teleport { to }).unwrap();
    let save = core.save().unwrap();
    let facts = core.facts().len();
    assert_eq!(ports(&core), found);
    assert!(!lines(&core).is_empty());
    core.trip(&found[found.len() - 1].site).unwrap();
    assert_eq!(core.facts().len(), facts);
    assert_eq!(core.save().unwrap(), save);
}
