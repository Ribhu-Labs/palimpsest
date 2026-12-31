//! The narrator interface (`docs/adr/0011-narrator-interface.md`): when a consult has its outcome,
//! in a game, in its replay and in its load. The acceptance test of A10 has the rules of a
//! proposal.

use std::{path::Path, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, ReplayError},
    fact::{Cause, Fact, FactKind, MacroFact, PlayerFact, Position},
    narrator::{
        ANSWER_TIME, Answer, Calls, FakeProvider, NoAnswer, Provider, Rejection, Request,
        ShiftDemand, ShiftSource,
    },
    path_id::PathId,
    record::RecordType,
    save::LoadError,
    setting::Setting,
};
use proptest::prelude::*;
use serde_json::{Value, json};

const HOUR: u64 = GameTime::HOUR.0;
const DAY: u64 = GameTime::DAY.0;
const LIMIT: u64 = ANSWER_TIME.0;
const STEP: u64 = 24;

const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
const COIL: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/coil";
const TEXT: &str = "More roofs.";
const TRANSCRIPT: &str = include_str!("fixtures/narrator/market-news.json");
const RECORDS: &str = include_str!("fixtures/saves/v1-narrator/pack/records/news.toml");

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn load_setting(path: &str) -> Setting {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    Setting::load(&path).unwrap_or_else(|error| panic!("{error}"))
}

static WORLD: LazyLock<Setting> =
    LazyLock::new(|| load_setting("tests/fixtures/saves/v1-narrator/setting.toml"));

/// The world with `to` in place of `from` in its records.
fn world_with(from: &str, to: &str) -> Setting {
    assert!(RECORDS.contains(from), "{from}");
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-narrator/setting.toml");
    let records = RECORDS.replace(from, to);
    let setting = Setting::load_with_text(&path, "news", "records/news.toml", &records);
    setting.unwrap_or_else(|error| panic!("{error}"))
}

/// Without a shift no tick changes the market, so none has a fact.
static AT_REST: LazyLock<Setting> =
    LazyLock::new(|| world_with("production_per_tick = 150", "production_per_tick = 100"));

fn place(core: &Core, item: &str) -> Position {
    core.entity(&id(item)).unwrap().unwrap().position
}

/// A new game, with the player beside the lamp, at the site of the market.
fn game_in(setting: &Setting) -> Core {
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let to = place(&core, LAMP);
    core.command(Command::Teleport { to }).unwrap();
    core
}

fn game() -> Core {
    game_in(&WORLD)
}

fn consult(core: &mut Core) -> Result<Vec<Event>, CommandError> {
    core.command(Command::ConsultNarrator { market: id(MARKET) })
}

fn wait(core: &mut Core, units: u64) -> Vec<Event> {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap()
}

/// Waits up to this time.
fn wait_to(core: &mut Core, time: u64) -> Vec<Event> {
    let units = time - core.time().0;
    wait(core, units)
}

fn proposal(percent: i32) -> String {
    json!({"market": MARKET, "percent": percent, "text": TEXT}).to_string()
}

/// Gives the game a fake that takes one request, whatever it is, and has this text or error for it,
/// or never an answer.
fn set_answer(core: &mut Core, answer: Option<Result<String, String>>) {
    let reply = match answer {
        Some(Ok(text)) => json!({"answer": text}),
        Some(Err(error)) => json!({"error": error}),
        None => json!("never"),
    };
    let transcript = json!([{"reply": reply}]).to_string();
    let fake = FakeProvider::from_transcript(&transcript).unwrap();
    core.set_provider(Some(Box::new(fake)));
}

/// What happened, and when.
fn log(facts: &[Fact]) -> Vec<(&'static str, u64)> {
    let name = |fact: &Fact| match fact.kind() {
        FactKind::Player(PlayerFact::Moved { .. }) => "moved",
        FactKind::Player(PlayerFact::Waited { .. }) => "waited",
        FactKind::Player(PlayerFact::Consulted { .. }) => "consulted",
        FactKind::Player(PlayerFact::Jumped { .. }) => "jumped",
        FactKind::Player(_) => "item",
        FactKind::Macro(MacroFact::Markets(_)) => "tick",
        FactKind::Macro(MacroFact::NarratorShift(_)) => "narrator",
        FactKind::Macro(MacroFact::FallbackShift(_)) => "fallback",
        _ => "another",
    };
    facts
        .iter()
        .map(|fact| (name(fact), fact.time().0))
        .collect()
}

fn percent_of(fact: &Fact) -> Option<i32> {
    match fact.kind() {
        FactKind::Macro(MacroFact::NarratorShift(accepted)) => Some(accepted.shift().percent),
        FactKind::Macro(MacroFact::FallbackShift(shift)) => Some(shift.percent),
        _ => None,
    }
}

fn number(setting: &Setting, field: &str) -> i64 {
    let record = setting.record(RecordType::Market, MARKET).unwrap();
    record.get(field).unwrap().as_integer().unwrap()
}

/// The stock that the market has to have, from the times and percentages of the shifts alone. An
/// outcome at a whole hour comes after the tick of that hour.
fn stock(core: &Core) -> i64 {
    let of = |field| number(core.setting(), field);
    let shifts = core
        .facts()
        .iter()
        .filter_map(|fact| Some((fact.time().0, percent_of(fact)?)));
    let shifts: Vec<_> = shifts.collect();
    let mut stock = of("stock");
    for hour in 1..=core.time().0 / HOUR {
        let before = shifts.iter().rev().find(|(time, _)| *time < hour * HOUR);
        let percent = i64::from(before.map_or(0, |(_, percent)| *percent));
        let used = of("consumption_per_tick") * (100 + percent) / 100;
        stock = (stock + of("production_per_tick") - used).clamp(0, of("capacity"));
    }
    stock
}

fn load(setting: &Setting, save: &[u8]) -> Core {
    let (core, report) = Core::load(setting.clone(), save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, []);
    core
}

/// The replay and the load of a game are the same game, now and after two more hours. In both an
/// open consult has no provider any more, so the game itself has to have none that answers.
fn assert_same_game(core: &Core) {
    let setting = core.setting();
    assert_eq!(
        i64::from(core.market(&id(MARKET)).unwrap().stock),
        stock(core),
        "{:?}",
        log(core.facts())
    );

    let save = core.save().unwrap();
    let mut loaded = load(setting, &save);
    assert_eq!(loaded.save().unwrap(), save);
    assert_eq!(loaded.state_hash(), core.state_hash());
    // As a commit now would leave the game.
    let replayed = Core::replay(setting.clone(), 7, loaded.facts());
    let mut replayed = replayed.unwrap_or_else(|e| panic!("{e}: {:?}", log(loaded.facts())));
    assert_eq!(replayed.facts(), loaded.facts());
    assert_eq!(replayed.state_hash(), core.state_hash());
    assert_eq!(replayed.save().unwrap(), save);

    let ends = [&mut loaded, &mut replayed].map(|core| {
        wait(core, 2 * HOUR);
        assert_eq!(
            i64::from(core.market(&id(MARKET)).unwrap().stock),
            stock(core)
        );
        (core.facts().to_vec(), core.state_hash())
    });
    assert_eq!(ends[0], ends[1]);
}

