//! The sky around the player.

use godot::prelude::*;
use palimpsest_core::path_id::PathId;

use crate::{
    Core,
    shared::{answer, to_godot},
};

#[godot_api(secondary)]
impl Core {
    /// The other bodies of the system as the player sees them, in the order of the IDs, those
    /// below the horizon too: an `Array[Dictionary]`. Each has the path ID `id`, the `kind`
    /// (`star`, `planet` or `moon`), the `direction` as a unit `Vector3`, along the axes of an
    /// origin at the player, and the `angular_radius` in radians.
    #[func]
    fn sky(&self) -> Variant {
        answer(self.game.sky().map(|seen| {
            let body = self.game.player().position.body.as_str();
            let system = body.rsplit_once('/');
            let system = system.and_then(|(system, _)| system.parse::<PathId>().ok());
            // Once for all of them: each query of a generated system makes it.
            let system = system.map(|system| self.game.system(&system));
            let system = system.unwrap_or_default();
            let bodies = seen.iter().map(|seen| {
                let body = system.iter().find(|body| body.id == seen.body);
                vdict! {
                    "id" => seen.body.as_str(),
                    "kind" => body.map_or("", |body| body.kind.name()),
                    "direction" => to_godot(seen.direction),
                    "angular_radius" => seen.angular_radius,
                }
            });
            bodies.collect::<Array<VarDictionary>>()
        }))
    }
}
