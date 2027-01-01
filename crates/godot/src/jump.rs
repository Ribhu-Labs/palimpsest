//! The jumps of the ship, for the page that chooses one (ADR 0016, D15).

use godot::prelude::*;
use palimpsest_core::{command::Command, path_id::PathId};

use crate::{
    Core,
    shared::{answer, path_id},
};

#[godot_api(secondary)]
impl Core {
    /// The bodies of the player's system, in the order of the IDs: an `Array[Dictionary]`, each
    /// with the path ID `id`, the `name` and the `kind` (`star`, `planet` or `moon`).
    #[func]
    fn system_bodies(&self) -> Array<VarDictionary> {
        let bodies = self
            .system_here()
            .map(|system| self.game.system(&system))
            .unwrap_or_default();
        let bodies = bodies.into_iter().map(|body| {
            vdict! {
                "id" => body.id.as_str(),
                "name" => body.name.as_str(),
                "kind" => body.kind.name(),
            }
        });
        bodies.collect()
    }

    /// What a jump of the ship to the body with this path ID takes: a `Dictionary` with the
    /// `time` in time units and the `fuel` in units of the tank.
    #[func]
    fn jump_plan(&self, body: GString) -> Variant {
        answer(path_id(&body).and_then(|body| {
            let plan = self.game.jump_plan(&body);
            let plan = plan.map_err(|error| error.to_string())?;
            Ok::<_, String>(vdict! {
                "time" => plan.time.0.cast_signed(),
                "fuel" => i64::from(plan.fuel),
            })
        }))
    }

    /// Jumps the ship to the body with this path ID.
    #[func]
    fn jump_to(&mut self, body: GString) -> GString {
        self.act(path_id(&body).map(|body| Command::JumpTo { body }))
    }
}

impl Core {
    /// The path ID of the system that the player is in.
    fn system_here(&self) -> Option<PathId> {
        let body = self.game.player().position.body.as_str();
        body.rsplit_once('/')?.0.parse().ok()
    }
}
