//! The ship and its flight.

use godot::prelude::*;
use palimpsest_core::{
    command::Command,
    flight::Input,
    lookup::{EntityKind, LookupError},
    record::RecordType,
    ship::{CELL, SHIP_REACH},
};

use crate::{
    Core,
    shared::{answer, kind, path_id},
};

#[godot_api(secondary)]
impl Core {
    /// Whether the player is aboard the ship: a `bool`.
    #[func]
    fn aboard(&self) -> Variant {
        // Not `Core::ship`, which works out on foot where an unused ship stands.
        answer(self.game.flight().map(|flight| flight.is_some()))
    }

    /// The ship: a `Dictionary` with its path ID `id`, the path ID `body` and the `position`,
    /// three coordinates like those of `player_position`, where it stands or flies, the path ID
    /// of the `site` where it stands, which is empty while it is flown, its `modules`, the IDs of
    /// their kinds in the order of the bays, and its `fuel`. Empty if the game has no ship.
    ///
    /// It also has its `mass` in kg, its `thrust` in newtons and its `fuel_capacity` in units of
    /// fuel, as the core's `ShipState` has them, the `jump_range` in light years, which is not
    /// there without a drive, and the number of its `bays`, 0 where no pack has its record now.
    ///
    /// Its `layout` is an `Array[Dictionary]` with each module in that order: its `kind`, as
    /// `entity_kinds` lists it, its `name`, and its `place` and `size`, both `Vector3`s in metres
    /// along the axes of the node of the ship, whose +X is the ship's left, +Y up and +Z forward.
    /// The `place` is the middle of its base from the place of the ship. A module whose kind no
    /// pack has now has the size zero.
    #[func]
    fn ship(&self) -> Variant {
        answer(self.game.ship().map(|ship| {
            let Some(ship) = ship else {
                return VarDictionary::new();
            };
            let modules = ship.modules.iter().map(GString::from);
            let record = self
                .game
                .setting()
                .record(RecordType::Ship, ship.id.as_str());
            let bays = record.and_then(|record| record.get("bays")?.as_integer());
            let layout = ship.modules.iter().zip(&ship.layout).map(|(id, module)| {
                let [right, forward, up] = module.offset.map(|metres| metres as f32);
                vdict! {
                    "kind" => module_kind(id).as_str(),
                    "name" => self.name(RecordType::ModuleKind, id),
                    "place" => Vector3::new(-right, up, forward),
                    "size" => size(module.size),
                }
            });
            let mut found = vdict! {
                "id" => ship.id.as_str(),
                "body" => ship.position.body.as_str(),
                "position" => &PackedFloat64Array::from(ship.position.coordinates),
                "site" => ship.site.as_ref().map_or("", |site| site.as_str()),
                "modules" => &modules.collect::<PackedStringArray>(),
                "layout" => &layout.collect::<Array<VarDictionary>>(),
                "fuel" => ship.fuel,
                "mass" => ship.mass,
                "thrust" => ship.thrust,
                "fuel_capacity" => ship.fuel_capacity,
                "bays" => bays.unwrap_or(0),
            };
            if let Some(range) = ship.jump_range {
                found.set("jump_range", range);
            }
            found
        }))
    }

    /// The module kinds of the setting, in the order of their IDs: an `Array[Dictionary]`, each
    /// with the `id`, the `name` and the `price`, in the smallest unit of money.
    #[func]
    fn module_kinds(&self) -> Array<VarDictionary> {
        let setting = self.game.setting();
        let kinds = setting.records(RecordType::ModuleKind);
        let kinds = kinds.filter_map(|(id, _)| {
            let kind = setting.module_kind(id)?;
            Some(vdict! { "id" => id, "name" => kind.name.as_str(), "price" => kind.price })
        });
        kinds.collect()
    }

    /// What `refit` with these would give now, as the core's `RefitPlan` has it: a `Dictionary`
    /// with the money `paid` and `returned` and the `balance` that the player then has, the
    /// `mass`, `thrust`, `fuel_capacity` and `jump_range` as `ship` gives them, and whether the
    /// ship `can_take_off` from the body that it stands on. A `String` with the reason where the
    /// refit would be refused.
    #[func]
    fn refit_plan(&self, bay: i64, module: GString) -> Variant {
        answer(bay_number(bay).and_then(|bay| {
            let plan = self.game.refit_plan(bay, &module.to_string());
            let plan = plan.map_err(|error| error.to_string())?;
            let mut found = vdict! {
                "paid" => plan.paid,
                "returned" => plan.returned,
                "balance" => i64::try_from(plan.balance).unwrap_or(i64::MAX),
                "mass" => plan.mass,
                "thrust" => plan.thrust,
                "fuel_capacity" => plan.fuel_capacity,
                "can_take_off" => plan.can_take_off,
            };
            if let Some(range) = plan.jump_range {
                found.set("jump_range", range);
            }
            Ok::<_, String>(found)
        }))
    }

    /// Puts the module kind with this ID in this bay, counted from 0, or takes the module there
    /// out, for an empty `module`.
    #[func]
    fn refit(&mut self, bay: i64, module: GString) -> GString {
        let module = module.to_string();
        self.act(bay_number(bay).map(|bay| Command::Refit { bay, module }))
    }

