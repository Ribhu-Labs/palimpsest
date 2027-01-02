//! The player, and game time.

use godot::prelude::*;
use palimpsest_core::{clock::GameTime, command::Command};

use crate::{
    Core,
    shared::{answer, said},
};

#[godot_api(secondary)]
impl Core {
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

    /// The gravity under the player, in metres per second squared: a `float`.
    #[func]
    fn gravity(&self) -> Variant {
        answer(self.game.gravity())
    }

    /// Which way the player walks in the next steps, and how fast: `direction` has a part to the
    /// right and a part forward, as seen from `heading`. That is an angle in radians from north to
    /// east, along the axes of the region that the player is in. It stays until the next call.
    /// Aboard the ship no step moves the player by it.
    #[func]
    fn set_move_input(&mut self, direction: Vector2, heading: f64) {
        let direction = [direction.x, direction.y].map(f64::from);
        self.game.set_move_input(direction, heading);
    }

    /// In the next step that is not refused the player jumps, if they are on foot and on the
    /// ground then.
    #[func]
    fn jump(&mut self) {
        self.game.jump();
    }

    /// Takes one live step. It answers as a command does.
    #[func]
    fn step(&mut self) -> GString {
        let done = self.game.step();
        if let Ok(events) = &done {
            self.keep(events);
        }
        said(done)
    }

    /// Lets a number of time units pass, at most 30 standard days in one call. A longer wait is
    /// refused, and the answer says why.
    #[func]
    fn wait(&mut self, units: i64) -> GString {
        let units = u64::try_from(units).map_err(|_| "a wait cannot be negative".to_owned());
        self.act(units.map(|units| Command::Wait {
            duration: GameTime(units),
        }))
    }
}
