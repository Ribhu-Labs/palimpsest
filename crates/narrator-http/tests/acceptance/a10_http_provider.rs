//! A10, its third sentence: against a local test server that speaks the OpenAI chat API, the HTTP
//! provider sends a request and parses the answer. The answer becomes a fact of the narrator, and
//! without one the fallback runs and play goes on. The world, the request and the answer are those
//! of the recorded consult that the core's test of A10 plays, so nothing here depends on the demo.
//!
//! The clock of the game decides when it is too late. So a case takes a number of steps while the
//! consult is open, and then the clock stands still until the outcome comes. One goes on to the
//! deadline, and asks for an answer before each step, as a client does. The first two sentences of
//! A10 have their test in the core.

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use palimpsest_core::{
    command::{Command, Core, Event},
    fact::{Cause, FactKind, MacroFact},
    narrator::{ANSWER_TIME, NoAnswer, ShiftDemand, ShiftSource},
    path_id::PathId,
    setting::Setting,
};
use palimpsest_narrator_http::HttpProvider;
use serde_json::{Value, json};

use crate::server::{LIMIT, Server, completion, refusing};

const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";
/// An item at the site of the market.
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
/// The request of the first consult of [`game`], with a valid answer.
const TRANSCRIPT: &str = include_str!("../../../core/tests/fixtures/narrator/market-news.json");
/// Far fewer than the 1,500 that reach the deadline.
const STEPS: u64 = 100;

/// A new game with the player at the market and the HTTP provider, which has this `narrator.toml`.
fn game(config: &str) -> Core {
    let world = Path::new(env!("CARGO_MANIFEST_DIR"));
    let world = world.join("../core/tests/fixtures/saves/v1-narrator/setting.toml");
    let setting = Setting::load(&world).unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting, 7).unwrap();
    let lamp = core.entity(&LAMP.parse().unwrap()).unwrap().unwrap();
    let to = lamp.position;
    core.command(Command::Teleport { to }).unwrap();
    let provider = HttpProvider::new(toml::from_str(config).unwrap()).unwrap();
    core.set_provider(Some(Box::new(provider)));
    core
}

/// The player asks for news, and nothing comes of it yet.
fn consult(core: &mut Core) {
    let market: PathId = MARKET.parse().unwrap();
    let command = Command::ConsultNarrator {
        market: market.clone(),
    };
    let events = core.command(command).unwrap();
    assert_eq!(events, [Event::NarratorConsulted { market }]);
}

/// The outcomes of consults in the log, each with its cause.
fn shifts(core: &Core) -> Vec<(Cause, ShiftDemand)> {
    let shifts = core.facts().iter().filter_map(|fact| {
        let shift = match fact.kind() {
            FactKind::Macro(MacroFact::NarratorShift(accepted)) => accepted.shift(),
            FactKind::Macro(MacroFact::FallbackShift(shift)) => shift,
            _ => return None,
        };
        Some((fact.cause().clone(), shift.clone()))
    });
    shifts.collect()
}

/// Takes steps while the consult is open.
fn play(core: &mut Core) {
    let start = core.time();
    for _ in 0..STEPS {
        core.step().unwrap();
    }
    assert!(core.time() > start);
    assert_eq!(shifts(core), []);
}

/// Asks for the outcome without a step, as long as it takes.
fn outcome(core: &mut Core) -> (ShiftDemand, ShiftSource) {
    let start = Instant::now();
    loop {
        let events = core.pump();
        if let [Event::DemandShifted { shift, source }] = &events[..] {
            return (shift.clone(), source.clone());
        }
        assert_eq!(events, []);
        assert!(start.elapsed() < LIMIT, "no outcome came");
        thread::sleep(Duration::from_millis(1));
    }
}

/// The one outcome is that of the fallback, and the game goes on.
fn is_fallback(core: &mut Core, shift: ShiftDemand) {
    let cause = Cause::Rule("narrator-fallback".to_owned());
    assert_eq!(shifts(core), [(cause, shift)]);
    let before = core.time();
    core.step().unwrap();
    assert!(core.time() > before);
}

/// The text of the narrator in the recording. It is a valid proposal.
fn proposal(recorded: &Value) -> &str {
    recorded["reply"]["answer"].as_str().unwrap()
}

