//! What the use of an anomaly does (`docs/adr/0012-realms-and-anomalies.md`). The acceptance test of
//! A11 has the two realms and the save, and `packs.rs` has what the loader refuses.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event},
    fact::{ChangedMarket, Fact, FactKind, MacroFact, PlayerFact, Position},
    narrator::{ANSWER_TIME, FakeProvider, NoAnswer, ShiftSource},
    path_id::PathId,
    setting::Setting,
    sky,
};

const HOUR: u64 = GameTime::HOUR.0;
const STEP: u64 = 24;

const INNER: &str = "auth:/inner/lode/pebble/r0-3-3/anomaly";
const OUTER: &str = "auth:/outer/vein/flint/r3-2-1/anomaly";
const INNER_CAMP: &str = "auth:/inner/lode/pebble/r0-1-1/camp";
const OUTER_CAMP: &str = "auth:/outer/vein/flint/r3-4-4/camp";
const LAMP: &str = "auth:/inner/lode/pebble/r0-1-1/camp/lamp";
const RECORDS: &str = include_str!("fixtures/realms/pack/records/world.toml");

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

/// The two realms with these records.
fn world(records: &str) -> Setting {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/realms/setting.toml");
    let setting = Setting::load_with_text(&path, "realms", "records/world.toml", records);
    setting.unwrap_or_else(|error| panic!("{error}"))
}

fn place(core: &Core, entity: &str) -> Position {
    core.entity(&id(entity)).unwrap().unwrap().position
}

fn teleport(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn wait(core: &mut Core, units: u64) -> Vec<Event> {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap()
}

/// A new game with the player at the anomaly of the first realm.
fn game_at_the_anomaly(setting: Setting) -> Core {
    let mut core = Core::new_game(setting, 7).unwrap();
    let there = place(&core, INNER);
    teleport(&mut core, &there);
    core
}

/// What `UseAnomaly` gives when it takes the player to this anomaly.
fn moved_to(core: &Core, anomaly: &str) -> Result<Vec<Event>, CommandError> {
    let to = place(core, anomaly);
    Ok(vec![Event::PlayerMoved { to }])
}

/// The position this much higher.
fn above(position: &Position, metres: f64) -> Position {
    let height = length(position.coordinates);
    let coordinates = position.coordinates.map(|x| x * (1.0 + metres / height));
    let body = position.body.clone();
    Position { body, coordinates }
}

fn length([x, y, z]: [f64; 3]) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

fn distance(a: &Position, b: &Position) -> f64 {
    length([0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]))
}

/// The facts of the player in the log, which has no others.
fn of_player(core: &Core) -> Vec<(u64, PlayerFact)> {
    let facts = core.facts().iter().map(|fact| {
        let FactKind::Player(kind) = fact.kind() else {
            panic!("{fact:?}");
        };
        (fact.time().0, kind.clone())
    });
    facts.collect()
}

fn waited(units: u64) -> PlayerFact {
    let duration = GameTime(units);
    PlayerFact::Waited { duration }
}

/// A replay of the log and a load of the save give this game.
fn assert_comes_back(core: &Core) {
    let replayed = Core::replay(core.setting().clone(), 7, core.facts());
    let replayed = replayed.unwrap_or_else(|error| panic!("{error}"));
    let loaded = Core::load(core.setting().clone(), &core.save().unwrap());
    let (loaded, report) = loaded.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(report.differences, []);
    for other in [replayed, loaded] {
        assert_eq!(other.state_hash(), core.state_hash());
        assert_eq!(other.player(), core.player());
        assert_eq!(other.facts(), core.facts());
    }
}

/// D3 of issue 34, and point 3 of the comment there of 2026-12-24, 19:43.
#[test]
fn an_anomaly_takes_the_player_to_the_one_that_it_leads_to() {
    let mut core = game_at_the_anomaly(world(RECORDS));
    wait(&mut core, 100);
    let player = core.player().id.clone();
    let there = place(&core, OUTER);
    let expected = moved_to(&core, OUTER);
    assert_eq!(core.command(Command::UseAnomaly), expected);
    assert_eq!(core.player().position, there);
    let ground = core.ground(&there).unwrap().unwrap();
    assert!(distance(&there, &ground) < 1e-6, "{ground:?}");
    // The same player, at the same time.
    assert_eq!(core.player().id, player);
    assert_eq!(core.time(), GameTime(100));
    // One move, which takes the place of the one before it.
    let log = [
        (0, waited(100)),
        (100, PlayerFact::Moved { to: there.clone() }),
    ];
    assert_eq!(of_player(&core), log);
    assert_comes_back(&core);

    let expected = moved_to(&core, INNER);
    assert_eq!(core.command(Command::UseAnomaly), expected);
    assert_comes_back(&core);
}

