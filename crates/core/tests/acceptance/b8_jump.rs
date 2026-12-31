//! B8: a jump passes its game time, runs the macro ticks it covers, and replays to the same
//! state (ADR 0020, "The jump"). The setting is that of the sample save with a jump: bodies in
//! motion around a star, a ship at a site on one of them, and a market there.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::{FactKind, MacroFact, PlayerFact},
    path_id::PathId,
    setting::Setting,
};

const MARKET: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/market";
/// A moon, a star, which has no regions, another moon, and the moon that the ship started on.
const TARGETS: [&str; 4] = [
    "auth:/rim/lode/pebble-2",
    "auth:/rim/lode/ember",
    "auth:/rim/lode/crag",
    "auth:/rim/lode/pebble",
];

/// A jump inside a system takes 2 game hours.
const JUMP: u64 = 2 * GameTime::HOUR.0;

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-jump");
    let setting = Setting::load(&root.join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// A game in which the player has taken off.
fn in_flight() -> Core {
    let mut core = Core::new_game(setting(), 7).unwrap_or_else(|e| panic!("{e}"));
    let ship = core.ship().unwrap().expect("the setting has a ship");
    let to = ship.position;
    core.command(Command::Teleport { to }).unwrap();
    core.command(Command::TakeOff).unwrap();
    core
}

fn jump(core: &mut Core, body: &str) {
    let command = Command::JumpTo { body: id(body) };
    core.command(command).unwrap_or_else(|e| panic!("{e}"));
}

fn wait(core: &mut Core, duration: u64) {
    let duration = GameTime(duration);
    core.command(Command::Wait { duration }).unwrap();
}

#[test]
fn a_jump_passes_two_game_hours_and_ends_with_the_ship_at_the_target() {
    let mut core = in_flight();
    for target in TARGETS {
        let before = core.time();
        jump(&mut core, target);
        assert_eq!(core.time(), GameTime(before.0 + JUMP), "{target}");
        let ship = core.ship().unwrap().unwrap();
        assert!(ship.aboard(), "{target}");
        assert_eq!(ship.position.body, id(target));
        assert_eq!(ship.position, core.player().position);
    }
}

/// The game that waits the same time has every tick in it, so the two markets agree only if the
/// jump ran every one.
#[test]
fn a_jump_runs_every_macro_tick_that_it_covers_and_writes_them_before_its_own_fact() {
    // From the half hour at which the take-off ends, and from just before, at and just after a
    // whole hour.
    let half = GameTime::HOUR.0 / 2;
    for ahead in [0, half - 1, half, half + 1] {
        let [mut jumping, mut waiting] = [in_flight(), in_flight()];
        if ahead > 0 {
            wait(&mut jumping, ahead);
            wait(&mut waiting, ahead);
        }
        let [ticks, facts] = [jumping.macro_ticks(), jumping.facts().len() as u64];
        jump(&mut jumping, TARGETS[0]);
        wait(&mut waiting, JUMP);
        assert_eq!(jumping.macro_ticks(), ticks + 2, "{ahead}");
        let market = jumping.market(&id(MARKET));
        assert!(market.is_some());
        assert_eq!(market, waiting.market(&id(MARKET)), "{ahead}");

        let new = &jumping.facts()[facts as usize..];
        let jumped = |kind: &FactKind| matches!(kind, FactKind::Player(PlayerFact::Jumped { .. }));
        let at = new.iter().position(|fact| jumped(fact.kind())).unwrap();
        let ticked = new[..at]
            .iter()
            .filter(|fact| matches!(fact.kind(), FactKind::Macro(MacroFact::Markets(_))));
        assert_eq!(ticked.count(), 2, "{ahead}");
    }
}

#[test]
fn a_replay_and_a_load_of_a_game_with_jumps_give_the_same_state_hash() {
    let mut core = in_flight();
    for target in TARGETS {
        jump(&mut core, target);
        // The ship flies on where it arrived.
        for _ in 0..100 {
            core.step().unwrap();
        }
        wait(&mut core, GameTime::HOUR.0);
    }
    let replayed = Core::replay(setting(), 7, core.facts()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(replayed.state_hash(), core.state_hash());
    assert_eq!(
        (replayed.time(), replayed.player()),
        (core.time(), core.player())
    );

    let save = core.save().unwrap();
    let (loaded, report) = Core::load(setting(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert!(report.differences.is_empty(), "{report:?}");
    assert_eq!(loaded.state_hash(), core.state_hash());
    assert_eq!(loaded.save().unwrap(), save);
}
