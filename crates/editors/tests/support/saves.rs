//! A game, its save, and the editors on a directory of saves.

use std::{
    fs,
    path::{Path, PathBuf},
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command as GameCommand, Core},
    path_id::PathId,
    setting::Setting,
};

use crate::{directory::Directory, editors::Editors, pages::page};

pub fn fixture(name: &str) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fixtures.join(name).join("setting.toml")
}

/// Gantry Nine, an authored site of the demo and of the fixture `one-market`.
pub const DEPOT: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
pub const HOUR: u64 = GameTime::HOUR.0;

/// The editors on a setting and a directory of saves.
pub struct Saves {
    pub editors: Editors,
    pub saves: PathBuf,
    /// The directory of this test, which has `saves`.
    pub copy: Directory,
}

impl Saves {
    pub fn on(test: &str, setting: &Path) -> Self {
        let copy = Directory::new(test);
        let saves = copy.0.join("saves");
        fs::create_dir(&saves).unwrap();
        let arguments = ["--setting".as_ref(), setting.as_ref(), "--saves".as_ref()];
        let editors = Editors::launch(&[&arguments[..], &[saves.as_ref()]].concat());
        Self {
            editors: editors.expect("the editors start"),
            saves,
            copy,
        }
    }

    /// The page of a save with these bytes.
    #[track_caller]
    pub fn page_of(&self, save: impl AsRef<[u8]>) -> String {
        fs::write(self.saves.join("one"), save).unwrap();
        page(&self.editors, "/save?name=one")
    }
}

pub fn new_game_of(setting: &Path) -> Core {
    Core::new_game(Setting::load(setting).unwrap(), 7).unwrap()
}

pub fn wait(game: &mut Core, hours: u64) {
    let duration = GameTime(hours * HOUR);
    game.command(GameCommand::Wait { duration }).unwrap();
}

/// Asks for news at the market at the depot, where a new game starts.
pub fn consult(game: &mut Core) {
    let market = format!("{DEPOT}/market").parse().unwrap();
    game.command(GameCommand::ConsultNarrator { market })
        .unwrap();
}

/// A game with waits, a take, a teleport, a drop and a consult that ends in the fallback: not each
/// kind of fact or of entity.
pub fn a_game(setting: &Path) -> Core {
    let mut game = new_game_of(setting);
    let item: PathId = format!("{DEPOT}/dropped-kit").parse().unwrap();
    wait(&mut game, 2);
    let take = GameCommand::Take { item: item.clone() };
    game.command(take).unwrap();
    let to = game.player().position.clone();
    game.command(GameCommand::Teleport { to }).unwrap();
    game.command(GameCommand::Drop { item }).unwrap();
    // It has no provider, so the fallback comes at once.
    consult(&mut game);
    wait(&mut game, 1);
    game
}

pub fn text_of(save: Vec<u8>) -> String {
    String::from_utf8(save).unwrap()
}