#[test]
fn a_consult_that_cannot_be_is_refused_and_changes_nothing() {
    let refused = |core: &mut Core, market: &str, error: CommandError| {
        let before = (core.facts().to_vec(), core.state_hash());
        let command = Command::ConsultNarrator { market: id(market) };
        assert_eq!(core.command(command), Err(error));
        assert_eq!((core.facts().to_vec(), core.state_hash()), before);
    };
    let mut core = Core::new_game(WORLD.clone(), 7).unwrap();
    refused(&mut core, MARKET, CommandError::NotAtMarket(id(MARKET)));
    for other in [LAMP, "auth:/rim", "gen:/rim/lode/pebble/r0-3-3/site-2"] {
        refused(&mut core, other, CommandError::NoSuchMarket(id(other)));
    }
    // At another site is not at the site.
    let to = place(&core, "gen:/rim/lode/pebble/r0-3-3/site-2");
    core.command(Command::Teleport { to }).unwrap();
    refused(&mut core, MARKET, CommandError::NotAtMarket(id(MARKET)));
    // In a building of the site is at the site.
    let to = place(&core, COIL);
    core.command(Command::Teleport { to }).unwrap();
    set_answer(&mut core, None);
    let market = id(MARKET);
    assert_eq!(
        consult(&mut core),
        Ok(vec![Event::NarratorConsulted { market }])
    );
    refused(&mut core, MARKET, CommandError::ConsultOpen(id(MARKET)));
    assert_same_game(&core);
    wait(&mut core, LIMIT);
    set_answer(&mut core, None);
    assert_eq!(consult(&mut core).unwrap().len(), 1);

    // A setting without the texts loads, and has no consult.
    let without = load_setting("tests/fixtures/saves/v1-market/setting.toml");
    refused(&mut game_in(&without), MARKET, CommandError::NoPrompt);
}

/// D7 of issue 33. The transcript has the whole request, so that of the core is the same.
#[test]
fn the_fake_plays_its_transcript_and_refuses_another_request() {
    let shift = ShiftDemand {
        market: id(MARKET),
        percent: 20,
        text: "A crew came in, and every roof needs wire.".to_owned(),
    };
    let ask = |transcript: &str, core: &mut Core| {
        let fake = FakeProvider::from_transcript(transcript).unwrap();
        let calls = fake.calls();
        core.set_provider(Some(Box::new(fake)));
        let events = consult(core).unwrap();
        (events[1..].to_vec(), calls)
    };
    let counts = |calls: &Calls| [calls.submits(), calls.polls()];
    let mut core = game();
    let (events, calls) = ask(TRANSCRIPT, &mut core);
    assert_eq!((events, counts(&calls)), (vec![], [1, 0]));
    let source = ShiftSource::Narrator;
    assert_eq!(core.pump(), [Event::DemandShifted { shift, source }]);
    assert_eq!(core.pump(), []);
    assert_eq!(counts(&calls), [1, 2]);

    // One field of the request is another one.
    let whole: Value = serde_json::from_str(TRANSCRIPT).unwrap();
    for (field, other) in [
        ("consult", json!(2)),
        ("system", json!("")),
        ("prompt", json!("What is new?")),
        ("schema", json!({})),
    ] {
        let mut transcript = whole.clone();
        transcript[0]["request"][field] = other;
        let (events, _) = ask(&transcript.to_string(), &mut game());
        let [Event::DemandShifted { source, .. }] = &events[..] else {
            panic!("{field}: {events:?}");
        };
        let failed = matches!(source, ShiftSource::Fallback(NoAnswer::Failed(_)));
        assert!(failed, "{field}: {source:?}");
    }

    let mut more = whole.clone();
    more[0]["more"] = json!(1);
    for no_transcript in ["", "{}", r#"[{"request": {}}]"#, &more.to_string()] {
        let fake = FakeProvider::from_transcript(no_transcript);
        assert!(fake.is_err(), "{no_transcript}");
    }
}

/// A part without a request records nothing, so it says nothing of what was asked.
#[test]
fn a_part_of_a_transcript_without_a_request_takes_any() {
    let mut core = game();
    let error = |text| json!({"reply": {"error": text}});
    let transcript = json!([error("the first"), error("the second")]).to_string();
    let fake = FakeProvider::from_transcript(&transcript).unwrap_or_else(|error| panic!("{error}"));
    core.set_provider(Some(Box::new(fake)));
    for (reason, is_refused) in [("the first", false), ("the second", false), ("", true)] {
        let events = consult(&mut core).unwrap();
        assert_eq!(events.len(), 1 + usize::from(is_refused), "{reason}");
        let events = core.pump();
        let Some(Event::DemandShifted { source, .. }) = events.first() else {
            assert!(is_refused, "{reason}: {events:?}");
            continue;
        };
        let failed = NoAnswer::Failed(reason.to_owned());
        assert_eq!(*source, ShiftSource::Fallback(failed));
    }
}

/// Point 2 of the ruling on issue 33.
#[test]
fn an_answer_to_a_consult_that_ran_out_is_dropped() {
    let mut core = game();
    let whole: Value = serde_json::from_str(TRANSCRIPT).unwrap();
    let mut second = whole[0].clone();
    second["request"]["consult"] = json!(4);
    second["reply"] = json!({"error": "the second"});
    let transcript = json!([whole[0], second]).to_string();
    let fake = FakeProvider::from_transcript(&transcript).unwrap();
    core.set_provider(Some(Box::new(fake)));
    consult(&mut core).unwrap();
    wait(&mut core, LIMIT);
    consult(&mut core).unwrap();
    let before = [
        ("moved", 0),
        ("consulted", 0),
        ("waited", 0),
        ("fallback", LIMIT),
        ("consulted", LIMIT),
    ];
    assert_eq!(log(core.facts()), before);
    core.step().unwrap();

    // The answer to the first one, though it would be a good one.
    assert_eq!(core.pump(), []);
    assert_eq!(log(core.facts()), before);
    let events = core.pump();
    let [Event::DemandShifted { source, .. }] = &events[..] else {
        panic!("{events:?}");
    };
    let failed = NoAnswer::Failed("the second".to_owned());
    assert_eq!(*source, ShiftSource::Fallback(failed));
    assert_same_game(&core);
}

/// Another provider was not asked, so its answer counts for nothing, and neither does one after a
/// load.
#[test]
fn only_the_provider_that_was_asked_can_answer() {
    struct Unasked;
    impl Provider for Unasked {
        fn submit(&mut self, _: Request) -> Result<(), String> {
            unreachable!("nobody asks")
        }
        fn poll(&mut self) -> Option<Answer> {
            let result = Ok(proposal(5));
            Some(Answer { consult: 1, result })
        }
    }
    let mut core = game();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    let mut loaded = load(&WORLD, &core.save().unwrap());
    for core in [&mut core, &mut loaded] {
        core.set_provider(Some(Box::new(Unasked)));
        assert_eq!(core.pump(), []);
        wait(core, LIMIT);
        assert_eq!(core.pump(), []);
        assert_eq!(log(core.facts())[3..], [("fallback", LIMIT)]);
    }
}

#[test]
fn a_pump_without_an_answer_changes_nothing() {
    let mut core = game();
    let read = |core: &Core| (core.facts().to_vec(), core.time(), core.state_hash());
    for answer in [None, Some(Err("late".to_owned()))] {
        core.step().unwrap();
        let before = read(&core);
        // No consult is open.
        set_answer(&mut core, answer);
        assert_eq!(core.pump(), []);
        assert_eq!(read(&core), before);
    }
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    core.step().unwrap();
    let before = read(&core);
    assert_eq!(core.pump(), []);
    assert_eq!(read(&core), before);
    // With one the live steps come first.
    set_answer(&mut core, Some(Err("gone".to_owned())));
    wait(&mut core, LIMIT);
    consult(&mut core).unwrap();
    core.step().unwrap();
    core.pump();
    let end = core.time().0;
    let facts = log(core.facts());
    assert_eq!(
        facts[facts.len() - 3..],
        [("waited", end - STEP), ("moved", end), ("fallback", end)]
    );
}

