//! A10, its first two sentences: a proposal that breaks a rule is rejected, a valid one becomes a
//! fact with the narrator as its cause, and without an answer the fallback runs and play goes on.
//! The provider is the recorded fake. The world is that of a sample save, so nothing here depends
//! on the demo. Not looked at: the third sentence, a real server, which has a test of its own; the
//! words of the fallback; and a consult that the core refuses.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, Event},
    fact::{Cause, Fact, FactKind, MacroFact},
    narrator::{Calls, FakeProvider, NoAnswer, Rejection, ShiftDemand, ShiftSource},
    path_id::PathId,
    setting::Setting,
};
use serde_json::{Value, json};

const SEED: u64 = 7;
const MINUTE: u64 = 60 * GameTime::SECOND.0;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// How long the narrator has for an answer.
const TIME_LIMIT: u64 = 10 * MINUTE;

const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";
const OTHER_MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-2/market";
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
/// What the record of the market gives.
const PRODUCTION: i32 = 150;
const CONSUMPTION: i32 = 100;

/// The request of the first consult of [`game`], with a valid answer.
const TRANSCRIPT: &str = include_str!("../fixtures/narrator/market-news.json");
/// What that answer proposes.
const PERCENT: i32 = 20;
const TEXT: &str = "A crew came in, and every roof needs wire.";

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let world = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-narrator");
    let setting = Setting::load(&world.join("setting.toml"));
    setting.unwrap_or_else(|error| panic!("{error}"))
}

/// A new game, with the player beside the lamp, at the site of the market.
fn game() -> Core {
    let mut core = Core::new_game(setting(), SEED).unwrap();
    let to = core.entity(&id(LAMP)).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core
}

/// Gives the game a fake that has this reply to a consult now.
fn set_fake(core: &mut Core, reply: Value) -> Calls {
    let mut transcript: Value = serde_json::from_str(TRANSCRIPT).unwrap();
    let request = &mut transcript[0]["request"];
    let market = core.market(&id(MARKET)).unwrap();
    let numbers = format!("{} in stock, {} each", market.stock, market.price);
    let prompt = request["prompt"].as_str().unwrap();
    request["prompt"] = prompt.replace("5000 in stock, 450 each", &numbers).into();
    request["consult"] = core.facts().len().into();
    transcript[0]["reply"] = reply;
    let fake = FakeProvider::from_transcript(&transcript.to_string()).unwrap();
    let calls = fake.calls();
    core.set_provider(Some(Box::new(fake)));
    calls
}

fn proposal(market: &str, percent: i32, text: &str) -> String {
    json!({"market": market, "percent": percent, "text": text}).to_string()
}

fn answer(text: impl Into<String>) -> Value {
    json!({"answer": text.into()})
}

/// The player asks for news. Gives what happens at once besides.
fn consult(core: &mut Core) -> Vec<Event> {
    let market = id(MARKET);
    let command = Command::ConsultNarrator {
        market: market.clone(),
    };
    let mut events = core.command(command).unwrap();
    assert!(!events.is_empty(), "the consult did nothing");
    assert_eq!(events.remove(0), Event::NarratorConsulted { market });
    events
}

fn wait(core: &mut Core, units: u64) -> Vec<Event> {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap()
}

/// The shifts in these facts, with the time and the cause of each.
fn shifts(facts: &[Fact]) -> Vec<(GameTime, &Cause, &ShiftDemand)> {
    let shifts = facts.iter().filter_map(|fact| {
        let shift = match fact.kind() {
            FactKind::Macro(MacroFact::NarratorShift(accepted)) => accepted.shift(),
            FactKind::Macro(MacroFact::FallbackShift(shift)) => shift,
            _ => return None,
        };
        Some((fact.time(), fact.cause(), shift))
    });
    shifts.collect()
}

/// The last fact is that of the fallback at `time`, and so is the event. Gives its percentage and
/// the reason.
fn fallback(core: &Core, events: &[Event], time: u64) -> (i32, NoAnswer) {
    let facts = core.facts();
    let [(at, cause, shift)] = shifts(&facts[facts.len() - 1..])[..] else {
        panic!("the last fact is no outcome: {:?}", facts.last());
    };
    assert_eq!(at, GameTime(time));
    assert_eq!(*cause, Cause::Rule("narrator-fallback".to_owned()));
    assert_eq!(shift.market, id(MARKET));
    assert!((-10..=10).contains(&shift.percent), "{}", shift.percent);
    let reason = events.iter().find_map(|event| match event {
        Event::DemandShifted {
            shift: said,
            source: ShiftSource::Fallback(reason),
        } if said == shift => Some(reason.clone()),
        _ => None,
    });
    let reason = reason.unwrap_or_else(|| panic!("no event of the fallback: {events:?}"));
    (shift.percent, reason)
}

