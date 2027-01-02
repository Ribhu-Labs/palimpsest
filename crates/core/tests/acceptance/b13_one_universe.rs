//! B13: the sim-first flavour of fast travel leaves the universe that the same trip by hand leaves
//! (ADR 0021). The trip has a walk, two rides and a change between them, in a setting of its own
//! with a market and no ship.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::{FactKind, PlayerFact},
    path_id::PathId,
    setting::Setting,
};

const SEED: u64 = 7;
/// The goal: two lines away from where the player starts.
const MILL: &str = "auth:/rim/way/slate/r0-0-0/mill";
const HOME: &str = "auth:/rim/way/slate/r0-0-0/home";
const COAST: &str = "auth:/rim/way/slate/coast";
const HILL: &str = "auth:/rim/way/slate/hill";

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/travel");
    let setting = Setting::load(&root.join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn teleport(core: &mut Core, site: &PathId) {
    let to = core.entity(site).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// A game with the player at home.
fn at_home() -> Core {
    let mut core = Core::new_game(setting(), SEED).unwrap_or_else(|e| panic!("{e}"));
    teleport(&mut core, &id(HOME));
    core
}

/// What the player does for the trip that the core plans: for a walk they let its time pass and
/// are then at its end, and for a ride they buy the ticket, board, and wait until they are there.
fn by_hand(core: &mut Core, to: &PathId) {
    for leg in core.trip(to).unwrap().legs {
        match leg.line {
            None => {
                wait(core, leg.arrival.0 - leg.departure.0);
                teleport(core, &leg.to);
            }
            Some(line) => {
                let ticket = Command::BuyTicket { line, to: leg.to };
                core.command(ticket).unwrap();
                core.command(Command::Board).unwrap();
                let arrival = core.ride().expect("a ride").arrival.0;
                wait(core, arrival - core.time().0);
            }
        }
    }
}

/// The same game twice: one made the trip by `Travel`, the other by hand.
fn both() -> (Core, Core) {
    let (mut travelled, mut walked) = (at_home(), at_home());
    let travel = Command::Travel { to: id(MILL) };
    travelled.command(travel).unwrap_or_else(|e| panic!("{e}"));
    by_hand(&mut walked, &id(MILL));
    (travelled, walked)
}

/// The lines that the fact log of a game says the player boarded, in order.
fn boarded(core: &Core) -> Vec<PathId> {
    let lines = core.facts().iter().filter_map(|fact| match fact.kind() {
        FactKind::Player(PlayerFact::Boarded { line, .. }) => Some(line.clone()),
        _ => None,
    });
    lines.collect()
}

#[test]
fn travel_takes_the_route_of_the_trip_by_hand_a_walk_two_rides_and_a_change() {
    let planned = at_home().trip(&id(MILL)).unwrap().legs;
    let lines: Vec<_> = planned.iter().map(|leg| leg.line.clone()).collect();
    assert_eq!(lines, [None, Some(id(COAST)), None, Some(id(HILL))]);
    let (travelled, walked) = both();
    assert_eq!(boarded(&travelled), [id(COAST), id(HILL)]);
    assert_eq!(boarded(&travelled), boarded(&walked));
}

#[test]
fn travel_arrives_where_and_when_the_trip_by_hand_does() {
    let mut start = at_home();
    let planned = start.trip(&id(MILL)).unwrap().legs;
    let arrival = planned.last().unwrap().arrival;
    let (travelled, walked) = both();
    assert_eq!((travelled.time(), walked.time()), (arrival, arrival));
    assert_eq!(travelled.player(), walked.player());
    teleport(&mut start, &id(MILL));
    assert_eq!(travelled.player().position, start.player().position);
    assert_eq!(travelled.ride(), None);
}

#[test]
fn travel_costs_what_the_trip_by_hand_does() {
    let before = at_home().money();
    let fare = at_home().trip(&id(MILL)).unwrap().fare;
    let (travelled, walked) = both();
    assert!(fare > 0);
    assert_eq!(travelled.money(), before - fare);
    assert_eq!(walked.money(), travelled.money());
    assert_eq!((travelled.ticket(), walked.ticket()), (None, None));
}

#[test]
fn travel_leaves_the_fact_log_and_the_state_hash_of_the_trip_by_hand() {
    let (travelled, walked) = both();
    assert_eq!(travelled.facts(), walked.facts());
    assert_eq!(travelled.state_hash(), walked.state_hash());
    // The time of the trip changed the world too, and in the same way.
    let market = id(&format!("{}/market", "auth:/rim/way/slate/r0-0-0/quay"));
    assert!(travelled.market(&market).is_some());
    assert_ne!(travelled.market(&market), at_home().market(&market));
    assert_eq!(travelled.market(&market), walked.market(&market));
}
