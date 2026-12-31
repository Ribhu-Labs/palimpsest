//! A10, its first two sentences: a proposal that breaks a rule is rejected, a valid one becomes a
//! fact with the narrator as its cause, and without an answer the fallback runs and play goes on.
//! The provider is the recorded fake. The world is that of a sample save, and one more market, so
//! nothing here depends on the demo. One case compares the whole request with a recorded one. In the
//! others the fake takes any, because they are about what becomes of an answer. Not looked at: the
//! third sentence, a local test server, which has a test of its own; the words of the fallback; a
//! consult that the core refuses; and the save and the replay of an accepted proposal.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, Event},
    fact::{Cause, Fact, FactKind, MacroFact},
    narrator::{ANSWER_TIME, Calls, FakeProvider, NoAnswer, Rejection, ShiftDemand, ShiftSource},
    path_id::PathId,
    setting::Setting,
};
use serde_json::{Value, json};

const SEED: u64 = 7;
const MINUTE: u64 = 60 * GameTime::SECOND.0;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// How long the narrator has for an answer.
const TIME_LIMIT: u64 = ANSWER_TIME.0;

const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";
/// At the same site. Without a shift no tick changes it.
const OTHER_MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/stall";
const OTHER_RECORD: &str = r#"
[[market]]
id = "auth:/rim/lode/pebble/r0-3-3/site-1/stall"
good = "soap"
stock = 500
target_stock = 500
capacity = 1000
production_per_tick = 100
consumption_per_tick = 100
base_price = 10
min_price = 1
max_price = 100
"#;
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
    let file = "records/news.toml";
    let text = std::fs::read_to_string(world.join("pack").join(file)).unwrap() + OTHER_RECORD;
    let setting = Setting::load_with_text(&world.join("setting.toml"), "news", file, &text);
    setting.unwrap_or_else(|error| panic!("{error}"))
}

/// A new game, with the player beside the lamp, at the site of the market.
fn game() -> Core {
    let mut core = Core::new_game(setting(), SEED).unwrap();
    let to = core.entity(&id(LAMP)).unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core
}

/// Gives the game a fake that has this reply to the next consult, whatever it asks.
fn set_fake(core: &mut Core, reply: Value) -> Calls {
    let transcript = json!([{"reply": reply}]).to_string();
    let fake = FakeProvider::from_transcript(&transcript).unwrap_or_else(|error| panic!("{error}"));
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
    consult_at(core, MARKET)
}

fn consult_at(core: &mut Core, market: &str) -> Vec<Event> {
    let market = id(market);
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

/// The last outcome in the log is that of the fallback at `time`, and so is the event. Gives its
/// percentage and the reason.
fn fallback(core: &Core, events: &[Event], time: u64) -> (i32, NoAnswer) {
    let [.., (at, cause, shift)] = shifts(core.facts())[..] else {
        panic!("there is no outcome");
    };
    assert_eq!(at, GameTime(time));
    assert_eq!(*cause, Cause::Rule("narrator-fallback".to_owned()));
    assert_eq!(shift.market, id(MARKET));
    assert!((-10..=10).contains(&shift.percent), "{}", shift.percent);
    assert!(!shift.text.is_empty());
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
    let cases: [(&str, String, Rule); 13] = [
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
        (
            "another direction",
            proposal(MARKET, 5, "a\u{202e}b"),
            |rejection| *rejection == Rejection::Text,
        ),
        (
            "no letter or digit",
            proposal(MARKET, 5, " "),
            |rejection| *rejection == Rejection::Text,
        ),
    ];
    let mut fallbacks = Vec::new();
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
        fallbacks.push((name, shifts(core.facts())[0].2.clone()));
        uses_more(&mut core, percent);
    }
    // Nothing of a rejected proposal is in the fallback.
    for (name, shift) in &fallbacks {
        assert_eq!(*shift, fallbacks[0].1, "{name}");
    }
}

#[test]
fn a_second_shift_on_one_day_is_rejected() {
    let mut core = game();
    let ask = |core: &mut Core, market, percent| {
        set_fake(core, answer(proposal(market, percent, TEXT)));
        assert_eq!(consult_at(core, market), []);
        core.pump()
    };
    let accepted = |core: &Core, market, percent| {
        let [.., (_, cause, shift)] = shifts(core.facts())[..] else {
            panic!("there is no outcome");
        };
        assert_eq!(*cause, Cause::Narrator);
        assert_eq!((&shift.market, shift.percent), (&id(market), percent));
    };

    // A fallback does not count.
    let noon = DAY / 2;
    wait(&mut core, noon);
    let events = ask(&mut core, MARKET, 21);
    let (_, reason) = fallback(&core, &events, noon);
    assert_eq!(reason, NoAnswer::Rejected(Rejection::Percent(21)));
    ask(&mut core, MARKET, 20);
    accepted(&core, MARKET, 20);

    // The last moment of that day.
    wait(&mut core, DAY - noon - 1);
    let events = ask(&mut core, MARKET, 15);
    let (percent, reason) = fallback(&core, &events, DAY - 1);
    assert_eq!(reason, NoAnswer::Rejected(Rejection::SameDay));

    // Over midnight: another day, though less than 24 hours after the first shift.
    uses_more(&mut core, percent);
    ask(&mut core, MARKET, 15);
    accepted(&core, MARKET, 15);
    uses_more(&mut core, 15);

    // The other market has had none on this day.
    ask(&mut core, OTHER_MARKET, 5);
    accepted(&core, OTHER_MARKET, 5);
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
            // As the file has it, with the whole request.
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
fn an_answer_after_the_time_limit_changes_nothing() {
    let mut core = game();
    set_fake(&mut core, answer(proposal(MARKET, 20, TEXT)));
    assert_eq!(consult(&mut core), []);
    let events = wait(&mut core, TIME_LIMIT);
    let (percent, reason) = fallback(&core, &events, TIME_LIMIT);
    assert_eq!(reason, NoAnswer::Late);
    assert_eq!(core.pump(), []);
    assert_eq!(shifts(core.facts()).len(), 1);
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
        // One unit more, so that no step ends at the time limit.
        wait(&mut core, MINUTE + 1);
        core.command(Command::Drop { item: id(LAMP) }).unwrap();
        // Away from the market.
        let mut to = core.player().position.clone();
        to.coordinates = to.coordinates.map(|x| -x);
        let to = core.ground(&to).unwrap().unwrap();
        core.command(Command::Teleport { to }).unwrap();
        assert_eq!(shifts(core.facts()), []);

        let ends = MINUTE + TIME_LIMIT;
        let events = if by_steps {
            let mut events = Vec::new();
            while events.is_empty() {
                assert!(core.time() < GameTime(ends), "the time limit passed");
                assert_eq!(core.pump(), []);
                events = core.step().unwrap();
                events.retain(|event| matches!(event, Event::DemandShifted { .. }));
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