/// R5 of issue 34.
#[test]
fn away_from_an_anomaly_nothing_changes() {
    let mut core = game_at_the_anomaly(world(RECORDS));
    wait(&mut core, 1);
    let anomaly = place(&core, INNER);
    // Three metres to the side.
    let [x, y, z] = anomaly.coordinates;
    let beside = Position {
        coordinates: [x, y + 3.0 * z / z.hypot(y), z - 3.0 * y / z.hypot(y)],
        ..anomaly.clone()
    };
    assert!((distance(&anomaly, &beside) - 3.0).abs() < 1e-6);
    let on_the_other_body = Position {
        body: place(&core, OUTER).body,
        ..anomaly.clone()
    };
    for to in [
        above(&anomaly, 5.001),
        above(&anomaly, -5.001),
        above(&beside, 4.1),
        on_the_other_body,
        place(&core, INNER_CAMP),
    ] {
        teleport(&mut core, &to);
        let before = (core.state_hash(), core.facts().to_vec(), core.time());
        let error = core.command(Command::UseAnomaly);
        assert_eq!(error, Err(CommandError::NoAnomaly), "{to:?}");
        let after = (core.state_hash(), core.facts().to_vec(), core.time());
        assert_eq!(after, before);
        assert_eq!(core.player().position, to);
    }
    let error = CommandError::NoAnomaly.to_string();
    assert_eq!(error, "no anomaly is within 5 m");

    // It is a straight line, up and down too.
    for to in [
        above(&anomaly, 4.999),
        above(&anomaly, -4.999),
        above(&beside, 3.9),
    ] {
        teleport(&mut core, &to);
        let expected = moved_to(&core, OUTER);
        assert_eq!(core.command(Command::UseAnomaly), expected, "{to:?}");
    }
}

