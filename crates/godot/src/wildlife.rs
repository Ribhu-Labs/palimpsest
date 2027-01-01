//! The wildlife: the species of a body, and what the client needs to show an animal of one.

use godot::prelude::*;
use palimpsest_core::{
    generators::BodyPlan,
    lookup::{Entity, EntityKind},
};

use crate::{
    Core,
    shared::{answer, path_id},
};

#[godot_api(secondary)]
impl Core {
    /// The species of the body with this path ID, by the `species` that `nearby` gives an animal:
    /// a `Dictionary` of `Dictionary`s, each with `body_plan`, `size` in metres, `proportions`
    /// (a `Vector3` of girth, limb length and head size, each a share of the size) and `colour`,
    /// as `0xRRGGBB`; or a `String` with the reason.
    #[func]
    fn species(&self, body: GString) -> Variant {
        answer(path_id(&body).and_then(|body| {
            let species = self.game.species(&body);
            let species = species.map_err(|error| error.to_string())?;
            let by_name = species.iter().map(|one| {
                let [girth, limb, head] = one.proportions.map(|share| share as f32);
                let traits = vdict! {
                    "body_plan" => one.body_plan.name(),
                    "size" => one.size,
                    "proportions" => Vector3::new(girth, limb, head),
                    "colour" => i64::from(one.colour),
                };
                (one.id.slot().to_variant(), traits.to_variant())
            });
            Ok(by_name.collect::<VarDictionary>())
        }))
    }
}

/// The ID of each part that the animals of a body plan are built from (`docs/pieces.md`).
pub(crate) fn parts() -> impl Iterator<Item = String> {
    BodyPlan::ALL.into_iter().flat_map(|plan| {
        let wing = (plan == BodyPlan::Winged).then_some("wing");
        let parts = ["trunk", "head", "limb"].into_iter().chain(wing);
        parts.map(move |part| format!("animal/{}-{part}", plan.name()))
    })
}

/// The name of the species of an animal: the slot in that of its herd, `herd-<slot>`.
pub(crate) fn species_of(entity: &Entity) -> Option<&str> {
    let herd = (entity.kind == EntityKind::Animal).then(|| entity.parent.slot());
    herd.and_then(|herd| herd.strip_prefix("herd-"))
}