#[test]
fn a_consult_goes_to_the_server_and_its_answer_becomes_a_fact() {
    let recorded: Value = serde_json::from_str(TRANSCRIPT).unwrap();
    let (request, proposal) = (&recorded[0]["request"], proposal(&recorded[0]));
    let server = Server::start();
    let mut core = game(&format!(
        "endpoint = \"{}\"\nmodel = \"local\"\nmax_completion_tokens = 300",
        server.endpoint()
    ));

    consult(&mut core);
    let exchange = server.next();
    assert_eq!(exchange.method, "POST");
    assert_eq!(exchange.path, "/v1/chat/completions");
    let content_type = exchange.headers["content-type"].split(';').next();
    assert_eq!(content_type, Some("application/json"));
    let sent = exchange.json();
    assert_eq!(sent["model"], "local");
    let messages = json!([
        {"role": "system", "content": request["system"]},
        {"role": "user", "content": request["prompt"]},
    ]);
    assert_eq!(sent["messages"], messages);
    assert_eq!(sent["max_completion_tokens"], 300);
    assert_eq!(sent["temperature"], 0);
    let format = &sent["response_format"];
    assert_eq!(format["type"], "json_schema");
    assert_eq!(format["json_schema"]["schema"], request["schema"]);

    play(&mut core);
    assert_eq!(core.pump(), []);
    exchange.answer(200, &completion(proposal));
    let (shift, source) = outcome(&mut core);
    assert_eq!(shift, serde_json::from_str(proposal).unwrap());
    assert_eq!(source, ShiftSource::Narrator);
    assert_eq!(shifts(&core), [(Cause::Narrator, shift)]);
}

#[test]
fn without_an_answer_the_fallback_runs_and_play_goes_on() {
    let recorded: Value = serde_json::from_str(TRANSCRIPT).unwrap();
    let valid = completion(proposal(&recorded[0]));
    let (silent, server) = (Server::start(), Server::start());
    let (_taken, refusing) = refusing();
    // The long limit is over [`LIMIT`], so an error has to come without another try.
    let cases = [
        ("it never answers", silent.endpoint(), 200),
        ("it refuses the connection", refusing, 60_000),
        ("it answers with 500", server.endpoint(), 60_000),
    ];
    for (name, endpoint, timeout) in cases {
        let mut core = game(&format!(
            "endpoint = \"{endpoint}\"\nmodel = \"local\"\ntimeout_ms = {timeout}"
        ));
        let start = Instant::now();
        consult(&mut core);
        let open = (endpoint == server.endpoint()).then(|| server.next());
        play(&mut core);
        if let Some(open) = open {
            // Only the status is wrong.
            open.answer(500, &valid);
        }
        let (shift, source) = outcome(&mut core);
        if endpoint == silent.endpoint() {
            // It waited for an answer.
            assert!(start.elapsed() >= Duration::from_millis(timeout), "{name}");
        }
        let failed = matches!(source, ShiftSource::Fallback(NoAnswer::Failed(_)));
        assert!(failed, "{name}: {source:?}");
        is_fallback(&mut core, shift);
    }
}

#[test]
fn a_server_that_never_answers_does_not_stop_play_until_the_deadline() {
    let server = Server::start();
    let mut core = game(&format!(
        "endpoint = \"{}\"\nmodel = \"local\"\ntimeout_ms = 60000",
        server.endpoint()
    ));
    let deadline = core.time().0 + ANSWER_TIME.0;
    consult(&mut core);
    let _open = server.next();
    play(&mut core);
    let start = Instant::now();
    let events = loop {
        assert!(start.elapsed() < LIMIT, "play is too slow");
        assert!(core.time().0 < deadline, "the deadline passed");
        assert_eq!(core.pump(), []);
        let mut events = core.step().unwrap();
        events.retain(|event| matches!(event, Event::DemandShifted { .. }));
        if !events.is_empty() {
            break events;
        }
    };
    assert!(core.time().0 >= deadline);
    let [Event::DemandShifted { shift, source }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(*source, ShiftSource::Fallback(NoAnswer::Late));
    is_fallback(&mut core, shift.clone());
}
