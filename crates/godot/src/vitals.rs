//! The condition of the player, and what mends it.

use godot::prelude::*;
use palimpsest_core::{clock::GameTime, command::Command};

use crate::{Core, shared::path_id};

#[godot_api(secondary)]
impl Core {
    /// The condition of the player now, as `Core::condition` of the core has it: a `Dictionary`
    /// with `health`, `ceiling`, `hunger`, `thirst`, `fatigue`, `oxygen`, `temperature`,
    /// `radiation` and `toxins` (`int`), and `dead` (`bool`).
    #[func]
    fn condition(&self) -> VarDictionary {
        let it = self.game.condition();
        vdict! {
            "health" => it.health,
            "ceiling" => it.ceiling,
            "hunger" => it.hunger,
            "thirst" => it.thirst,
            "fatigue" => it.fatigue,
            "oxygen" => it.oxygen,
            "temperature" => it.temperature,
            "radiation" => it.radiation,
            "toxins" => it.toxins,
            "dead" => it.dead,
        }
    }

    /// Uses up the item with this path ID, which the player carries.
    #[func]
    fn use_item(&mut self, item: GString) -> GString {
        self.act(path_id(&item).map(|item| Command::Use { item }))
    }

    /// Sleeps for a number of time units. How long a sleep can be, the core says.
    #[func]
    fn sleep(&mut self, units: i64) -> GString {
        let units = u64::try_from(units).map_err(|_| "a sleep cannot be negative".to_owned());
        self.act(units.map(|units| Command::Sleep {
            duration: GameTime(units),
        }))
    }
}