/// In its next tick the market uses `percent` more than its record says.
fn uses_more(core: &mut Core, percent: i32) {
    let stock = |core: &Core| i32::try_from(core.market(&id(MARKET)).unwrap().stock).unwrap();
    let before = stock(core);
    let ticks = core.macro_ticks();
    wait(core, HOUR);
    assert_eq!(core.macro_ticks(), ticks + 1);
    let used = CONSUMPTION * (100 + percent) / 100;
    assert_eq!(stock(core), before + PRODUCTION - used);
}

#[test]
fn a_proposal_that_breaks_a_rule_is_rejected() {
    type Rule = fn(&Rejection) -> bool;
    let no_proposal: Rule = |rejection| matches!(rejection, Rejection::NoProposal(_));
    let more = json!({"market": MARKET, "percent": 5, "text": TEXT, "price": 1});
    let wrong_type = json!({"market": MARKET, "percent": "5", "text": TEXT});
    let cases: [(&str, String, Rule); 11] = [
        ("no JSON", TEXT.to_owned(), no_proposal),
        ("an unknown field", more.to_string(), no_proposal),
        ("a wrong type", wrong_type.to_string(), no_proposal),
        (
            "a field is missing",
            json!({"market": MARKET, "percent": 5}).to_string(),
            no_proposal,
        ),
        (
            "another type",
            json!([MARKET, 5, TEXT]).to_string(),
            no_proposal,
        ),
        (
            "another market",
            proposal(OTHER_MARKET, 5, TEXT),
            |rejection| *rejection == Rejection::OtherMarket(id(OTHER_MARKET)),
        ),
        ("too much", proposal(MARKET, 21, TEXT), |rejection| {
            *rejection == Rejection::Percent(21)
        }),
        ("too little", proposal(MARKET, -21, TEXT), |rejection| {
            *rejection == Rejection::Percent(-21)
        }),
        (
            "a long text",
            proposal(MARKET, 5, &"x".repeat(281)),
            |rejection| *rejection == Rejection::Text,
        ),
        ("no text", proposal(MARKET, 5, ""), |rejection| {
            *rejection == Rejection::Text
        }),
        ("a line end", proposal(MARKET, 5, "a\nb"), |rejection| {
            *rejection == Rejection::Text
        }),
    ];
    for (name, text, rule) in cases {
        let mut core = game();
        set_fake(&mut core, answer(text));
        assert_eq!(consult(&mut core), [], "{name}");
        assert_eq!(shifts(core.facts()), [], "{name}");
        let events = core.pump();
        let (percent, reason) = fallback(&core, &events, 0);
        let NoAnswer::Rejected(rejection) = reason else {
            panic!("{name}: {reason:?}");
        };
        assert!(rule(&rejection), "{name}: {rejection:?}");
        let causes = core.facts().iter().map(Fact::cause);
        assert_eq!(causes.filter(|cause| **cause == Cause::Narrator).count(), 0);
        uses_more(&mut core, percent);
    }
}

#[test]
fn a_second_shift_on_one_day_is_rejected() {
    let mut core = game();
    let ask = |core: &mut Core, percent| {
        set_fake(core, answer(proposal(MARKET, percent, TEXT)));
        assert_eq!(consult(core), []);
        core.pump()
    };
    ask(&mut core, 20);
    assert_eq!(shifts(core.facts()).len(), 1);
    assert_eq!(*core.facts().last().unwrap().cause(), Cause::Narrator);

    // The last moment of the day of the first shift.
    wait(&mut core, DAY - 1);
    let events = ask(&mut core, 15);
    let (percent, reason) = fallback(&core, &events, DAY - 1);
    assert_eq!(reason, NoAnswer::Rejected(Rejection::SameDay));

    // The next day starts, with a tick.
    wait(&mut core, 1);
    uses_more(&mut core, percent);
    ask(&mut core, 15);
    assert_eq!(*core.facts().last().unwrap().cause(), Cause::Narrator);
    uses_more(&mut core, 15);
}

#[test]
fn a_valid_proposal_becomes_a_fact_of_the_narrator() {
    let longest = "é".repeat(280);
    let cases = [
        (PERCENT, TEXT),
        (-20, TEXT),
        (0, "x"),
        (1, longest.as_str()),
    ];
    for (percent, text) in cases {
        let mut core = game();
        if percent == PERCENT {
            // As the file has it.
            let fake = FakeProvider::from_transcript(TRANSCRIPT).unwrap();
            core.set_provider(Some(Box::new(fake)));
        } else {
            set_fake(&mut core, answer(proposal(MARKET, percent, text)));
        }
        assert_eq!(consult(&mut core), []);
        for _ in 0..10 {
            core.step().unwrap();
        }
        assert_eq!(shifts(core.facts()), []);
        let shift = ShiftDemand {
            market: id(MARKET),
            percent,
            text: text.to_owned(),
        };
        let source = ShiftSource::Narrator;
        let event = Event::DemandShifted {
            shift: shift.clone(),
            source,
        };
        assert_eq!(core.pump(), [event]);
        assert_eq!(
            shifts(core.facts()),
            [(core.time(), &Cause::Narrator, &shift)]
        );
        uses_more(&mut core, percent);
        uses_more(&mut core, percent);
        assert_eq!(shifts(core.facts()).len(), 1);
    }
}

