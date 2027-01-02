//! The core in Godot: a class `Core`, which is one game. It calls the core and converts values, and
//! no game state is kept outside the core (AGENTS.md, rule 2;
//! `docs/adr/0015-godot-binding-and-headless-tests.md`, D8). Each area has a module with its
//! methods in a secondary `#[godot_api]` block, and what areas share is in `shared`, with the
//! `Game` that keeps what is near the player until the game next changes. The binding is tested in
//! Godot, `godot/tests/`, but for four questions, which the tests at the end of this file, of
//! `save.rs`, of `shared.rs` and of `combat.rs` hold (D7 there).

mod combat;
mod entities;
mod jump;
mod market;
mod narrator;
mod player;
mod save;
mod shared;
mod ship;
mod sky;
mod transport;
mod travel;
mod view;
mod vitals;
mod wildlife;

use std::{collections::VecDeque, path::Path};

use godot::prelude::*;
use palimpsest_core::{clock::GameTime, command, setting::Setting};

use shared::answer;

struct Palimpsest;

#[gdextension]
unsafe impl ExtensionLibrary for Palimpsest {}

/// One game. A command answers with `ok` if it was done, and else with the reason why not,
/// and then it changed nothing. An empty answer means that the call itself failed: gdext
/// caught a panic.
///
/// A query that cannot always answer gives a `Variant`: its answer, or a `String` that says why
/// there is none; after a panic it is `null`. An empty answer of `region` or `ground` is no
/// fault: each says when. A place in the world of Godot is a `Vector3` from an *origin*, which
/// is three coordinates of a place on the player's body: +X is east, +Y is up and -Z is north,
/// in the middle of the region that the origin is in, or, aboard the ship at a body without
/// regions, over the ship (`docs/adr/0016-client-rendering-and-floating-origin.md`, D2).
#[derive(GodotClass)]
#[class(no_init)]
struct Core {
    game: shared::Game,
    differences: i64,
    /// What the steps told of a fight that `take_outcomes` has not taken.
    outcomes: VecDeque<combat::Outcome>,
}

#[godot_api]
impl Core {
    /// The time units in a game second.
    #[constant]
    const SECOND: i64 = GameTime::SECOND.0 as i64;

    /// A new game, or, if none starts, a `String` that says why. It worked only if the result
    /// `is Core`: after a panic that gdext caught it is `null` (ADR 0015, D8). `setting` is a
    /// path of the operating system. A seed below 0 is a seed like any other.
    #[func]
    fn new_game(setting: GString, seed: i64) -> Variant {
        let game = Setting::load(Path::new(&setting.to_string()))
            .map_err(|problems| problems.to_string())
            .and_then(|setting| {
                command::Core::new_game(setting, seed.cast_unsigned())
                    .map_err(|error| error.to_string())
            });
        answer(game.map(|game| {
            Gd::from_object(Self {
                game: game.into(),
                differences: 0,
                outcomes: VecDeque::new(),
            })
        }))
    }

    /// The directories of the packs of the setting, in load order, as paths of the operating
    /// system. The client looks for its pieces there: the core knows nothing of them.
    #[func]
    fn pack_directories(&self) -> PackedStringArray {
        let setting = self.game.setting();
        let ids = setting.packs().iter().map(|pack| &pack.manifest.id);
        let directories = ids.filter_map(|id| setting.directory(id));
        directories
            .map(|path| GString::from(&*path.to_string_lossy()))
            .collect()
    }
}

/// Which provider the game of a setting gets. A test here names no Godot type and sends no request
/// (ADR 0015, D7).
#[cfg(test)]
mod tests {
    use std::{
        env, fs, io,
        net::TcpListener,
        process,
        sync::{Mutex, PoisonError},
        thread,
        time::{Duration, Instant},
    };

    use super::*;
    use crate::narrator::read_narrator;

    /// The threads of the process are counted, so one test at a time.
    static TURN: Mutex<()> = Mutex::new(());

    /// How many threads of a provider there are. A new thread has the name of the one that made it
    /// until it takes its own, so one with the name of this thread counts too.
    fn provider_threads() -> usize {
        let own = fs::read_to_string("/proc/thread-self/comm").unwrap();
        let threads = fs::read_dir("/proc/self/task").unwrap();
        // A thread can end meanwhile, and then it has no name.
        let names =
            threads.filter_map(|it| fs::read_to_string(it.unwrap().path().join("comm")).ok());
        names
            .filter(|name| name == "narrator\n" || *name == own)
            .count()
            - 1
    }

    /// What `read_narrator` says for a new game with this file beside the setting, and how many
    /// threads of a provider the game has then.
    fn read(narrator: Option<&str>) -> (Result<(), String>, usize) {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let demo = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../godot/tests/fixtures/setting.toml"
        );
        let mut game = command::Core::new_game(Setting::load(Path::new(demo)).unwrap(), 1).unwrap();
        let directory = env::temp_dir().join(format!("palimpsest-godot-{}", process::id()));
        fs::create_dir(&directory).unwrap();
        if let Some(text) = narrator {
            fs::write(directory.join("narrator.toml"), text).unwrap();
        }
        let said = read_narrator(&mut game, &directory.join("setting.toml"));
        fs::remove_dir_all(&directory).unwrap();
        // The thread of a provider that was dropped and not set is still there for a moment. On a
        // machine too slow for this time the test can miss that; it is never red for it.
        wait_for_no_thread(Duration::from_millis(500));
        let threads = provider_threads();
        drop(game);
        wait_for_no_thread(Duration::from_secs(30));
        assert_eq!(provider_threads(), 0, "after the game is dropped");
        (said, threads)
    }

    fn wait_for_no_thread(most: Duration) {
        let start = Instant::now();
        while provider_threads() > 0 && start.elapsed() < most {
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn with_a_file_the_game_gets_the_http_provider_and_nothing_is_sent() {
        let endpoint = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = endpoint.local_addr().unwrap();
        let file = format!("endpoint = \"http://{address}/v1\"\n");
        assert_eq!(read(Some(&file)), (Ok(()), 1));
        endpoint.set_nonblocking(true).unwrap();
        let came = endpoint.accept().map_err(|error| error.kind());
        assert_eq!(came.unwrap_err(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn without_a_file_the_game_gets_no_provider() {
        assert_eq!(read(None), (Ok(()), 0));
    }

    #[test]
    fn beside_a_broken_file_the_game_gets_no_provider_and_the_reason_is_given() {
        let (said, threads) = read(Some("endpoint = 5\n"));
        let why = said.unwrap_err();
        assert!(why.contains("narrator.toml: line 1: endpoint"), "{why}");
        assert_eq!(threads, 0);
    }
}