/// The events of a wait and of a step are in the order in which they happened.
#[test]
fn a_shift_is_told_before_the_end_of_the_wait() {
    let mut core = game();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    let events = wait(&mut core, HOUR);
    let [
        Event::DemandShifted { shift, source },
        Event::TimePassed { now },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(*source, ShiftSource::Fallback(NoAnswer::Late));
    assert_eq!(*now, GameTime(HOUR));
    let kind = FactKind::Macro(MacroFact::FallbackShift(shift.clone()));
    assert_eq!(*core.facts()[3].kind(), kind);

    // The jump ends in the step that reaches the deadline.
    let mut core = game();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    wait(&mut core, LIMIT - 80 * STEP);
    core.jump();
    for _ in 0..79 {
        assert_eq!(core.step(), Ok(vec![]));
    }
    let events = core.step().unwrap();
    assert!(
        matches!(events[..], [Event::DemandShifted { .. }, Event::Landed]),
        "{events:?}"
    );
}

/// A step that ends on the deadline makes the outcome, and not only one that passes it.
#[test]
fn a_step_that_ends_on_the_deadline_makes_the_outcome() {
    let mut core = game();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    wait(&mut core, LIMIT - STEP);
    core.step().unwrap();
    let facts = log(core.facts());
    assert_eq!(
        facts[facts.len() - 2..],
        [("moved", LIMIT), ("fallback", LIMIT)]
    );
    assert_same_game(&core);
}

#[test]
fn a_deadline_in_a_long_wait_comes_between_the_ticks() {
    for setting in [&*WORLD, &*AT_REST] {
        // Two and a half hours, and the time is over after one and a half.
        let mut core = game_in(setting);
        set_answer(&mut core, None);
        wait_to(&mut core, HOUR + HOUR / 2 - LIMIT);
        let start = core.facts().len();
        consult(&mut core).unwrap();
        assert_same_game(&core);
        wait(&mut core, HOUR + LIMIT);
        let ends = HOUR + HOUR / 2;
        let began = ends - LIMIT;
        // Without a shift the market at rest has no fact of the first hour.
        let expected = [
            ("consulted", began),
            ("waited", began),
            ("fallback", ends),
            ("tick", 2 * HOUR),
        ];
        assert_eq!(log(&core.facts()[start..]), expected);
        assert_same_game(&core);
    }
    let mut core = game();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    wait(&mut core, 2 * HOUR);
    let expected = [
        ("waited", 0),
        ("fallback", LIMIT),
        ("tick", HOUR),
        ("tick", 2 * HOUR),
    ];
    assert_eq!(log(&core.facts()[2..]), expected);
    assert_same_game(&core);
}

/// Point 6 of the ruling on issue 33: a deadline on a whole hour, and one up to 23 units before
/// and after it, crossed by one step, by one wait, and by a step of a loaded game.
#[test]
fn a_deadline_beside_a_whole_hour_comes_in_the_order_of_time() {
    for setting in [&*WORLD, &*AT_REST] {
        for off in [-23, -12, -1, 0, 1, 12, 23] {
            let ends = HOUR.strict_add_signed(off);
            // The last moment before both.
            let before = HOUR.min(ends) - 1;
            let mut core = game_in(setting);
            set_answer(&mut core, None);
            wait_to(&mut core, ends - LIMIT);
            let start = core.facts().len();
            consult(&mut core).unwrap();
            wait_to(&mut core, before - STEP);
            core.step().unwrap();
            assert_eq!(core.time(), GameTime(before));
            assert_eq!(log(core.facts()).last(), Some(&("waited", ends - LIMIT)));
            assert_same_game(&core);

            let mut expected = vec![("fallback", ends)];
            // The market at rest changes in the tick only behind the shift.
            let ticks = setting != &*AT_REST || off < 0;
            if ticks {
                expected.insert(usize::from(off < 0), ("tick", HOUR));
            }
            let mut loaded = load(setting, &core.save().unwrap());
            for core in [&mut loaded, &mut core] {
                let events = core.step().unwrap();
                assert!(
                    matches!(events[..], [Event::DemandShifted { .. }]),
                    "{events:?}"
                );
                let end = before + STEP;
                assert_eq!(core.time(), GameTime(end));
                let all = [
                    &[
                        ("consulted", ends - LIMIT),
                        ("waited", ends - LIMIT),
                        ("moved", end),
                    ],
                    &expected[..],
                ];
                assert_eq!(log(&core.facts()[start..]), all.concat(), "{off}");
                assert_same_game(core);
            }

            // The same by a wait: no move is between.
            let mut core = game_in(setting);
            set_answer(&mut core, None);
            wait_to(&mut core, ends - LIMIT);
            let start = core.facts().len() + 2;
            consult(&mut core).unwrap();
            wait_to(&mut core, before + STEP);
            assert_eq!(log(&core.facts()[start..]), expected, "{off}");
            assert_same_game(&core);
        }
    }
}

/// One step crosses a deadline just before midnight, and midnight. So a fallback of the old day is
/// behind the move of the new one, and the log is not in the order of the days. The clock says
/// which day it is, and the shift of the narrator before that which day it was of.
#[test]
fn a_fallback_of_yesterday_behind_a_move_of_today_moves_no_day() {
    // Nothing is made or used, so no tick has a fact.
    let quiet = world_with(
        "production_per_tick = 150\nconsumption_per_tick = 100",
        "production_per_tick = 0\nconsumption_per_tick = 0",
    );
    for setting in [&*WORLD, &quiet] {
        // Whether the validator took the proposal.
        let ask = |core: &mut Core| {
            set_answer(core, Some(Ok(proposal(7))));
            consult(core).unwrap();
            let events = core.pump();
            let [Event::DemandShifted { source, .. }] = &events[..] else {
                panic!("{events:?}");
            };
            if *source != ShiftSource::Narrator {
                let same_day = NoAnswer::Rejected(Rejection::SameDay);
                assert_eq!(*source, ShiftSource::Fallback(same_day));
            }
            *source == ShiftSource::Narrator
        };
        let ends = DAY - 10;
        let mut core = game_in(setting);
        wait_to(&mut core, ends - LIMIT);
        assert!(ask(&mut core));
        assert!(!ask(&mut core));
        set_answer(&mut core, None);
        consult(&mut core).unwrap();
        wait_to(&mut core, ends - 2);
        let start = core.facts().len();
        core.step().unwrap();
        let mut expected = vec![("moved", ends - 2 + STEP), ("fallback", ends)];
        if setting != &quiet {
            expected.push(("tick", DAY));
        }
        assert_eq!(log(&core.facts()[start..]), expected);
        assert_same_game(&core);

        let mut loaded = load(setting, &core.save().unwrap());
        let mut replayed = Core::replay(setting.clone(), 7, core.facts()).unwrap();
        for core in [&mut core, &mut loaded, &mut replayed] {
            assert!(ask(core), "the first of the new day");
            let taken = core.facts().last().unwrap().clone();
            assert_same_game(core);
            assert!(!ask(core), "the second of the new day");
            assert_same_game(core);

            // Nor in a replay and a load, if the log says that the validator took the second.
            let mut facts = core.facts().to_vec();
            let seq = facts.len() - 1;
            let FactKind::Macro(MacroFact::NarratorShift(accepted)) = taken.kind() else {
                unreachable!("the validator took it");
            };
            facts[seq] = Fact::by_narrator(seq as u64, core.time(), accepted.clone());
            let error = Core::replay(setting.clone(), 7, &facts).err();
            assert_eq!(error, Some(ReplayError::Fact { seq: seq as u64 }));
            let save = String::from_utf8(core.save().unwrap()).unwrap();
            let mut lines: Vec<_> = save.lines().collect();
            let second = lines
                .iter()
                .rfind(|line| line.contains("narrator_shift"))
                .unwrap();
            let second = second.replacen(&taken.seq().to_string(), &seq.to_string(), 1);
            *lines.last_mut().unwrap() = &second;
            let save = lines.join("\n") + "\n";
            let message = Rejection::SameDay.to_string();
            let line = lines.len();
            assert_eq!(
                Core::load(setting.clone(), save.as_bytes()).err(),
                Some(LoadError::Line { line, message })
            );
        }
    }
}

#[test]
fn an_answer_on_a_whole_hour_comes_after_the_tick() {
    for setting in [&*WORLD, &*AT_REST] {
        for by_step in [true, false] {
            for answer in [Ok(proposal(7)), Err("gone".to_owned())] {
                let mut core = game_in(setting);
                wait_to(&mut core, HOUR - LIMIT / 2);
                set_answer(&mut core, Some(answer.clone()));
                consult(&mut core).unwrap();
                let start = core.facts().len() + 1;
                if by_step {
                    wait_to(&mut core, HOUR - STEP);
                    core.step().unwrap();
                } else {
                    wait_to(&mut core, HOUR);
                }
                assert_same_game(&core);
                assert_eq!(core.pump().len(), 1);
                let mut expected = vec![];
                if by_step {
                    expected.push(("moved", HOUR));
                }
                if setting != &*AT_REST {
                    expected.push(("tick", HOUR));
                }
                expected.push((
                    if answer.is_ok() {
                        "narrator"
                    } else {
                        "fallback"
                    },
                    HOUR,
                ));
                assert_eq!(log(&core.facts()[start..]), expected);
                assert_same_game(&core);
            }
        }
    }
}

/// The last moment for an answer, and the first at which it is too late.
#[test]
fn an_answer_at_the_deadline_is_too_late() {
    for (units, expected) in [(LIMIT - 1, "narrator"), (LIMIT, "fallback")] {
        let mut core = game();
        set_answer(&mut core, Some(Ok(proposal(7))));
        consult(&mut core).unwrap();
        wait(&mut core, units);
        core.pump();
        assert_eq!(log(core.facts())[3..], [(expected, units)]);
        assert_same_game(&core);
    }
}

/// No other consult is open. The live step before the answer stays out of the log.
#[test]
fn an_answer_after_the_deadline_changes_nothing() {
    let mut core = game();
    set_answer(&mut core, Some(Ok(proposal(7))));
    consult(&mut core).unwrap();
    wait(&mut core, LIMIT);
    core.step().unwrap();
    let read = |core: &Core| (core.facts().to_vec(), core.time(), core.state_hash());
    let before = read(&core);
    assert_eq!(core.pump(), []);
    assert_eq!(read(&core), before);
}

#[test]
fn an_answer_can_start_with_white_space() {
    let mut core = game();
    set_answer(&mut core, Some(Ok(format!("\n {}", proposal(7)))));
    consult(&mut core).unwrap();
    core.pump();
    assert_eq!(log(core.facts())[2..], [("narrator", 0)]);
}

/// D4 of issue 33: the market and the number of the consult decide the shift, with the seed.
#[test]
fn the_fallback_draws_from_the_consult() {
    let mut core = game();
    let mut found = Vec::new();
    for _ in 0..200 {
        let events = consult(&mut core).unwrap();
        let Event::DemandShifted { shift, .. } = &events[1] else {
            panic!("{events:?}");
        };
        let start = match shift.percent {
            1.. => "They say wire goes faster now, by ",
            0 => "No news of wire.",
            _ => "They say wire goes slower now, by ",
        };
        let amount = shift.percent.unsigned_abs();
        let text = match amount {
            0 => start.to_owned(),
            _ => format!("{start}{amount} percent."),
        };
        assert_eq!(shift.text, text);
        found.push(shift.percent);
    }
    // Each is about 1 in 21, so that one is missing after 200 has a chance of 1 in 800. The seed
    // is fixed.
    found.sort_unstable();
    found.dedup();
    assert_eq!(found, Vec::from_iter(-10..=10));
}

/// In units of the good a small shift can change nothing. What is used is rounded down.
#[test]
fn what_a_market_uses_is_rounded_down() {
    let setting = world_with("consumption_per_tick = 100", "consumption_per_tick = 9");
    for (percent, used) in [(20, 10), (11, 9), (-11, 8), (-20, 7), (0, 9)] {
        let mut core = game_in(&setting);
        set_answer(&mut core, Some(Ok(proposal(percent))));
        consult(&mut core).unwrap();
        core.pump();
        wait(&mut core, HOUR);
        let stock = core.market(&id(MARKET)).unwrap().stock;
        assert_eq!(stock, 5000 + 150 - used, "{percent}");
    }
}

#[test]
fn the_state_hash_has_the_shift() {
    let games = [None, Some(5), Some(6), Some(0)].map(|percent| {
        let mut core = game();
        if let Some(percent) = percent {
            set_answer(&mut core, Some(Ok(proposal(percent))));
            consult(&mut core).unwrap();
            core.pump();
        }
        core.state_hash()
    });
    let different: std::collections::BTreeSet<_> = games.iter().collect();
    assert_eq!(different.len(), games.len());
}

/// ADR 0006, W4 and W6: a game goes on where the packs no longer have what it asked for.
#[test]
fn an_open_consult_ends_in_a_world_without_its_market_or_texts() {
    let mut core = game();
    set_answer(&mut core, Some(Ok(proposal(7))));
    consult(&mut core).unwrap();
    core.pump();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    let save = core.save().unwrap();
    wait(&mut core, LIMIT);
    let percent = percent_of(core.facts().last().unwrap());

    let no_texts = load_setting("tests/fixtures/saves/v1-market/setting.toml");
    let no_market = load_setting("tests/fixtures/saves/v1/setting.toml");
    for setting in [no_texts, no_market] {
        let (mut core, _) = Core::load(setting.clone(), &save).unwrap();
        // The first shift stays in the save.
        let text = String::from_utf8(core.save().unwrap()).unwrap();
        let line =
            format!(r#"{{"entity":{{"id":"{MARKET}","kind":"demand","state":{{"percent":7}}}}}}"#);
        assert!(text.lines().any(|here| here == line), "{text}");
        wait(&mut core, 2 * HOUR);
        let fallback = core
            .facts()
            .iter()
            .rev()
            .find(|fact| percent_of(fact).is_some());
        let fallback = fallback.unwrap();
        assert_eq!(
            (fallback.time(), percent_of(fallback)),
            (ANSWER_TIME, percent)
        );
        let save = core.save().unwrap();
        assert_eq!(load(&setting, &save).save().unwrap(), save);
    }
}

#[test]
fn a_replay_refuses_an_outcome_that_the_game_cannot_have() {
    let mut core = game();
    set_answer(&mut core, Some(Ok(proposal(7))));
    consult(&mut core).unwrap();
    wait(&mut core, 1000);
    core.pump();
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    wait(&mut core, LIMIT);
    let facts = core.facts().to_vec();
    let names = [
        "moved",
        "consulted",
        "waited",
        "narrator",
        "consulted",
        "waited",
        "fallback",
    ];
    assert_eq!(
        log(&facts)
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        names
    );
    let refused = |facts: &[Fact], seq: u64| {
        let error = Core::replay(WORLD.clone(), 7, facts).err();
        assert_eq!(error, Some(ReplayError::Fact { seq }), "{:?}", log(facts));
    };
    assert_eq!(Core::replay(WORLD.clone(), 7, &facts).err(), None);
    let with = |at: usize, fact: Fact| {
        let mut facts = facts[..=at].to_vec();
        facts[at] = fact;
        facts
    };
    let FactKind::Macro(MacroFact::NarratorShift(accepted)) = facts[3].kind() else {
        unreachable!("the fact of the narrator");
    };
    let narrator = |seq, time| Fact::by_narrator(seq, GameTime(time), accepted.clone());
    let fallback = |seq, time, change: fn(&mut ShiftDemand)| {
        let FactKind::Macro(MacroFact::FallbackShift(shift)) = facts[6].kind() else {
            unreachable!("the fact of the fallback");
        };
        let mut shift = shift.clone();
        change(&mut shift);
        let kind = MacroFact::FallbackShift(shift);
        Fact::by_rule(seq, GameTime(time), "narrator-fallback", kind)
    };

    // Another time than that of the clock, and another number.
    for (seq, time) in [(3, 0), (3, 999), (3, 1001), (2, 1000), (4, 1000)] {
        refused(&with(3, narrator(seq, time)), 3);
    }
    // With no consult, after one that is over, and a second one on the same day.
    refused(&with(1, narrator(1, 0)), 1);
    refused(&with(4, narrator(4, 1000)), 4);
    refused(&with(5, narrator(5, 1000)), 5);
    // As a fact of a rule.
    let by_rule = Fact::by_rule(
        3,
        GameTime(1000),
        "narrator-fallback",
        MacroFact::NarratorShift(accepted.clone()),
    );
    refused(&with(3, by_rule), 3);

    // The narrator at the deadline, no outcome there, and another one than the rule makes.
    refused(&with(6, narrator(6, 1000 + LIMIT)), 6);
    refused(&facts[..6], 6);
    assert_eq!(with(6, fallback(6, 1000 + LIMIT, |_| {})), facts);
    for change in [
        (|shift| shift.percent += 1) as fn(&mut ShiftDemand),
        |shift| shift.text.push('.'),
        |shift| shift.market = id(LAMP),
    ] {
        refused(&with(6, fallback(6, 1000 + LIMIT, change)), 6);
        // The same before the deadline.
        refused(&with(3, fallback(3, 1000, change)), 3);
    }
    refused(&with(6, fallback(6, LIMIT, |_| {})), 6);

    // The player has to be at the market, and one consult is open at a time.
    let consulted = |seq| {
        Fact::by_player(
            seq,
            GameTime(0),
            PlayerFact::Consulted { market: id(MARKET) },
        )
    };
    refused(&[consulted(0)], 0);
    refused(&[facts[0].clone(), consulted(1), consulted(2)], 2);
}

/// A save of the world with a log of these facts, each with its time, its cause and its kind.
fn save_of(time: u64, facts: &[(u64, Value, Value)]) -> String {
    let empty = Core::new_game(WORLD.clone(), 7).unwrap().save().unwrap();
    let empty = String::from_utf8(empty).unwrap();
    let mut save = empty.replacen(r#""time":0"#, &format!(r#""time":{time}"#), 1);
    for (seq, (time, cause, kind)) in facts.iter().enumerate() {
        let line =
            format!(r#"{{"fact":{{"seq":{seq},"time":{time},"cause":{cause},"kind":{kind}}}}}"#);
        save += &(line + "\n");
    }
    save
}

/// The header and the player are before the first fact.
const FIRST: usize = 3;

/// The fact that the load refuses, by its place in the log. `None` if all can follow each other:
/// then only the lines of the entities can be wrong, which are those of a new game.
fn refused(facts: &[(u64, Value, Value)]) -> Option<usize> {
    let mut time = 0;
    for (_, _, kind) in facts {
        time += kind["waited"]["duration"].as_u64().unwrap_or(0);
    }
    match Core::load(WORLD.clone(), save_of(time, facts).as_bytes()) {
        Ok(_) => None,
        Err(LoadError::Line { line, .. }) => Some(line - FIRST),
        Err(LoadError::Facts {
            what: "demand" | "markets" | "place of the player",
        }) => None,
        Err(error) => panic!("{error}"),
    }
}

/// Point 6 of the ruling on issue 33: what a load checks of a consult, from the log alone.
#[test]
fn a_consult_or_an_outcome_that_cannot_be_there_is_named() {
    type Line = (u64, Value, Value);
    let consulted = |time| -> Line {
        (
            time,
            json!("player"),
            json!({"consulted": {"market": MARKET}}),
        )
    };
    let waited = |time, units: u64| -> Line {
        (
            time,
            json!("player"),
            json!({"waited": {"duration": units}}),
        )
    };
    let moved = |time| -> Line {
        let to = json!({"body": "auth:/rim/lode/pebble", "coordinates": [0.0, 0.0, 1500.0]});
        (time, json!("player"), json!({"moved": {"to": to}}))
    };
    let shift = |market: &str, percent: i32, text: &str| json!({"market": market, "percent": percent, "text": text});
    let of_narrator = |time, shift: Value| -> Line {
        (time, json!("narrator"), json!({"narrator_shift": shift}))
    };
    let of_fallback = |time, shift: Value| -> Line {
        (
            time,
            json!({"rule": "narrator-fallback"}),
            json!({"fallback_shift": shift}),
        )
    };
    let narrator = |time| of_narrator(time, shift(MARKET, 5, "x"));
    let fallback = |time| of_fallback(time, shift(MARKET, 5, "x"));
    let tick = |hour: u64, stock: u32| -> Line {
        let market = json!({"id": MARKET, "stock": stock, "price": 1});
        (
            hour * HOUR,
            json!({"rule": "market"}),
            json!({"markets": [market]}),
        )
    };
    let good = |facts: &[Line]| assert_eq!(refused(facts), None, "{facts:?}");
    // The last of them is refused, and those before it are not.
    let wrong = |facts: &[Line]| assert_eq!(refused(facts), Some(facts.len() - 1), "{facts:?}");

    // An outcome needs an open consult, and a consult that none is open.
    for outcome in [narrator(0), fallback(0)] {
        good(&[consulted(0), outcome.clone(), consulted(0)]);
        wrong(std::slice::from_ref(&outcome));
        wrong(&[consulted(0), outcome.clone(), outcome]);
    }
    wrong(&[consulted(0), consulted(0)]);
    // What it holds.
    let other = "auth:/rim/lode/pebble/r0-3-3/site-2/market";
    let long = "x".repeat(281);
    for (percent, text) in [(20, "x"), (-20, &long[..280])] {
        good(&[consulted(0), of_narrator(0, shift(MARKET, percent, text))]);
    }
    for (percent, text) in [(10, "x"), (-10, &long[..280])] {
        good(&[consulted(0), of_fallback(0, shift(MARKET, percent, text))]);
    }
    for bad in [
        shift(other, 5, "x"),
        shift(MARKET, 21, "x"),
        shift(MARKET, -21, "x"),
        shift(MARKET, 5, ""),
        shift(MARKET, 5, &long),
        shift(MARKET, 5, "a\u{7f}"),
    ] {
        wrong(&[consulted(0), of_narrator(0, bad.clone())]);
        wrong(&[consulted(0), of_fallback(0, bad)]);
    }
    for percent in [11, -11] {
        wrong(&[consulted(0), of_fallback(0, shift(MARKET, percent, "x"))]);
    }
    // Rule 4 of D3 in ADR 0011: the first and the last of each group of characters, and those
    // beside a group.
    let between = |c: char| format!("a{c}b");
    let refused = [
        '\u{61c}',
        '\u{200b}',
        '\u{200e}',
        '\u{200f}',
        '\u{2028}',
        '\u{202e}',
        '\u{2060}',
        '\u{206f}',
        '\u{feff}',
        '\u{e0000}',
        '\u{e007f}',
    ];
    let taken = [
        '\u{200c}', '\u{200d}', '\u{2027}', '\u{202f}', '\u{205f}', '\u{2070}',
    ];
    let nothing = [" ", "...", "\u{200d}"].map(str::to_owned);
    for text in refused.map(between).into_iter().chain(nothing) {
        let bad = shift(MARKET, 5, &text);
        wrong(&[consulted(0), of_narrator(0, bad.clone())]);
        wrong(&[consulted(0), of_fallback(0, bad)]);
    }
    for text in taken.map(between).into_iter().chain(["7".to_owned()]) {
        let fine = shift(MARKET, 5, &text);
        good(&[consulted(0), of_narrator(0, fine.clone())]);
        good(&[consulted(0), of_fallback(0, fine)]);
    }
    // One shift of the narrator on a standard day, and any number of the fallback.
    let day = |time| {
        let second = [waited(0, time), consulted(time)];
        [&[consulted(0), narrator(0)], &second[..]].concat()
    };
    wrong(&[&day(DAY - 1)[..], &[narrator(DAY - 1)]].concat());
    good(&[&day(DAY)[..], &[narrator(DAY)]].concat());
    good(&[&day(DAY - 1)[..], &[fallback(DAY - 1)]].concat());
    good(&[consulted(0), fallback(0), consulted(0), narrator(0)]);
    // The next standard day can start a moment after the shift of this one.
    let eve = DAY - 10;
    good(&[
        waited(0, eve),
        consulted(eve),
        narrator(eve),
        waited(eve, 10),
        consulted(DAY),
        narrator(DAY),
    ]);
    // The cause and the kind go together.
    for (cause, kind) in [
        (json!("player"), narrator(0).2),
        (json!("player"), fallback(0).2),
        (json!("narrator"), fallback(0).2),
        (json!("narrator"), consulted(0).2),
        (json!({"rule": "narrator-fallback"}), narrator(0).2),
        (json!({"rule": "market"}), fallback(0).2),
    ] {
        wrong(&[consulted(0), (0, cause, kind)]);
    }

    // Before the deadline an outcome has the time of the clock.
    for outcome in [&narrator as &dyn Fn(u64) -> Line, &fallback] {
        good(&[consulted(0), waited(0, 10), outcome(10)]);
        good(&[consulted(0), waited(0, 10), moved(10), outcome(10)]);
        good(&[consulted(0), waited(0, LIMIT - 1), outcome(LIMIT - 1)]);
        for time in [0, 9, 11, LIMIT] {
            wrong(&[consulted(0), waited(0, 10), outcome(time)]);
        }
    }
    // At the deadline it is the fallback, wherever the wait ends.
    for units in [LIMIT, LIMIT + 1, HOUR - 1] {
        good(&[consulted(0), waited(0, units), fallback(LIMIT)]);
        good(&[
            consulted(0),
            waited(0, units),
            moved(units),
            fallback(LIMIT),
        ]);
        for time in [LIMIT - 1, LIMIT + 1, 0] {
            wrong(&[consulted(0), waited(0, units), fallback(time)]);
        }
        wrong(&[consulted(0), waited(0, units), narrator(LIMIT)]);
        wrong(&[consulted(0), waited(0, units), narrator(units)]);
    }

    // A deadline that the clock has passed has its outcome: nothing else of the player and no
    // later tick comes before it, and the log does not end.
    let passed = [consulted(0), waited(0, HOUR)];
    for other in [consulted(HOUR), tick(1, 1)] {
        wrong(&[&passed[..], std::slice::from_ref(&other)].concat());
        wrong(&[&passed[..], &[moved(HOUR), other]].concat());
    }
    let between = [&passed[..], &[moved(HOUR), waited(HOUR, 5)]].concat();
    wrong(&between);
    let reached = [consulted(0), waited(0, LIMIT)];
    for (time, open) in [
        (HOUR, &passed[..]),
        (HOUR, &[&passed[..], &[moved(HOUR)]].concat()),
        (LIMIT, &reached),
    ] {
        let what = "outcome of the last consult";
        let error = Core::load(WORLD.clone(), save_of(time, open).as_bytes()).err();
        assert_eq!(error, Some(LoadError::Facts { what }));
    }
    // It does not end the claim of the wait on its hours, which come after it.
    let wait = [consulted(0), waited(0, 2 * HOUR), fallback(LIMIT)];
    good(&[&wait[..], &[tick(1, 1), tick(2, 2)]].concat());
    wrong(&[&wait[..], &[tick(0, 1)]].concat());
    good(&[
        consulted(0),
        waited(0, HOUR),
        moved(HOUR),
        fallback(LIMIT),
        tick(1, 1),
    ]);
    // A move after it does.
    wrong(&[&wait[..], &[moved(2 * HOUR), tick(1, 1)]].concat());
    // So does a consult.
    wrong(&[waited(0, HOUR), consulted(HOUR), tick(1, 1)]);
    // Behind a move the ticks are those of the last hour, also after the outcome.
    let behind = [
        consulted(0),
        waited(0, 2 * HOUR),
        moved(2 * HOUR),
        fallback(LIMIT),
    ];
    wrong(&[&behind[..], &[tick(1, 1)]].concat());
    good(&[&behind[..], &[tick(2, 1)]].concat());

    // At the same time the tick is first.
    let start = HOUR - LIMIT;
    let on_the_hour = [waited(0, start), consulted(start), waited(start, LIMIT)];
    good(&[&on_the_hour[..], &[tick(1, 1), fallback(HOUR)]].concat());
    wrong(&[&on_the_hour[..], &[fallback(HOUR), tick(1, 1)]].concat());
    // An answer on a whole hour comes after its tick too.
    let on_the_hour = [
        waited(0, start + 1),
        consulted(start + 1),
        waited(start + 1, LIMIT - 1),
    ];
    good(&[&on_the_hour[..], &[tick(1, 1), narrator(HOUR)]].concat());
    wrong(&[&on_the_hour[..], &[narrator(HOUR), tick(1, 1)]].concat());

    // A market is under a site, so it has not the ID of the player: the save after the outcome
    // would have two lines with that ID.
    wrong(&[(
        0,
        json!("player"),
        json!({"consulted": {"market": "auth:/rim/player"}}),
    )]);
}

/// ADR 0006, D13: the entity line is what the facts lead to.
#[test]
fn a_shift_that_the_facts_do_not_lead_to_does_not_load() {
    let mut core = game();
    set_answer(&mut core, Some(Ok(proposal(7))));
    consult(&mut core).unwrap();
    core.pump();
    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let line =
        format!(r#"{{"entity":{{"id":"{MARKET}","kind":"demand","state":{{"percent":7}}}}}}"#)
            + "\n";
    assert!(save.contains(&line), "{save}");
    let error = |save: String| Core::load(WORLD.clone(), save.as_bytes()).err();
    assert_eq!(error(save.clone()), None);
    let demand = Some(LoadError::Facts { what: "demand" });
    for other in [
        String::new(),
        line.replace('7', "8"),
        line.replace("/market", "/market-2"),
    ] {
        assert_eq!(error(save.replace(&line, &other)), demand, "{other}");
    }
    for (from, to, message) in [
        (
            r#""state":{"#,
            r#""state":{"more":1,"#,
            "unknown field `more`",
        ),
        ("7", "7.5", "invalid type"),
        ("7", "9999999999", "invalid value"),
    ] {
        let Some(LoadError::Line {
            line: 2,
            message: said,
        }) = error(save.replace(&line, &line.replace(from, to)))
        else {
            panic!("{to}");
        };
        assert!(said.contains(message), "{said}");
    }
}

/// Point 1 of the ruling on issue 33: the packs changed, and an item that the player took is now
/// where the market was. So a shift, an item and a market have one ID.
#[test]
fn three_lines_can_have_one_id_in_one_order() {
    let mut core = game();
    set_answer(&mut core, Some(Ok(proposal(7))));
    consult(&mut core).unwrap();
    core.pump();
    wait(&mut core, HOUR);
    let (start, rest) = RECORDS.split_once("[[market]]").unwrap();
    let (_, end) = rest.split_once("max_price = 5000").unwrap();
    let item = format!("[[item]]\nid = \"{MARKET}\"\nkind = \"wire\"\nposition = [0.0, 0.0]\n");
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-narrator/setting.toml");
    let records = format!("{start}{item}{end}");
    let setting = Setting::load_with_text(&path, "news", "records/news.toml", &records).unwrap();
    let (mut core, _) = Core::load(setting.clone(), &core.save().unwrap()).unwrap();
    let to = place(&core, MARKET);
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::Take { item: id(MARKET) }).unwrap();

    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let kinds = |save: &str| -> Vec<String> {
        let lines = save
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let of_market = lines.filter(|line| line["entity"]["id"] == MARKET);
        of_market
            .map(|line| line["entity"]["kind"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(kinds(&save), ["demand", "item", "market"]);
    assert_eq!(
        load(&setting, save.as_bytes()).save().unwrap(),
        save.as_bytes()
    );

    // In this order only, and no kind twice.
    let lines: Vec<_> = save.lines().collect();
    assert!(lines[4].contains("player"), "{}", lines[4]);
    let with = |order: &[usize]| {
        let entities = order.iter().map(|k| lines[*k]);
        let lines = [lines[0]]
            .into_iter()
            .chain(entities)
            .chain(lines[4..].iter().copied());
        lines.map(|line| format!("{line}\n")).collect::<String>()
    };
    for (order, line) in [
        (&[1, 3, 2][..], 4),
        (&[2, 1, 3], 3),
        (&[2, 3, 1], 4),
        (&[3, 1, 2], 3),
        (&[3, 2, 1], 3),
        (&[1, 1, 2, 3], 3),
        (&[1, 2, 2, 3], 4),
        (&[1, 2, 3, 3], 5),
    ] {
        let error = Core::load(setting.clone(), with(order).as_bytes()).err();
        let message = "the entities are not in the order of their IDs".to_owned();
        assert_eq!(error, Some(LoadError::Line { line, message }), "{order:?}");
    }
    // Any two of them. Without the third the facts lead to something else.
    for (order, what) in [([1, 2], "markets"), ([2, 3], "demand")] {
        let error = Core::load(setting.clone(), with(&order).as_bytes()).err();
        assert_eq!(error, Some(LoadError::Facts { what }), "{order:?}");
    }
    // The take asks for the line of the item, which is behind the two.
    let error = Core::load(setting.clone(), with(&[1, 3]).as_bytes()).err();
    let Some(LoadError::Line { message, .. }) = error else {
        panic!("{error:?}");
    };
    assert_eq!(message, format!("no item has the ID {MARKET}"));
    // None of them with the ID of the player.
    for line in [1, 3] {
        let of_player = lines[line].replace(MARKET, "auth:/rim/player");
        let entities = [lines[0], &of_player, lines[4]].map(|line| format!("{line}\n"));
        let error = Core::load(setting.clone(), entities.concat().as_bytes()).err();
        let message = "the entities are not in the order of their IDs".to_owned();
        assert_eq!(error, Some(LoadError::Line { line: 3, message }));
    }
}

/// The texts can hold anything of an answer.
#[test]
fn a_reason_says_what_is_wrong() {
    let long = "x".repeat(100_000);
    for (reason, says) in [
        (NoAnswer::NoProvider, "no provider"),
        (
            NoAnswer::Failed(format!("a\u{1b}{long}")),
            r"the provider failed: a\u{1b}xx",
        ),
        (NoAnswer::Late, "did not answer in time"),
        (
            NoAnswer::Rejected(Rejection::NoProposal(format!("b\n{long}"))),
            r"no proposal: b\nxx",
        ),
        (NoAnswer::Rejected(Rejection::OtherMarket(id(LAMP))), LAMP),
        (
            NoAnswer::Rejected(Rejection::Percent(21)),
            "from -20 to 20 percent, not 21",
        ),
        (
            NoAnswer::Rejected(Rejection::Text),
            "a text has 1 to 280 characters with a letter or a digit among them, and no control \
             character, and none of U+061C, U+200B, U+200E, U+200F, U+2028 to U+202E, U+2060 to \
             U+206F, U+FEFF and U+E0000 to U+E007F",
        ),
        (
            NoAnswer::Rejected(Rejection::SameDay),
            "on this standard day",
        ),
    ] {
        let text = reason.to_string();
        assert!(text.contains(says), "{text}");
        assert!(text.len() < 1_100 && !text.contains(char::is_control));
    }
    for (error, says) in [
        (
            CommandError::NoSuchMarket(id(LAMP)),
            "no market has the ID auth:/rim",
        ),
        (
            CommandError::NotAtMarket(id(MARKET)),
            "not at the site of auth:/rim",
        ),
        (CommandError::NoPrompt, "texts for the narrator"),
        (
            CommandError::ConsultOpen(id(MARKET)),
            "waits for news at auth:/rim",
        ),
    ] {
        assert!(error.to_string().contains(says), "{error}");
    }
}

/// The message of a provider and the reason of a rejection can quote anything.
#[test]
fn a_reason_cannot_turn_break_or_hide_its_line() {
    // U+200C and U+200D are not in rule 4 of D3 in ADR 0011, so they are shown as they are.
    let text = "a\u{202e}b\u{2028}c\u{200b}\u{200c}\u{200d}".to_owned();
    let shown = concat!(r"a\u{202e}b\u{2028}c\u{200b}", "\u{200c}\u{200d}");
    for (reason, says) in [
        (NoAnswer::Failed(text.clone()), "the provider failed"),
        (
            NoAnswer::Rejected(Rejection::NoProposal(text)),
            "no proposal",
        ),
    ] {
        assert_eq!(reason.to_string(), format!("{says}: {shown}"));
    }
}

/// The `Display` of a reason escapes, and its fields do not.
#[test]
fn the_reason_of_an_event_holds_the_text_as_it_came() {
    for (answer, held) in [
        (Err("a\u{202e}".to_owned()), "a\u{202e}"),
        // The reason of a rejection quotes the name of a field that is not known.
        (Ok("{\"a\u{202e}\": 1}".to_owned()), "`a\u{202e}`"),
    ] {
        let mut core = game();
        set_answer(&mut core, Some(answer));
        consult(&mut core).unwrap();
        let events = core.pump();
        let [Event::DemandShifted { source, .. }] = &events[..] else {
            panic!("{events:?}");
        };
        let ShiftSource::Fallback(
            NoAnswer::Failed(text) | NoAnswer::Rejected(Rejection::NoProposal(text)),
        ) = source
        else {
            panic!("{source:?}");
        };
        assert!(text.contains(held), "{text:?}");
    }
}

/// The demo's own market and texts. A10 plays elsewhere.
#[test]
fn the_player_of_the_demo_can_ask_for_news() {
    let setting = load_setting("../../settings/demo/setting.toml");
    let (market, _) = setting.records(RecordType::Market).next().unwrap();
    let market = id(market);
    let mut core = Core::new_game(setting, 7).unwrap();
    struct Reads(std::sync::mpsc::Sender<Request>);
    impl Provider for Reads {
        fn submit(&mut self, request: Request) -> Result<(), String> {
            self.0.send(request).map_err(|error| error.to_string())
        }
        fn poll(&mut self) -> Option<Answer> {
            None
        }
    }
    let (send, requests) = std::sync::mpsc::channel();
    core.set_provider(Some(Box::new(Reads(send))));
    let command = Command::ConsultNarrator {
        market: market.clone(),
    };
    core.command(command).unwrap();
    let request = requests.try_recv().unwrap();
    let here = core.market(&market).unwrap();
    for part in [
        market.as_str(),
        &here.good,
        &here.stock.to_string(),
        &here.price.to_string(),
    ] {
        assert!(
            request.prompt.contains(part),
            "{part} is not in {}",
            request.prompt
        );
    }
    for text in [&request.system, &request.prompt] {
        assert!(!text.is_empty() && !text.contains(['{', '}']), "{text}");
    }
    let events = wait(&mut core, LIMIT);
    assert!(
        matches!(events[0], Event::DemandShifted { .. }),
        "{events:?}"
    );
}

#[derive(Clone, Debug)]
enum Act {
    Steps(u64),
    Wait(u64),
    /// To this many units from the next whole hour, or from the deadline of the open consult.
    WaitTo {
        hour: bool,
        off: i64,
    },
    /// With what the provider has for it.
    Consult(Option<Result<i32, ()>>),
    Pump,
    Item,
    Save,
}

fn any_act() -> impl Strategy<Value = Act> {
    let answer = prop_oneof![
        Just(None),
        Just(Some(Err(()))),
        (-25..=25i32).prop_map(|p| Some(Ok(p)))
    ];
    prop_oneof![
        3 => (1..4u64).prop_map(Act::Steps),
        2 => (0..3 * HOUR).prop_map(Act::Wait),
        1 => (0..2 * DAY).prop_map(Act::Wait),
        4 => (any::<bool>(), -25..25i64).prop_map(|(hour, off)| Act::WaitTo { hour, off }),
        4 => answer.prop_map(Act::Consult),
        2 => Just(Act::Pump),
        1 => Just(Act::Item),
        1 => Just(Act::Save),
    ]
}

proptest! {
    /// R6 of issue 33, and "Replay" and "Invariants" of `docs/verification.md`.
    #[test]
    fn any_session_with_a_narrator_replays_and_loads(rest: bool, acts in prop::collection::vec(any_act(), 1..14)) {
        let setting = if rest { &*AT_REST } else { &*WORLD };
        let mut core = game_in(setting);
        // When the time of the open consult is over.
        let mut ends = None;
        for act in acts {
            let now = core.time().0;
            let wait = match act {
                Act::Steps(steps) => {
                    for _ in 0..steps {
                        core.step().unwrap();
                    }
                    None
                }
                Act::Wait(units) => Some(units),
                Act::WaitTo { hour, off } => {
                    let to = if hour { Some((now / HOUR + 1) * HOUR) } else { ends };
                    to.and_then(|to: u64| to.strict_add_signed(off).checked_sub(now))
                }
                Act::Consult(answer) => {
                    let open = ends.is_some();
                    if !open {
                        let answer = answer.map(|answer| match answer {
                            Ok(percent) => Ok(proposal(percent)),
                            Err(()) => Err("gone".to_owned()),
                        });
                        set_answer(&mut core, answer);
                    }
                    let done = consult(&mut core);
                    prop_assert_eq!(done.is_err(), open);
                    ends = ends.or(Some(now + LIMIT));
                    None
                }
                Act::Pump => {
                    if !core.pump().is_empty() {
                        prop_assert!(ends.take().is_some_and(|ends| core.time().0 < ends));
                    }
                    None
                }
                Act::Item => {
                    let item = id(LAMP);
                    let taken = core.player().carried.contains(&item);
                    let command = if taken { Command::Drop { item } } else { Command::Take { item } };
                    core.command(command).unwrap();
                    None
                }
                Act::Save => {
                    let save = core.save().unwrap();
                    core = load(setting, &save);
                    prop_assert_eq!(core.save().unwrap(), save);
                    None
                }
            };
            if let Some(units) = wait {
                // Two waits are one as long.
                let save = core.save().unwrap();
                let [mut one, mut two] = [(); 2].map(|()| load(setting, &save));
                one.command(Command::Wait { duration: GameTime(units) }).unwrap();
                for units in [units / 3, units - units / 3] {
                    two.command(Command::Wait { duration: GameTime(units) }).unwrap();
                }
                prop_assert_eq!(one.state_hash(), two.state_hash());
                let macros = |core: &Core| -> Vec<(GameTime, Cause, FactKind)> {
                    let facts = core.facts().iter();
                    let facts = facts.filter(|fact| *fact.cause() != Cause::Player);
                    facts.map(|fact| (fact.time(), fact.cause().clone(), fact.kind().clone())).collect()
                };
                prop_assert_eq!(macros(&one), macros(&two));
                core.command(Command::Wait { duration: GameTime(units) }).unwrap();
                prop_assert_eq!(core.state_hash(), one.state_hash());
            }
            if ends.is_some_and(|ends| ends <= core.time().0) {
                let last = core.facts().iter().rev().find(|fact| percent_of(fact).is_some());
                prop_assert_eq!(last.map(|fact| fact.time().0), ends);
                ends = None;
            }
        }
        let open = log(core.facts()).iter().rev().find_map(|(name, _)| match *name {
            "consulted" => Some(true),
            "narrator" | "fallback" => Some(false),
            _ => None,
        });
        prop_assert_eq!(open.unwrap_or(false), ends.is_some());
        assert_same_game(&core);
    }
}

/// A2 of issue 292. A jump runs what falls due in it, as a wait does, but no consult can be open
/// when one starts: a consult is refused aboard, and the take-off before it takes longer than the
/// time for an answer. So the outcome is in the log before the `jumped` fact.
#[test]
fn a_consult_before_a_flight_has_its_outcome_before_the_jump_and_none_starts_aboard() {
    let setting = load_setting("tests/fixtures/saves/v1-jump/setting.toml");
    let mut core = game_in(&setting);
    set_answer(&mut core, None);
    consult(&mut core).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    assert_eq!(consult(&mut core), Err(CommandError::Aboard));
    let body = id("auth:/rim/lode/pebble-2");
    core.command(Command::JumpTo { body }).unwrap();

    let names: Vec<_> = log(core.facts())
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let at = |wanted| names.iter().position(|name| *name == wanted).unwrap();
    assert!(at("consulted") < at("fallback"), "{names:?}");
    assert!(at("fallback") < at("jumped"), "{names:?}");
    let replayed = Core::replay(setting.clone(), 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
    let loaded = load(&setting, &core.save().unwrap());
    assert_eq!(loaded.state_hash(), core.state_hash());
}
