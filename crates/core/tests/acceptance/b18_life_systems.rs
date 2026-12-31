//! B18: the environment harms an unprotected player, a suit, a building and the ship stop it, and
//! a dead player can only load (`docs/adr/0022-life-wildlife-and-combat.md`, "Exposure,
//! protection and death"). The setting is that of the sample save `golden/saves/v1-endured.jsonl`:
//! a camp with a hut and a ship on a moon whose environment harms, another such moon, and no
//! generated site.

use std::{path::Path, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core},
    fact::{FactKind, PlayerFact, Position},
    path_id::PathId,
    setting::Setting,
};

const HOUR: u64 = GameTime::HOUR.0;
const MINUTE: u64 = HOUR / 60;

/// In the camp of the first moon: the lamp lies outside its hut, and the coil and the suit in it.
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
const COIL: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/coil";
const SUIT: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/suit";

/// What the environments of the two moons take from an unprotected player, in points of health per
/// standard hour, by the table of E1 of ADR 0022: 60 for the oxygen, 30 for the cold, 2 for the
/// radiation and 25 for the toxins on the first, and 120 and 30 in the vacuum of the second.
const RATE: u64 = 117;
const OTHER_RATE: u64 = 150;

static SETTING: LazyLock<Setting> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-endured");
    let setting = Setting::load(&root.join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
});

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn new_game() -> Core {
    Core::new_game(SETTING.clone(), 7).unwrap_or_else(|e| panic!("{e}"))
}

fn place_of(core: &Core, thing: &str) -> Position {
    let found = core.entity(&id(thing)).unwrap();
    found
        .unwrap_or_else(|| panic!("{thing} is not there"))
        .position
}