    /// The box of each module kind of the setting: a `Dictionary` with a `Vector3` by the kind as
    /// `ship` gives it, the size as `ship` gives it.
    #[func]
    fn module_boxes(&self) -> Dictionary<GString, Vector3> {
        let setting = self.game.setting();
        let kinds = setting.records(RecordType::ModuleKind);
        let boxes = kinds.filter_map(|(id, _)| {
            let kind = setting.module_kind(id)?;
            Some((GString::from(&module_kind(id)), size(kind.size)))
        });
        boxes.collect()
    }

    /// Whether the player, while not aboard and on no ride, is within `SHIP_REACH` of the core of
    /// the ship: a `bool`. Whether they can take off there `take_off` says: this does not look at
    /// the weight of the ship.
    #[func]
    fn at_ship(&self) -> Variant {
        // From `nearby`, which is kept until the game changes, and not from `Core::ship` (see
        // `aboard`).
        answer(self.game.flight().and_then(|flight| {
            let near = self.game.nearby(SHIP_REACH)?;
            let ship = near.iter().any(|it| matches!(it.kind, EntityKind::Ship));
            Ok::<_, LookupError>(flight.is_none() && self.game.ride().is_none() && ship)
        }))
    }

    /// Where the ship can land: an `Array[Dictionary]` in the order of the IDs. Each has the path
    /// ID `id`, the `kind` as `nearby` gives it, the `name`, the `position`, three coordinates
    /// on the body of the ship, and the `distance` to it from the player, in metres in a straight
    /// line.
    #[func]
    fn landing_sites(&self) -> Variant {
        answer(self.game.landing_sites().map(|sites| {
            let here = self.game.player().position.coordinates;
            let sites = sites.iter().map(|site| {
                let apart = [0, 1, 2].map(|k| site.position.coordinates[k] - here[k]);
                vdict! {
                    "id" => site.id.as_str(),
                    "kind" => kind(&site.kind).as_str(),
                    "name" => self.name(RecordType::Site, site.id.as_str()),
                    "position" => &PackedFloat64Array::from(site.position.coordinates),
                    "distance" => apart.iter().map(|part| part * part).sum::<f64>().sqrt(),
                }
            });
            sites.collect::<Array<VarDictionary>>()
        }))
    }

    /// Takes off in the ship.
    #[func]
    fn take_off(&mut self) -> GString {
        self.act(Ok(Command::TakeOff))
    }

    /// Lands the ship at the site with this path ID.
    #[func]
    fn land(&mut self, site: GString) -> GString {
        self.act(path_id(&site).map(|site| Command::Land { site }))
    }

    /// What the next steps aboard do with the ship. The numbers of `thrust` and of `turn` are
    /// along and about the ship's own axes right, forward and up, in this order; which way each
    /// turns, and what `assistance` does, is as `flight::Input` of the core says. It stays until
    /// the next call.
    #[func]
    fn set_flight_input(&mut self, thrust: Vector3, turn: Vector3, assistance: bool) {
        let triple = |numbers: Vector3| [numbers.x, numbers.y, numbers.z].map(f64::from);
        self.game.set_flight_input(Input {
            thrust: triple(thrust),
            turn: triple(turn),
            assistance,
        });
    }

    /// The flight of the ship as seen from the origin: a `Dictionary`, empty on foot. It has the
    /// path ID `body` that the ship flies at, the `kind` and the `radius` of that body, the
    /// `velocity` in metres per second, a `Vector3`, and the `attitude`, as the `turn` that
    /// `nearby` gives for the ship, both along the axes of the view, the `height` in metres from
    /// the ground straight under the ship, or from the radius where the body has none, and
    /// whether flight `assistance` is on. It has no `height` where the core has none.
    #[func]
    fn flight(&self, origin: PackedFloat64Array) -> Variant {
        let flight = self.game.flight().map_err(|error| error.to_string());
        answer(flight.and_then(|flight| {
            let Some(flight) = flight else {
                return Ok(VarDictionary::new());
            };
            let view = self.view(&origin)?;
            let mut found = vdict! {
                "body" => flight.body.as_str(),
                "kind" => view.kind.name(),
                "radius" => view.radius,
                "velocity" => view.way(flight.velocity),
                "attitude" => view.rotation(flight.attitude),
                "assistance" => flight.assistance,
            };
            if let Some(height) = flight.height {
                found.set("height", height);
            }
            Ok(found)
        }))
    }
}

/// A bay as the core takes it. A number that no bay can have gets the core's words for one.
fn bay_number(bay: i64) -> Result<u32, String> {
    u32::try_from(bay).map_err(|_| format!("the ship has no bay {bay} to change"))
}

/// The kind of a piece for the module kind with this ID.
pub(crate) fn module_kind(id: &str) -> String {
    format!("module/{id}")
}

/// A size in cells along a ship's right, forward and up as one in metres along the axes of its
/// node.
fn size(cells: [u32; 3]) -> Vector3 {
    let [right, forward, up] = cells.map(|cells| (CELL * f64::from(cells)) as f32);
    Vector3::new(right, up, forward)
}
