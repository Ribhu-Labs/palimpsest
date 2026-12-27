//! A11: the player goes to the second realm through an anomaly and back, and what is in both realms
//! is as it was after a save and a load. The player drops an item in each. While they are in one
//! realm the market of the other one changes too. The world is this test's own, so nothing here
//! depends on the demo. Not looked at: how near an anomaly the player has to be, where in the other
//! realm they come out, what the fact log and the events say, and what a market has to be after a
//! tick.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::Position,
    path_id::PathId,
    setting::Setting,
};

const SEED: u64 = 7;

/// A realm, and what of it this test uses.
struct Realm {
    name: &'static str,
    camp: &'static str,
    item: &'static str,
    market: &'static str,
    anomaly: &'static str,
}

const FIRST: Realm = Realm {
    name: "inner",
    camp: "auth:/inner/lode/pebble/r0-1-1/camp",
    item: "auth:/inner/lode/pebble/r0-1-1/camp/lamp",
    market: "auth:/inner/lode/pebble/r0-1-1/camp/market",
    anomaly: "auth:/inner/lode/pebble/r0-3-3/anomaly",
};

const SECOND: Realm = Realm {
    name: "outer",
    camp: "auth:/outer/vein/flint/r3-4-4/camp",
    item: "auth:/outer/vein/flint/r3-4-4/camp/lamp",
    market: "auth:/outer/vein/flint/r3-4-4/camp/market",
    anomaly: "auth:/outer/vein/flint/r3-2-1/anomaly",
};

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let world = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/realms");
    Setting::load(&world.join("setting.toml")).unwrap_or_else(|error| panic!("{error}"))
}

/// The name of the realm that the player is in: the first segment of the ID of their body.
fn realm(core: &Core) -> String {
    let body = &core.player().position.body;
    body.path().split('/').next().unwrap().to_owned()
}

fn place(core: &Core, entity: &str) -> Position {
    core.entity(&id(entity)).unwrap().unwrap().position
}

fn go_to(core: &mut Core, entity: &str) {
    let to = place(core, entity);
    core.command(Command::Teleport { to }).unwrap();
}

/// The player takes the item of a realm and drops it in the middle of the camp there. Gives that
/// place, where the item was not before.
fn move_item(core: &mut Core, realm: &Realm) -> Position {
    let before = place(core, realm.item);
    let item = id(realm.item);
    go_to(core, realm.item);
    core.command(Command::Take { item: item.clone() }).unwrap();
    go_to(core, realm.camp);
    core.command(Command::Drop { item }).unwrap();
    let there = core.player().position.clone();
    assert_ne!(there, before);
    there
}

/// The player goes from one realm to the other.
fn travel(core: &mut Core, from: &Realm, to: &Realm) {
    assert_eq!(realm(core), from.name);
    go_to(core, from.anomaly);
    core.command(Command::UseAnomaly).unwrap();
    assert_eq!(realm(core), to.name);
}

/// The stocks of the two markets.
fn stocks(core: &Core) -> [u32; 2] {
    [FIRST, SECOND].map(|realm| core.market(&id(realm.market)).unwrap().stock)
}

/// Lets hours pass in which both markets change, and saves and loads the game. The loaded one has
/// both realms as the game had them: the player is in `here`, the items are at the places where they
/// were `dropped`, and the markets have the stocks that they had come to.
fn wait_save_and_load(mut core: Core, here: &Realm, dropped: &[Position; 2]) -> Core {
    let before = stocks(&core);
    let duration = GameTime(3 * 3_600 * GameTime::SECOND.0);
    core.command(Command::Wait { duration }).unwrap();
    let after = stocks(&core);
    assert!(before[0] != after[0], "{before:?} {after:?}");
    assert!(before[1] != after[1], "{before:?} {after:?}");

    let saved = core.save().unwrap();
    let (loaded, report) = Core::load(setting(), &saved).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(report.differences, []);
    assert_eq!(loaded.state_hash(), core.state_hash());
    for core in [&core, &loaded] {
        assert_eq!(realm(core), here.name);
        assert_eq!(
            [FIRST, SECOND].map(|realm| place(core, realm.item)),
            *dropped
        );
        assert_eq!(stocks(core), after);
    }
    loaded
}

#[test]
fn both_realms_keep_their_state_when_the_player_goes_there_and_back() {
    let mut core = Core::new_game(setting(), SEED).unwrap();
    let in_first = move_item(&mut core, &FIRST);
    travel(&mut core, &FIRST, &SECOND);
    let in_second = move_item(&mut core, &SECOND);
    let dropped = [in_first, in_second];
    let mut core = wait_save_and_load(core, &SECOND, &dropped);

    // The game that was loaded goes on.
    travel(&mut core, &SECOND, &FIRST);
    wait_save_and_load(core, &FIRST, &dropped);
}
