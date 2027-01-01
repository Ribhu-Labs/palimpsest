//! B9: travel between systems is by jump drive, limited by range and fuel (ADR 0020, "Between
//! systems"). The setting is that of the sample save golden/saves/v1-far.jsonl: that of the
//! generated systems of B3, with Lode on the map and a jump drive in the ship.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core},
    path_id::PathId,
    setting::Setting,
    ship::ShipState,
};

/// A moon of Lode, where the ship starts.
const HOME: &str = "auth:/rim/lode/pebble";
const LODE: &str = "auth:/rim/lode";

/// An empty tank is full after 10 standard days.
const FULL: u64 = 10 * GameTime::DAY.0;

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn new_game() -> Core {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-far");
    let setting = Setting::load(&root.join("setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    Core::new_game(setting, 7).unwrap_or_else(|e| panic!("{e}"))
}

/// A game in which the player has taken off.
fn in_flight() -> Core {
    let mut core = new_game();
    let to = ship(&core).position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    core
}

fn ship(core: &Core) -> ShipState {
    core.ship().unwrap().expect("the setting has a ship")
}

fn range(core: &Core) -> f64 {
    ship(core).jump_range.expect("the ship has a drive")
}

fn jump(core: &mut Core, body: &PathId) {
    let command = Command::JumpTo { body: body.clone() };
    core.command(command).unwrap_or_else(|e| panic!("{e}"));
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// The other systems at most `most` light years from the player's, nearest first: the star of
/// each, and its distance.
fn others(core: &Core, most: f64) -> Vec<(PathId, f64)> {
    let home = core.player().position.body.to_string();
    let systems = core.systems_near(most).unwrap();
    let others = systems
        .into_iter()
        .filter(|near| !home.starts_with(&format!("{}/", near.id)));
    let stars = others
        .filter(|near| near.id.to_string() != LODE)
        .map(|near| (id(&format!("{}/star", near.id)), near.distance));
    stars.collect()
}

/// Everything that a jump could change.
fn all(core: &Core) -> (String, GameTime, usize, ShipState) {
    let hash = core.state_hash();
    (hash, core.time(), core.facts().len(), ship(core))
}

/// Checks that a jump to `body` is refused, by the plan and by the command, and changes nothing.
fn refused(core: &mut Core, body: &PathId) -> CommandError {
    let before = all(core);
    let planned = core.jump_plan(body).expect_err("no plan");
    let command = Command::JumpTo { body: body.clone() };
    let error = core.command(command).expect_err("no jump");
    assert_eq!(planned, error);
    assert_eq!(all(core), before);
    error
}

/// A system that a jump with a full tank goes to and back from, and leaves the tank empty: one
/// that takes half of it.
fn half_a_tank_away(core: &Core) -> PathId {
    let half = ship(core).fuel_capacity / 2;
    let found = others(core, range(core))
        .into_iter()
        .find(|(_, distance)| distance.ceil() == f64::from(half));
    found.expect("a system that takes half a tank").0
}

/// Takes off, jumps there and back without a wait, and so empties the tank.
fn emptied() -> Core {
    let mut core = in_flight();
    let there = half_a_tank_away(&core);
    jump(&mut core, &there);
    jump(&mut core, &id(HOME));
    assert_eq!(ship(&core).fuel, 0);
    core
}

#[test]
fn from_the_start_of_the_game_some_other_system_is_in_reach() {
    let core = new_game();
    let ship = ship(&core);
    let full = f64::from(ship.fuel_capacity);
    let reach = range(&core).min(full);
    let found = others(&core, reach);
    assert!(!found.is_empty());
    let plan = core.jump_plan(&found[0].0).unwrap();
    assert!(plan.fuel <= ship.fuel);
}

#[test]
fn a_jump_in_range_costs_the_time_and_fuel_of_its_distance_and_ends_at_the_other_system() {
    let mut core = in_flight();
    let found = others(&core, range(&core));
    let farthest_paid = found.iter().rfind(|(_, distance)| *distance <= 19.0);
    // Near, and back, then far: to each system and back again from a full tank.
    let targets = [&found[0], farthest_paid.expect("a system in reach")];
    for (there, distance) in targets {
        for target in [there.clone(), id(HOME)] {
            let (before, had) = (core.time(), ship(&core).fuel);
            // 12 game hours and 6 more for each light year, 1 unit for each, rounded up.
            let time =
                12 * GameTime::HOUR.0 + (distance * 6.0 * GameTime::HOUR.0 as f64).ceil() as u64;
            let fuel = distance.ceil() as u32;
            let plan = core.jump_plan(&target).unwrap();
            assert_eq!((plan.time, plan.fuel), (GameTime(time), fuel), "{target}");
            jump(&mut core, &target);
            assert_eq!(core.time(), GameTime(before.0 + time), "{target}");
            let after = ship(&core);
            assert_eq!(after.fuel, had - fuel, "{target}");
            assert!(after.aboard());
            assert_eq!(after.position.body, target);
            assert_eq!(after.position, core.player().position);
        }
        wait(&mut core, FULL);
    }
}

#[test]
fn a_jump_beyond_the_range_is_refused_and_changes_nothing() {
    let mut core = in_flight();
    let range = range(&core);
    let beyond = others(&core, range + 10.0);
    let (beyond, _) = beyond.into_iter().find(|(_, d)| *d > range).expect("one");
    let error = refused(&mut core, &beyond);
    assert!(
        matches!(error, CommandError::OutOfRange { .. }),
        "{error:?}"
    );
}

#[test]
fn a_jump_beyond_the_fuel_is_refused_and_changes_nothing() {
    let mut core = emptied();
    let there = others(&core, range(&core))[0].0.clone();
    let error = refused(&mut core, &there);
    assert!(
        matches!(error, CommandError::TooLittleFuel { .. }),
        "{error:?}"
    );
}

#[test]
fn an_empty_tank_is_full_again_after_ten_days_waited_at_once_or_in_parts() {
    let mut at_once = emptied();
    let full = ship(&at_once).fuel_capacity;
    wait(&mut at_once, FULL - 1);
    assert_eq!(ship(&at_once).fuel, full - 1);
    wait(&mut at_once, 1);
    assert_eq!(ship(&at_once).fuel, full);

    let mut in_parts = emptied();
    let started = in_parts.time().0;
    // Single units, hours, days, and live steps aboard, which pass time too.
    for part in [
        1,
        GameTime::HOUR.0,
        7,
        3 * GameTime::DAY.0,
        1,
        5 * GameTime::DAY.0,
    ] {
        wait(&mut in_parts, part);
    }
    for _ in 0..100 {
        in_parts.step().unwrap();
    }
    let passed = in_parts.time().0 - started;
    assert!(ship(&in_parts).fuel < full);
    wait(&mut in_parts, FULL - 1 - passed);
    assert_eq!(ship(&in_parts).fuel, full - 1);
    wait(&mut in_parts, 1);
    assert_eq!(ship(&in_parts).fuel, full);
    let there = others(&in_parts, range(&in_parts))[0].0.clone();
    jump(&mut in_parts, &there);
}