fn go(core: &mut Core, to: Position) {
    core.command(Command::Teleport { to }).unwrap();
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

/// The health that is left of 100 points after `units` at `rate` points per hour, rounded up.
fn left(rate: u64, units: u64) -> u32 {
    let points = (100 * HOUR - rate * units).div_ceil(HOUR);
    u32::try_from(points).unwrap()
}

/// A game in which the player is on the second moon.
fn on_the_other_moon() -> Core {
    let mut core = new_game();
    let to = Position {
        body: id("auth:/rim/lode/pebble-2"),
        coordinates: [0.0, 0.0, 2_000.0],
    };
    go(&mut core, to);
    core
}

fn player_facts(core: &Core) -> Vec<PlayerFact> {
    let kind = |kind: &FactKind| match kind {
        FactKind::Player(kind) => Some(kind.clone()),
        _ => None,
    };
    core.facts()
        .iter()
        .filter_map(|fact| kind(fact.kind()))
        .collect()
}

/// An unprotected player loses health at the rate that the environment gives.
#[test]
fn an_unprotected_player_loses_health_at_the_rate_of_the_environment() {
    for (mut core, rate) in [(new_game(), RATE), (on_the_other_moon(), OTHER_RATE)] {
        assert_eq!(core.condition().health, 100);
        for minutes in [6, 12, 30] {
            let units = minutes * MINUTE - core.time().0;
            wait(&mut core, units);
            assert_eq!(
                core.condition().health,
                left(rate, minutes * MINUTE),
                "{rate}"
            );
        }
        assert!(!core.condition().dead);
    }

    // In live steps as in a wait: 3 minutes of standing.
    let mut core = new_game();
    for _ in 0..3 * MINUTE / 24 {
        core.step().unwrap();
    }
    assert_eq!(core.condition().health, left(RATE, 3 * MINUTE));
}

/// A suit stops it.
#[test]
fn a_suit_stops_it() {
    let mut core = new_game();
    let lies = place_of(&core, SUIT);
    go(&mut core, lies);
    core.command(Command::Take { item: id(SUIT) }).unwrap();
    let outside = place_of(&core, LAMP);
    go(&mut core, outside);
    // Unprotected, half an hour would take more than half of the health.
    wait(&mut core, 30 * MINUTE);
    assert_eq!(core.condition().health, 100);
}

/// A building stops it.
#[test]
fn a_building_stops_it() {
    let mut core = new_game();
    let inside = place_of(&core, COIL);
    go(&mut core, inside);
    wait(&mut core, 30 * MINUTE);
    assert_eq!(core.condition().health, 100);
}

/// The ship stops it, while the player is aboard.
#[test]
fn the_ship_stops_it() {
    let mut core = new_game();
    let ship = core.ship().unwrap().expect("the setting has a ship");
    go(&mut core, ship.position);
    core.command(Command::TakeOff).unwrap();
    let health = core.condition().health;
    assert!(health > 0);
    wait(&mut core, 6 * HOUR);
    assert_eq!(core.condition().health, health);
}

/// One long wait and many short ones end the same.
#[test]
fn one_long_wait_and_many_short_ones_end_the_same() {
    // Just under 37 minutes, in pieces that are no whole seconds.
    let pieces = 1_000;
    let piece = 37 * MINUTE / pieces;
    let (mut many, mut one) = (new_game(), new_game());
    for _ in 0..pieces {
        wait(&mut many, piece);
    }
    wait(&mut one, pieces * piece);
    assert_eq!(many.condition(), one.condition());
    assert_eq!(many.condition().health, left(RATE, pieces * piece));
    assert_eq!(many.time(), one.time());
    assert_eq!(many.save().unwrap(), one.save().unwrap());
}

/// A wait leaves no fact of the player but its own, the health is what the rate gives for the
/// whole time, and a replay, which has nothing but the facts, gives the same condition. That is
/// what this shows of "the core did not step through the time" (B18): it cannot see a loop in the
/// core that leaves no trace.
#[test]
fn a_wait_leaves_only_its_fact_and_a_replay_gives_its_condition() {
    let mut core = new_game();
    let before = player_facts(&core).len();
    let duration = GameTime(30 * MINUTE);
    core.command(Command::Wait { duration }).unwrap();
    let facts = player_facts(&core);
    assert_eq!(facts[before..], [PlayerFact::Waited { duration }]);
    assert_eq!(core.condition().health, left(RATE, duration.0));

    let replayed = Core::replay(SETTING.clone(), 7, core.facts()).unwrap();
    assert_eq!(replayed.condition(), core.condition());
}

/// A player who dies can only load.
#[test]
fn a_player_who_dies_can_only_load() {
    let mut core = new_game();
    wait(&mut core, 6 * MINUTE);
    let before = core.save().unwrap();

    // A day is more than the health lasts: the wait ends at the death.
    wait(&mut core, 24 * HOUR);
    let condition = core.condition();
    assert_eq!((condition.health, condition.dead), (0, true));
    assert_eq!(core.time(), GameTime((100 * HOUR).div_ceil(RATE)));

    let dead = core.save().unwrap();
    let ship = core.ship().unwrap().expect("the setting has a ship");
    let site = id("auth:/rim/lode/pebble-2/r0-3-3/yard");
    let market = id("auth:/rim/lode/pebble/r0-3-3/site-1/market");
    let commands = [
        Command::Teleport { to: ship.position },
        Command::Wait {
            duration: GameTime(1),
        },
        Command::Sleep {
            duration: GameTime(6 * HOUR),
        },
        Command::Take { item: id(LAMP) },
        Command::Drop { item: id(LAMP) },
        Command::Use { item: id(LAMP) },
        Command::ConsultNarrator { market },
        Command::UseAnomaly,
        Command::TakeOff,
        Command::Land { site },
    ];
    for command in commands {
        let refused = core.command(command.clone());
        assert_eq!(refused, Err(CommandError::Dead), "{command:?}");
    }
    assert_eq!(core.step(), Err(CommandError::Dead));
    assert_eq!(core.throw(id(LAMP), 0.0, 0.0), Err(CommandError::Dead));
    assert_eq!(core.save().unwrap(), dead);

    let (loaded, _) = Core::load(SETTING.clone(), &dead).unwrap();
    assert!(loaded.condition().dead);
    let (mut earlier, _) = Core::load(SETTING.clone(), &before).unwrap();
    assert_eq!(earlier.condition().health, left(RATE, 6 * MINUTE));
    wait(&mut earlier, MINUTE);
}
