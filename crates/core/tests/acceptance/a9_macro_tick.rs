//! A9: a market changes in each macro tick of a wait, within the budget, and a replay of the fact
//! log and a loaded save give the same market. What the market has to be after each tick is worked
//! out here, from the numbers of its record. The world is that of a sample save, with a market of
//! this test, so nothing here depends on the demo. Not looked at: other rules, other markets, and
//! what the facts of the player hold.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::{Cause, Fact, FactKind, MacroFact},
    path_id::PathId,
    record::RecordType,
    setting::{Record, Setting},
};

const SEED: u64 = 7;
const HOUR: u64 = 3_600 * GameTime::SECOND.0;
/// 30 standard days.
const TICKS: u64 = 720;
const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";

/// In place of the market that this world has, whose price does not change in every tick.
const RECORD: &str = r#"
[[market]]
id = "auth:/rim/lode/pebble/r0-3-3/site-1/market"
good = "wire"
stock = 4000
target_stock = 5000
capacity = 10000
production_per_tick = 12
consumption_per_tick = 15
base_price = 1200
min_price = 300
max_price = 10000
"#;

/// For the whole wait, in a debug build too.
const BUDGET: Duration = Duration::from_secs(1);

/// The stock and the price of the market.
type Numbers = (u32, u32);

fn number(record: &Record, field: &str) -> u64 {
    let value = record.get(field).and_then(|value| value.as_integer());
    value.unwrap().try_into().unwrap()
}

/// What the market is after each of `ticks` ticks from the start of a game.
fn sequence(record: &Record, ticks: u64) -> Vec<Numbers> {
    let mut stock = number(record, "stock");
    let mut numbers = Vec::new();
    for _ in 0..ticks {
        let all = stock + number(record, "production_per_tick");
        let left = all.saturating_sub(number(record, "consumption_per_tick"));
        stock = left.min(number(record, "capacity"));
        let price = number(record, "base_price") * number(record, "target_stock") / stock.max(1);
        let price = price.clamp(number(record, "min_price"), number(record, "max_price"));
        numbers.push((stock.try_into().unwrap(), price.try_into().unwrap()));
    }
    numbers
}

fn wait(core: &mut Core, hours: u64) {
    let duration = GameTime(hours * HOUR);
    core.command(Command::Wait { duration }).unwrap();
}

fn market(core: &Core) -> Numbers {
    let id: PathId = MARKET.parse().unwrap();
    let market = core.market(&id).unwrap();
    (market.stock, market.price)
}

/// The changes of the market in these facts, with the time of each.
fn changes(facts: &[Fact]) -> Vec<(GameTime, Numbers)> {
    let mut found = Vec::new();
    for fact in facts {
        if let FactKind::Macro(MacroFact::Markets(changed)) = fact.kind() {
            assert_eq!(*fact.cause(), Cause::Rule("market".to_owned()));
            let here = changed.iter().filter(|market| market.id.as_str() == MARKET);
            found.extend(here.map(|market| (fact.time(), (market.stock, market.price))));
        }
    }
    found
}

#[test]
fn a_market_changes_in_each_macro_tick_of_a_wait() {
    let world = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-market");
    let path = world.join("setting.toml");
    let setting = Setting::load_with_text(&path, "market", "records/market.toml", RECORD);
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let record = setting.record(RecordType::Market, MARKET).unwrap();
    let more = 24;
    let expected = sequence(record, TICKS + more);
    // A market at rest would show nothing: both numbers are others from hour to hour.
    let start: u32 = number(record, "stock").try_into().unwrap();
    assert_ne!(expected[0].0, start);
    for pair in expected.windows(2) {
        let moves = pair[0].0 != pair[1].0 && pair[0].1 != pair[1].1;
        assert!(moves, "the market rests: {pair:?}");
    }
    let at_each_hour: Vec<_> = (1..)
        .map(|hour| GameTime(hour * HOUR))
        .zip(expected)
        .collect();
    let (month, day) = at_each_hour.split_at(TICKS as usize);

    // The fastest of three new games: another program on the machine can slow one down.
    let new_game = || Core::new_game(setting.clone(), SEED).unwrap();
    let mut games = [(); 3].map(|()| new_game());
    let took = games.each_mut().map(|core| {
        assert_eq!(market(core).0, start);
        let ticks = core.macro_ticks();
        let clock = Instant::now();
        wait(core, TICKS);
        let took = clock.elapsed();
        assert_eq!(core.macro_ticks() - ticks, TICKS);
        took
    });
    let fastest = took.into_iter().min().unwrap();
    println!("{TICKS} ticks took {fastest:?}");
    assert!(fastest < BUDGET, "{took:?}");

    let [mut core, ..] = games;
    assert_eq!(changes(core.facts()), month);
    assert_eq!(market(&core), month[month.len() - 1].1);

    let replayed = Core::replay(setting.clone(), SEED, core.facts());
    let replayed = replayed.unwrap_or_else(|error| panic!("{error}"));
    // It ran the ticks again, and did not take their facts from the log.
    assert_eq!(replayed.macro_ticks(), TICKS);
    assert_eq!(market(&replayed), market(&core));
    assert_eq!(replayed.facts(), core.facts());
    assert_eq!(replayed.state_hash(), core.state_hash());

    let saved = core.save().unwrap();
    let (mut loaded, _) = Core::load(setting.clone(), &saved).unwrap();
    let facts = core.facts().len();
    for core in [&mut core, &mut loaded] {
        wait(core, more);
        assert_eq!(changes(&core.facts()[facts..]), day);
        assert_eq!(market(core), day[day.len() - 1].1);
    }
    assert_eq!(loaded.facts()[facts..], core.facts()[facts..]);
    assert_eq!(loaded.state_hash(), core.state_hash());
}
