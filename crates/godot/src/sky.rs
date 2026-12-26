//! The sky around the player.

use godot::prelude::*;
use palimpsest_core::{record::RecordType, sky};

use crate::{
    Core,
    shared::{answer, to_godot},
};

#[godot_api(secondary)]
impl Core {
    /// The other bodies of the system as the player sees them, in the order of the IDs, those
    /// below the horizon too: an `Array[Dictionary]`. Each has the path ID `id`, the `kind`
    /// (`star`, `planet` or `moon`), the `direction` as a unit `Vector3`, along the axes of an
    /// origin in the player's region, and the `angular_radius` in radians.
    #[func]
    fn sky(&self) -> Variant {
        let setting = self.game.setting();
        let seen = sky::sky(setting, &self.game.player().position, self.game.time());
        answer(seen.map(|bodies| {
            let bodies = bodies.iter().map(|seen| {
                let record = setting.record(RecordType::Body, seen.body.as_str());
                let kind = record.and_then(|record| record.get("kind")?.as_str());
                vdict! {
                    "id" => seen.body.as_str(),
                    "kind" => kind.unwrap_or_default(),
                    "direction" => to_godot(seen.direction),
                    "angular_radius" => seen.angular_radius,
                }
            });
            bodies.collect::<Array<VarDictionary>>()
        }))
    }
}
