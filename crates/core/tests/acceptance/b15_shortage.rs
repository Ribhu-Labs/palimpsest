//! B15: the macro simulation changes the transport network. When the market that supplies a line
//! runs out, the line stops and a trip avoids it, and when stock returns it runs again. The log has
//! a rule of the macro tick as the cause, and 720 ticks with the network take less than a second in
//! a debug build (ADR 0021). The setting is that of a sample save: a line that a market supplies, a
//! slower way round it, no ship, and a market that the news of the recorded fake turns both ways.
//! Not looked at: where the vehicles of a stopped line are, who is on one, what a trip does when
//! its line stops on the way, and whether a held ticket of a stopped line boards.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core},
    fact::{Cause, ChangedLine, FactKind, MacroFact},
    lookup::within,
    narrator::FakeProvider,
    path_id::PathId,
    setting::Setting,
    transport::STOP_REACH,
};

const SEED: u64 = 7;
const HOUR: u64 = 3_600 * GameTime::SECOND.0;
/// 30 standard days.
const TICKS: u64 = 720;
/// For the whole wait, in a debug build too.
const BUDGET: Duration = Duration::from_secs(1);
const DEPOT: &str = "auth:/rim/lode/slate/r0-0-0/depot";
const MINE: &str = "auth:/rim/lode/slate/r0-0-0/mine";
const MARKET: &str = "auth:/rim/lode/slate/r0-0-0/depot/market";
/// The line that the market supplies.
const SUPPLIED: &str = "auth:/rim/lode/slate/shuttle";
/// The way round it.
const ROUND: &str = "auth:/rim/lode/slate/round";

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-lines");
    let setting = Setting::load(&root.join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// A game with the player at the depot, and a narrator that has this news of the market, in
/// order.
fn at_the_depot(news: &[i32]) -> Core {
    let mut core = Core::new_game(setting(), SEED).unwrap_or_else(|e| panic!("{e}"));
    let parts: Vec<_> = news
        .iter()
        .map(|percent| {
            let answer = format!(
                r#"{{\"market\": \"{MARKET}\", \"percent\": {percent}, \"text\": \"News.\"}}"#
            );
            format!(r#"{{"reply": {{"answer": "{answer}"}}}}"#)
        })
        .collect();
    let fake = FakeProvider::from_transcript(&format!("[{}]", parts.join(","))).unwrap();
    core.set_provider(Some(Box::new(fake)));
    let to = core.entity(&id(DEPOT)).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// Asks for news at the market, and lets the answer in.
fn hear_the_news(core: &mut Core) {
    let market = id(MARKET);
    core.command(Command::ConsultNarrator { market }).unwrap();
    core.pump();
}

/// Waits until this time.
fn wait_until(core: &mut Core, time: u64) {
    let now = core.time().0;
    wait(core, time - now);
}

fn stock(core: &Core) -> u32 {
    core.market(&id(MARKET)).unwrap().stock
}

/// Whether a departure of this line is among the next ones at the depot.
fn leaves_the_depot(core: &Core, line: &str) -> bool {
    let departures = core.departures(&id(DEPOT), 100);
    departures.iter().any(|it| it.line == id(line))
}

/// The lines that the plan of the trip to the mine rides.
fn ridden(core: &Core) -> Vec<PathId> {
    let trip = core.trip(&id(MINE)).unwrap_or_else(|e| panic!("{e}"));
    trip.legs.into_iter().filter_map(|leg| leg.line).collect()
}

fn ticket(line: &str) -> Command {
    Command::BuyTicket {
        line: id(line),
        to: id(MINE),
    }
}

/// Each change of a line in the log, with the time and the cause of its fact.
fn changes(core: &Core) -> Vec<(u64, Cause, ChangedLine)> {
    let mut found = Vec::new();
    for fact in core.facts() {
        if let FactKind::Macro(MacroFact::Lines(changed)) = fact.kind() {
            let all = changed.iter().cloned();
            found.extend(all.map(|line| (fact.time().0, fact.cause().clone(), line)));
        }
    }
    found
}

/// A change of the supplied line, as the rule writes it.
fn change(time: u64, suspended: bool) -> (u64, Cause, ChangedLine) {
    let line = ChangedLine {
        id: id(SUPPLIED),
        suspended,
    };
    (time, Cause::Rule("transport".to_owned()), line)
}

#[test]
fn a_line_stops_when_its_market_runs_out_and_runs_again_when_stock_returns() {
    let mut core = at_the_depot(&[-20, 20]);
    assert_eq!(stock(&core), 3);
    assert!(leaves_the_depot(&core, SUPPLIED));
    assert_eq!(ridden(&core), [id(SUPPLIED)]);

    // The third tick takes the last of the stock.
    wait(&mut core, 3 * HOUR);
    assert_eq!(stock(&core), 0);
    assert_eq!(changes(&core), [change(3 * HOUR, true)]);
    // It stops: nothing of it leaves, and no ticket is sold.
    assert!(!leaves_the_depot(&core, SUPPLIED));
    assert!(leaves_the_depot(&core, ROUND));
    let money = core.money();
    let refused = core.command(ticket(SUPPLIED));
    assert_eq!(refused, Err(CommandError::LineSuspended(id(SUPPLIED))));
    assert_eq!((core.money(), core.ticket()), (money, None));
    // And a trip avoids it, by the way round.
    assert_eq!(ridden(&core), [id(ROUND)]);
    // It stays so while the stock does.
    wait(&mut core, 2 * HOUR);
    assert!(!leaves_the_depot(&core, SUPPLIED));
    assert!(leaves_the_depot(&core, ROUND));

    // Stock returns with the news, at the next tick.
    hear_the_news(&mut core);
    wait_until(&mut core, 6 * HOUR);
    assert!(stock(&core) > 0);
    let both = [change(3 * HOUR, true), change(6 * HOUR, false)];
    assert_eq!(changes(&core), both);
    assert!(leaves_the_depot(&core, SUPPLIED));
    assert_eq!(ridden(&core), [id(SUPPLIED)]);
    // It takes the player to the mine again.
    core.command(ticket(SUPPLIED)).unwrap();
    core.command(Command::Board).unwrap();
    let arrival = core.ride().expect("a ride").arrival.0;
    wait_until(&mut core, arrival);
    let mine = core.entity(&id(MINE)).unwrap().unwrap().position;
    assert!(within(&core.player().position, &mine, STOP_REACH));

    // And stops again when the stock runs out again. The news of a market changes once a day.
    let depot = core.entity(&id(DEPOT)).unwrap().unwrap().position;
    core.command(Command::Teleport { to: depot }).unwrap();
    wait_until(&mut core, 24 * HOUR);
    assert!(leaves_the_depot(&core, SUPPLIED));
    hear_the_news(&mut core);
    wait(&mut core, 12 * HOUR);
    assert_eq!(stock(&core), 0);
    let all = [both[0].clone(), both[1].clone(), change(26 * HOUR, true)];
    assert_eq!(changes(&core), all);
    assert!(!leaves_the_depot(&core, SUPPLIED));
    assert!(leaves_the_depot(&core, ROUND));
    assert_eq!(ridden(&core), [id(ROUND)]);
}

#[test]
fn a_month_of_ticks_with_the_network_takes_less_than_a_second() {
    // The fastest of three, so that a busy machine does not decide.
    let mut fastest = Duration::MAX;
    for _ in 0..3 {
        let mut core = at_the_depot(&[]);
        let start = Instant::now();
        wait(&mut core, TICKS * HOUR);
        fastest = fastest.min(start.elapsed());
        assert_eq!(core.macro_ticks(), TICKS);
        assert_eq!(changes(&core), [change(3 * HOUR, true)]);
    }
    assert!(fastest < BUDGET, "{TICKS} ticks took {fastest:?}");
}
