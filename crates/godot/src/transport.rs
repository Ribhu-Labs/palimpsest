//! The transport network, as a player at a stop uses it (ADR 0016, D14).

use godot::prelude::*;

use crate::Core;

#[godot_api(secondary)]
impl Core {
    /// What the player has, in the smallest unit of money.
    #[func]
    fn money(&self) -> i64 {
        i64::try_from(self.game.money()).unwrap_or(i64::MAX)
    }
}
