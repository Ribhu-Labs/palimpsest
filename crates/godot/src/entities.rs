//! The kinds of entity, the entities near the player, and the items that they carry.

use godot::prelude::*;
use palimpsest_core::{
    command::{self, Command},
    lookup::{Entity, EntityKind},
    record::RecordType,
};

use crate::{
    Core,
    shared::{answer, kind, path_id},
    ship::module_kind,
    wildlife,
};

#[godot_api(secondary)]
impl Core {
    /// Every kind that an entity of the setting can have, as `nearby` gives it, and after them
    /// the parts of the body plans, if something can live there, and the module kinds of the
    /// setting as `ship` gives them.
    #[func]
    fn entity_kinds(&self) -> PackedStringArray {
        let kinds = self.game.setting().entity_kinds();
        let lives = kinds.contains(&EntityKind::Animal);
        let parts = lives.then(wildlife::parts).into_iter().flatten();
        let modules = self.game.setting().records(RecordType::ModuleKind);
        let modules = modules.map(|(id, _)| module_kind(id));
        let kinds = kinds.iter().map(kind).chain(parts).chain(modules);
        kinds.map(|it| GString::from(&it)).collect()
    }

    /// What is within `radius` metres of the player, in the order of the IDs: an
    /// `Array[Dictionary]`. Each has the path ID `id`, the `kind`, such as `building/house` or
    /// `item/hand-lamp`, and the `place` from the origin. One that faces somewhere also has
    /// `turn`, a `Quaternion`: the rotation of the node of its piece in the axes of the view. An
    /// animal also has `species`, the key of its species in what `species` gives for the body.
    #[func]
    fn nearby(&self, radius: f64, origin: PackedFloat64Array) -> Variant {
        self.near(radius, &origin, |_| true)
    }

    /// The items that the player can reach, in the form of `nearby`.
    #[func]
    fn in_reach(&self, origin: PackedFloat64Array) -> Variant {
        self.near(command::REACH, &origin, |entity| {
            matches!(entity.kind, EntityKind::Item(_))
        })
    }

    /// The items that the player carries, in the order of the IDs: an `Array[Dictionary]`. Each
    /// has the path ID `id` and the `kind`.
    #[func]
    fn carried(&self) -> Variant {
        let carried = self.game.contents(&self.game.player().id);
        answer(carried.map(|items| {
            let items = items.iter().map(|item| {
                vdict! { "id" => item.id.as_str(), "kind" => kind(&item.kind).as_str() }
            });
            items.collect::<Array<VarDictionary>>()
        }))
    }

    /// Takes the item with this path ID, if the player can reach it.
    #[func]
    fn take(&mut self, item: GString) -> GString {
        self.act(path_id(&item).map(|item| Command::Take { item }))
    }

    /// Puts the item with this path ID, which the player carries, where the player is.
    // Rust keeps the name `drop` for itself.
    #[func(rename = drop)]
    fn drop_item(&mut self, item: GString) -> GString {
        self.act(path_id(&item).map(|item| Command::Drop { item }))
    }
}

impl Core {
    fn near(
        &self,
        radius: f64,
        origin: &PackedFloat64Array,
        wanted: impl Fn(&Entity) -> bool,
    ) -> Variant {
        answer(self.view(origin).and_then(|view| {
            let near = self.game.nearby(radius);
            let near = near.map_err(|error| error.to_string())?;
            let near = near.iter().filter(|entity| wanted(entity)).map(|entity| {
                let mut found = vdict! {
                    "id" => entity.id.as_str(),
                    "kind" => kind(&entity.kind).as_str(),
                    "place" => view.place(entity.position.coordinates),
                };
                if let Some(direction) = entity.direction {
                    found.set("turn", view.rotation(direction));
                }
                if let Some(species) = wildlife::species_of(entity) {
                    found.set("species", species);
                }
                found
            });
            Ok(near.collect::<Array<VarDictionary>>())
        }))
    }
}