#[test]
fn a_falling_player_comes_out_at_rest() {
    let mut core = game_at_the_anomaly(world(RECORDS));
    let start = above(&core.player().position, 4.9);
    teleport(&mut core, &start);
    let steps = 20;
    for _ in 0..steps {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert!(distance(&core.player().position, &start) > 0.1);
    let there = place(&core, OUTER);
    core.command(Command::UseAnomaly).unwrap();
    // The live steps come first, as for every command.
    let fallen = steps * STEP;
    let moved = PlayerFact::Moved { to: there.clone() };
    assert_eq!(of_player(&core), [(0, waited(fallen)), (fallen, moved)]);
    // Whoever still fell would land.
    assert_eq!(core.step(), Ok(vec![]));
    assert_eq!(core.player().position, there);
}

#[test]
fn of_several_anomalies_the_first_by_id_is_used() {
    let more = "
[[site]]
id = 'auth:/inner/lode/pebble/r0-3-3/a-first'
name = 'First by its ID'
kind = 'anomaly'
position = [0.503, 0.5]
leads_to = 'auth:/outer/vein/flint/r3-0-0/anomaly'
[[site]]
id = 'auth:/outer/vein/flint/r3-0-0/anomaly'
name = 'Leads one way'
kind = 'anomaly'
position = [0.5, 0.5]
leads_to = 'auth:/outer/vein/flint/r3-2-1/anomaly'
";
    let first = "auth:/inner/lode/pebble/r0-3-3/a-first";
    let its_end = "auth:/outer/vein/flint/r3-0-0/anomaly";
    let mut core = game_at_the_anomaly(world(&format!("{RECORDS}{more}")));
    // The other one is nearer: the player is at its centre.
    let apart = distance(&place(&core, first), &core.player().position);
    assert!((0.5..5.0).contains(&apart), "{apart}");
    let expected = moved_to(&core, its_end);
    assert_eq!(core.command(Command::UseAnomaly), expected);
    let expected = moved_to(&core, OUTER);
    assert_eq!(core.command(Command::UseAnomaly), expected);
}

/// The ground can be so far from the centre of a body that `f64` has no number for it.
#[test]
fn an_anomaly_that_leads_to_no_ground_is_refused() {
    let huge = RECORDS
        .replace("radius = 1_500.0", "radius = 1.7e308")
        .replace("radius = 2_000.0", "radius = 1.7e308")
        .replace("amplitude = 100.0", "amplitude = 1.7e308")
        .replace("wavelength = 2_000.0", "wavelength = 1.0e308");
    let setting = world(&huge);
    let mut refused = 0;
    for seed in 0..100 {
        let Ok(mut core) = Core::new_game(setting.clone(), seed) else {
            continue;
        };
        let is_number = |to: &Position| to.coordinates.iter().all(|x| x.is_finite());
        let [from, to] = [INNER, OUTER].map(|anomaly| place(&core, anomaly));
        if !is_number(&from) || is_number(&to) {
            continue;
        }
        teleport(&mut core, &from);
        let before = (core.state_hash(), core.facts().to_vec());
        let error = core.command(Command::UseAnomaly);
        assert_eq!(error, Err(CommandError::NoSuchPlace));
        assert_eq!((core.state_hash(), core.facts().to_vec()), before);
        refused += 1;
    }
    assert!(refused > 0);
}

/// A game in which the player took the lamp and dropped it at `to`, if they did, and is at the camp
/// of the first realm.
fn game_with_the_lamp(to: Option<&str>) -> Core {
    let mut core = Core::new_game(world(RECORDS), 7).unwrap();
    let lamp = place(&core, LAMP);
    teleport(&mut core, &lamp);
    let item = id(LAMP);
    core.command(Command::Take { item: item.clone() }).unwrap();
    if let Some(to) = to {
        let to = place(&core, to);
        teleport(&mut core, &to);
        core.command(Command::Drop { item }).unwrap();
    }
    let camp = place(&core, INNER_CAMP);
    teleport(&mut core, &camp);
    core
}

/// Loads the save of a game with `edits` in it, the first of which gives the lamp the ID of the
/// anomaly of the first realm. The anomaly is where the packs have it: away from it there is none,
/// and at its place it works.
#[track_caller]
fn assert_the_anomaly_stays(game: &Core, edits: &[(&str, &str)]) {
    let mut save = String::from_utf8(game.save().unwrap()).unwrap();
    for (from, to) in edits {
        assert!(save.contains(from), "{from}");
        save = save.replace(from, to);
    }
    let loaded = Core::load(world(RECORDS), save.as_bytes());
    let (mut core, _) = loaded.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(core.player().position, place(game, INNER_CAMP));
    let away = core.command(Command::UseAnomaly);
    teleport(&mut core, &place(game, INNER));
    let there = core.command(Command::UseAnomaly);
    let expected = (Err(CommandError::NoAnomaly), moved_to(game, OUTER));
    assert_eq!((away, there), expected);
}

/// This and the next two: a save can come from anyone, and a load takes an item under the ID of an
/// anomaly (the comment on issue 34 of 2026-12-25, 12:07).
#[test]
fn a_carried_item_with_the_id_of_an_anomaly_does_not_move_it() {
    assert_the_anomaly_stays(&game_with_the_lamp(None), &[(LAMP, INNER)]);
}

#[test]
fn an_item_at_the_camp_with_the_id_of_an_anomaly_does_not_move_it() {
    let game = game_with_the_lamp(Some(INNER_CAMP));
    assert_the_anomaly_stays(&game, &[(LAMP, INNER)]);
}

#[test]
fn an_item_on_no_body_with_the_id_of_an_anomaly_does_not_move_it() {
    let game = game_with_the_lamp(Some(OUTER_CAMP));
    let no_body = ("auth:/outer/vein/flint", "auth:/outer/vein/gone");
    assert_the_anomaly_stays(&game, &[(LAMP, INNER), no_body]);
}

/// The row of `UseAnomaly` in W6 of ADR 0006: the player is at the coordinates of an anomaly, on a
/// body without regions or on one that no pack has.
#[test]
fn a_player_whose_body_the_world_does_not_have_is_at_no_anomaly() {
    let bare = "
[[body]]
id = 'auth:/inner/lode/bare'
name = 'Bare'
kind = 'moon'
radius = 1_500.0
";
    let setting = world(&format!("{RECORDS}{bare}"));
    let save = game_at_the_anomaly(setting.clone()).save().unwrap();
    let save = String::from_utf8(save).unwrap();
    for body in ["auth:/inner/lode/bare", "auth:/inner/lode/gone"] {
        let save = save.replace(r#""auth:/inner/lode/pebble""#, &format!("{body:?}"));
        let loaded = Core::load(setting.clone(), save.as_bytes());
        let (mut core, _) = loaded.unwrap_or_else(|error| panic!("{error}"));
        let here = Position {
            body: id(body),
            ..place(&core, INNER)
        };
        assert_eq!(core.player().position, here);
        let before = (core.state_hash(), core.facts().to_vec());
        let error = core.command(Command::UseAnomaly);
        assert_eq!(error, Err(CommandError::NoAnomaly), "{body}");
        assert_eq!((core.state_hash(), core.facts().to_vec()), before);
    }
}

/// D4 of issue 34.
#[test]
fn a_tick_is_one_fact_for_the_markets_of_both_realms() {
    let mut core = game_at_the_anomaly(world(RECORDS));
    // The next hour passes in the other realm.
    for (hour, other) in [(1, OUTER), (2, INNER)] {
        let visits = core.market_visits();
        wait(&mut core, HOUR);
        assert_eq!(core.market_visits(), visits + 2);
        let changed = [INNER_CAMP, OUTER_CAMP].map(|camp| {
            let id = id(&format!("{camp}/market"));
            let market = core.market(&id).unwrap();
            let (stock, price) = (market.stock, market.price);
            ChangedMarket { id, stock, price }
        });
        let seq = core.facts().len() as u64 - 1;
        let tick = MacroFact::Markets(changed.to_vec());
        let tick = Fact::by_rule(seq, GameTime(hour * HOUR), "market", tick);
        assert_eq!(core.facts().last(), Some(&tick));
        let expected = moved_to(&core, other);
        assert_eq!(core.command(Command::UseAnomaly), expected);
        assert_comes_back(&core);
    }
}

/// Point 3 of the comment on issue 34 of 2026-12-24, 19:43.
#[test]
fn a_consult_ends_at_its_deadline_in_the_other_realm_too() {
    let prompt = "
[[narrator_prompt]]
id = 'market-news'
system = 'Be brief.'
request = 'News of {good}?'
fallback_more = 'More {good}.'
fallback_less = 'Less {good}.'
fallback_same = 'No news of {good}.'
";
    let mut core = Core::new_game(world(&format!("{RECORDS}{prompt}")), 7).unwrap();
    let fake = FakeProvider::from_transcript(r#"[{"reply": "never"}]"#);
    core.set_provider(Some(Box::new(fake.unwrap_or_else(|e| panic!("{e}")))));
    let camp = place(&core, INNER_CAMP);
    teleport(&mut core, &camp);
    let market = id(&format!("{INNER_CAMP}/market"));
    let consult = Command::ConsultNarrator {
        market: market.clone(),
    };
    let asked = vec![Event::NarratorConsulted {
        market: market.clone(),
    }];
    assert_eq!(core.command(consult), Ok(asked));

    let anomaly = place(&core, INNER);
    teleport(&mut core, &anomaly);
    let expected = moved_to(&core, OUTER);
    assert_eq!(core.command(Command::UseAnomaly), expected);
    // It is still open: nothing came of the way through the anomaly.
    assert_eq!(wait(&mut core, ANSWER_TIME.0 - 1).len(), 1);
    let events = wait(&mut core, 1);
    let [
        Event::DemandShifted { shift, source },
        Event::TimePassed { .. },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(shift.market, market);
    assert_eq!(*source, ShiftSource::Fallback(NoAnswer::Late));
    let last = core.facts().last().unwrap();
    assert_eq!(last.time(), ANSWER_TIME);
    assert_comes_back(&core);
}

/// D5 of issue 34, and points 1, 2 and 5 of the comment there of 2026-12-24, 19:43.
#[test]
fn the_anomalies_of_the_demo_lead_to_each_other() {
    let tannerow = "auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly";
    let stennick = "auth:/ullendry/cawdry/stennick/r2-508-531/anomaly";
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/setting.toml");
    let demo = Setting::load(&demo).unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(demo, 7).unwrap();
    let start = core.player().position.clone();
    let anomaly = place(&core, tannerow);
    // Far from the start, so that what is there stays as it was (D5 of ADR 0012).
    assert_eq!(anomaly.body, start.body);
    assert!(distance(&anomaly, &start) > 30_000.0);
    assert_ne!(core.region(&anomaly), core.region(&start));

    teleport(&mut core, &anomaly);
    for to in [stennick, tannerow] {
        let expected = moved_to(&core, to);
        assert_eq!(core.command(Command::UseAnomaly), expected);
        let here = core.player().position.clone();
        let ground = core.ground(&here).unwrap().unwrap();
        assert!(distance(&here, &ground) < 1e-6, "{here:?} {ground:?}");
        let sky = sky::sky(core.setting(), &here, core.time()).unwrap();
        // The second realm has no other body, and that is no error.
        assert_eq!(sky.is_empty(), to == stennick, "{sky:?}");
        wait(&mut core, HOUR);
    }
}
