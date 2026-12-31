//! B12: with a ticket the player boards a vehicle, rides it in live steps or skips the ride by
//! waiting, and stands at the destination when the timetable says so (ADR 0021). The setting is
//! that of the sample save with a ride: a line of three stops, and no market, harm or ship.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    path_id::PathId,
    setting::Setting,
    transport::STOP_REACH,
};

const SEED: u64 = 7;
const LINE: &str = "auth:/rim/lode/pebble/loop";
const CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1";
const HALT: &str = "auth:/rim/lode/pebble/r0-3-3/halt";
/// Two legs from the camp.
const YARD: &str = "auth:/rim/lode/pebble/r0-1-1/yard";
/// The time units of a live step.
const STEP: u64 = 24;

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-ride");
    let setting = Setting::load(&root.join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// A game with a player who has bought a ticket at the camp and boarded there, and the time at
/// which the timetable has them at the yard.
fn boarded() -> (Core, u64) {
    let mut core = Core::new_game(setting(), SEED).unwrap_or_else(|e| panic!("{e}"));
    let camp = core.entity(&id(CAMP)).unwrap().unwrap().position;
    core.command(Command::Teleport { to: camp }).unwrap();

    let line = core.line(&id(LINE)).expect("the line");
    let money = core.money();
    let ticket = Command::BuyTicket {
        line: id(LINE),
        to: id(YARD),
    };
    core.command(ticket).unwrap();
    assert!(line.fare > 0);
    assert_eq!(core.money(), money - u64::from(line.fare));

    let departures = core.departures(&id(CAMP), 100).into_iter();
    let mut towards = departures.filter(|it| it.line == id(LINE) && it.to == id(HALT));
    let departure = towards
        .find(|it| it.seats_taken < line.capacity)
        .expect("a departure with a free seat");
    let now = core.time().0;
    if departure.time.0 > now {
        wait(&mut core, departure.time.0 - now);
    }
    core.command(Command::Board).unwrap();

    let ride = core.ride().expect("the player is on a ride");
    assert_eq!((ride.line, ride.to), (id(LINE), id(YARD)));
    assert_eq!(core.ticket(), None);
    assert_eq!(core.money(), money - u64::from(line.fare));
    let leg = u64::from(line.minutes) * 60 * GameTime::SECOND.0;
    (core, departure.time.0 + 2 * leg)
}

fn assert_at_the_yard(core: &Core, arrival: u64) {
    assert_eq!(core.ride(), None);
    assert_eq!(core.time().0, arrival);
    let yard = core.entity(&id(YARD)).unwrap().unwrap().position;
    let here = &core.player().position;
    assert_eq!(here.body, yard.body);
    let off = [0, 1, 2].map(|k| here.coordinates[k] - yard.coordinates[k]);
    assert!(off.iter().map(|x| x * x).sum::<f64>().sqrt() <= STOP_REACH);
}

#[test]
fn a_player_who_waits_arrives_at_the_time_of_the_timetable() {
    let (mut core, arrival) = boarded();
    let now = core.time().0;
    wait(&mut core, arrival - now - 1);
    assert!(core.ride().is_some());
    wait(&mut core, 1);
    assert_at_the_yard(&core, arrival);
}

#[test]
fn a_player_who_steps_arrives_at_the_time_of_the_timetable() {
    let (mut core, arrival) = boarded();
    let left = arrival - core.time().0;
    assert_eq!(left % STEP, 0);
    for _ in 1..left / STEP {
        core.step().unwrap();
    }
    assert!(core.ride().is_some());
    core.step().unwrap();
    assert_at_the_yard(&core, arrival);
}

#[test]
fn a_save_and_a_load_on_the_way_change_nothing_of_the_ride() {
    let (mut core, arrival) = boarded();
    for _ in 0..100 {
        core.step().unwrap();
    }
    let save = core.save().unwrap();
    let (mut loaded, report) = Core::load(setting(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, []);
    assert_eq!(loaded.ride(), core.ride());
    assert_eq!(loaded.player(), core.player());
    for game in [&mut core, &mut loaded] {
        let now = game.time().0;
        wait(game, arrival - now);
        assert_at_the_yard(game, arrival);
    }
    assert_eq!(loaded.state_hash(), core.state_hash());
    assert_eq!(loaded.money(), core.money());
    let replayed = Core::replay(setting(), SEED, core.facts()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(replayed.state_hash(), core.state_hash());
}
