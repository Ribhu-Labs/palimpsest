//! B10: the player buys modules and changes the ship with them, and what the ship does follows
//! (ADR 0020, "Refit"). The setting is that of the sample save with a refit: a ship of a
//! cockpit, a tank and an engine at a settlement on a moon with gravity, and a stronger engine
//! to buy.

use std::path::Path;

use palimpsest_core::{
    command::{Command, CommandError, Core},
    flight::Input,
    path_id::PathId,
    setting::Setting,
};

const BODY: &str = "auth:/rim/lode/pebble";
/// The bay of the engine as the ship starts.
const ENGINE_BAY: u32 = 2;

fn setting() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-refit");
    let setting = Setting::load(&root.join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn refit(core: &mut Core, module: &str) {
    let command = Command::Refit {
        bay: ENGINE_BAY,
        module: module.to_owned(),
    };
    core.command(command).unwrap();
}

/// A new game with the player beside the ship.
fn at_the_ship() -> Core {
    let mut core = Core::new_game(setting(), 7).unwrap_or_else(|e| panic!("{e}"));
    let to = core.ship().unwrap().expect("a ship").position;
    core.command(Command::Teleport { to }).unwrap();
    core
}

fn price(module: &str) -> u64 {
    setting()
        .module_kind(module)
        .expect("a module kind")
        .price
        .into()
}

/// The velocity of the ship after the first live step aloft, from rest, with this much of the
/// forward thrust and no flight computer.
fn velocity_after_a_step(engine: &str, forward: f64) -> [f64; 3] {
    let mut core = at_the_ship();
    if engine != "engine" {
        refit(&mut core, engine);
    }
    core.command(Command::TakeOff).unwrap();
    core.set_flight_input(Input {
        thrust: [0.0, forward, 0.0],
        turn: [0.0; 3],
        assistance: false,
    });
    core.step().unwrap();
    core.flight().unwrap().expect("aboard").velocity
}

/// What the thrust of the ship adds to its velocity in one live step.
fn gain(engine: &str) -> f64 {
    let [with, without] = [1.0, 0.0].map(|forward| velocity_after_a_step(engine, forward));
    let off = [0, 1, 2].map(|k| with[k] - without[k]);
    off.iter().map(|x| x * x).sum::<f64>().sqrt()
}

#[test]
fn a_stronger_engine_costs_the_difference_of_the_prices_and_speeds_the_ship_up_by_it() {
    let mut core = at_the_ship();
    let money = core.money();
    let paid = price("heavy-engine") - price("engine");
    assert!(paid > 0);
    refit(&mut core, "heavy-engine");
    assert_eq!(core.money(), money - paid);
    let modules = core.ship().unwrap().unwrap().modules;
    assert_eq!(modules, ["cockpit", "tank", "heavy-engine"]);

    // The hull is 1 t, the cockpit and the tank 0.5 t each. The engine is 1.5 t with 30 kN, and
    // the stronger one 2 t with 60 kN.
    let expected = (60_000.0 / 4_000.0) / (30_000.0 / 3_500.0);
    let ratio = gain("heavy-engine") / gain("engine");
    assert!((ratio - expected).abs() < 1.0e-9, "{ratio} and {expected}");
}

#[test]
fn a_ship_without_thrust_is_refused_a_take_off() {
    let mut core = at_the_ship();
    let money = core.money();
    refit(&mut core, "");
    assert_eq!(core.money(), money + price("engine"));
    let refused = Err(CommandError::TooHeavy(id(BODY)));
    assert_eq!(core.command(Command::TakeOff), refused);
    assert!(!core.ship().unwrap().unwrap().aboard());
}
