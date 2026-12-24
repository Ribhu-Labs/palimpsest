//! The core in Godot: a class `Core`, which is one game. Every method calls the core and
//! converts values, and no game state is kept outside the core (AGENTS.md, rule 2;
//! `docs/adr/0015-godot-binding-and-headless-tests.md`). It is tested in Godot only:
//! `godot/tests/`.

use std::{path::Path, str::FromStr};

use godot::prelude::*;
use palimpsest_core::{
    clock::GameTime,
    command::{self, Command},
    fact::Position,
    path_id::PathId,
    setting::Setting,
};

struct Palimpsest;

#[gdextension]
unsafe impl ExtensionLibrary for Palimpsest {}

/// One game. A command answers with `ok` if it was done, and else with the reason why not,
/// and then it changed nothing. An empty answer means that the call itself failed: gdext
/// caught a panic.
#[derive(GodotClass)]
#[class(no_init)]
struct Core {
    game: command::Core,
}

#[godot_api]
impl Core {
    /// The time units in a game second.
    #[constant]
    const SECOND: i64 = GameTime::SECOND.0 as i64;

    /// A new game, or, if none starts, a `String` that says why. `setting` is a path of the
    /// operating system. A seed below 0 is a seed like any other.
    #[func]
    fn new_game(setting: GString, seed: i64) -> Variant {
        let game = Setting::load(Path::new(&setting.to_string()))
            .map_err(|problems| problems.to_string())
            .and_then(|setting| {
                command::Core::new_game(setting, seed.cast_unsigned())
                    .map_err(|error| error.to_string())
            });
        match game {
            Ok(game) => Gd::from_object(Self { game }).to_variant(),
            Err(why) => GString::from(&why).to_variant(),
        }
    }

    /// The game time in time units, or the largest `int` if it is past that.
    #[func]
    fn time(&self) -> i64 {
        i64::try_from(self.game.time().0).unwrap_or(i64::MAX)
    }

    /// The path ID of the body that the player is on.
    #[func]
    fn player_body(&self) -> GString {
        self.game.player().position.body.as_str().into()
    }

    /// Three coordinates, in metres from the centre of the body. A `Vector3` has 32 bits for
    /// each and would round them.
    #[func]
    fn player_position(&self) -> PackedFloat64Array {
        self.game.player().position.coordinates.into()
    }

    /// Lets a number of time units pass.
    #[func]
    fn wait(&mut self, units: i64) -> GString {
        let units = u64::try_from(units).map_err(|_| "a wait cannot be negative".to_owned());
        self.act(units.map(|units| Command::Wait {
            duration: GameTime(units),
        }))
    }

    /// Puts the player on the body with this path ID, at three coordinates like those of
    /// `player_position`.
    #[func]
    fn teleport(&mut self, body: GString, position: PackedFloat64Array) -> GString {
        self.act(place(&body, &position).map(|to| Command::Teleport { to }))
    }
}

impl Core {
    fn act(&mut self, command: Result<Command, String>) -> GString {
        let done = command.and_then(|command| {
            let events = self.game.command(command);
            events.map_err(|error| error.to_string())
        });
        GString::from(&done.err().unwrap_or_else(|| "ok".to_owned()))
    }
}

fn place(body: &GString, position: &PackedFloat64Array) -> Result<Position, String> {
    let numbers = position.as_slice();
    Ok(Position {
        body: PathId::from_str(&body.to_string()).map_err(|error| error.to_string())?,
        coordinates: numbers
            .try_into()
            .map_err(|_| format!("a position has three coordinates, not {}", numbers.len()))?,
    })
}