#[test]
fn without_a_narrator_the_fallback_runs_at_once() {
    // An error.
    let mut core = game();
    set_fake(&mut core, json!({"error": "connection refused"}));
    assert_eq!(consult(&mut core), []);
    let events = core.pump();
    let (percent, reason) = fallback(&core, &events, 0);
    assert_eq!(reason, NoAnswer::Failed("connection refused".to_owned()));
    uses_more(&mut core, percent);

    // The provider takes no request: the fake expects none.
    let mut core = game();
    let fake = FakeProvider::from_transcript("[]").unwrap();
    core.set_provider(Some(Box::new(fake)));
    let events = consult(&mut core);
    let (percent, reason) = fallback(&core, &events, 0);
    assert!(matches!(reason, NoAnswer::Failed(_)), "{reason:?}");
    uses_more(&mut core, percent);

    // No provider.
    let mut core = game();
    let events = consult(&mut core);
    let (percent, reason) = fallback(&core, &events, 0);
    assert_eq!(reason, NoAnswer::NoProvider);
    uses_more(&mut core, percent);
}

#[test]
fn play_goes_on_while_the_narrator_does_not_answer() {
    for by_steps in [true, false] {
        let mut core = game();
        wait(&mut core, MINUTE);
        let calls = set_fake(&mut core, json!("never"));
        assert_eq!(consult(&mut core), []);
        assert_eq!(calls.submits(), 1);

        for _ in 0..60 {
            core.step().unwrap();
            assert_eq!(core.pump(), []);
        }
        assert_eq!(calls.polls(), 60);
        core.command(Command::Take { item: id(LAMP) }).unwrap();
        wait(&mut core, MINUTE);
        core.command(Command::Drop { item: id(LAMP) }).unwrap();
        // Away from the market.
        let mut to = core.player().position.clone();
        to.coordinates = to.coordinates.map(|x| -x);
        core.command(Command::Teleport { to }).unwrap();
        assert_eq!(shifts(core.facts()), []);

        let ends = MINUTE + TIME_LIMIT;
        let events = if by_steps {
            let mut events = Vec::new();
            while events.is_empty() {
                assert!(core.time() < GameTime(ends), "the time limit passed");
                assert_eq!(core.pump(), []);
                events = core.step().unwrap();
                events.retain(|event| *event != Event::Landed);
            }
            events
        } else {
            wait(&mut core, TIME_LIMIT)
        };
        assert!(core.time() >= GameTime(ends));
        assert_eq!(shifts(core.facts()).len(), 1);
        let (percent, reason) = fallback(&core, &events, ends);
        assert_eq!(reason, NoAnswer::Late);

        core.step().unwrap();
        uses_more(&mut core, percent);
        assert_eq!(calls.submits(), 1);
    }
}

#[test]
fn a_loaded_consult_takes_the_fallback_and_calls_no_provider() {
    let mut core = game();
    let calls = set_fake(&mut core, json!("never"));
    assert_eq!(consult(&mut core), []);
    core.step().unwrap();
    assert_eq!(core.pump(), []);
    let counts = |calls: &Calls| (calls.submits(), calls.polls());
    assert_eq!(counts(&calls), (1, 1));

    let saved = core.save().unwrap();
    let load = || Core::load(setting(), &saved).unwrap().0;
    let (mut without, mut with) = (load(), load());
    assert_eq!(counts(&calls), (1, 1));
    assert_eq!(shifts(without.facts()), []);

    // This one would have an answer, if the core asked again.
    let later = set_fake(&mut with, answer(proposal(MARKET, 20, TEXT)));
    assert_eq!(with.pump(), []);
    let games = [&mut core, &mut without, &mut with].map(|core| {
        let events = wait(core, TIME_LIMIT);
        let (percent, reason) = fallback(core, &events, TIME_LIMIT);
        assert_eq!(reason, NoAnswer::Late);
        uses_more(core, percent);
        (core.facts().to_vec(), core.state_hash())
    });
    assert_eq!(games[0], games[1]);
    assert_eq!(games[0], games[2]);
    assert_eq!(counts(&calls), (1, 1));
    assert_eq!(later.submits(), 0);
}
