//! Teleports and anomalies.

use godot::prelude::*;
use palimpsest_core::{
    command::{self, Command},
    fact::Position,
    generators::SiteKind,
    lookup::{Entity, EntityKind, LookupError},
    record::RecordType,
};

use crate::{
    Core,
    shared::{answer, place},
};

#[godot_api(secondary)]
impl Core {
    /// The names of the anomalies that the player can use where they are, in the order of the IDs: a
    /// `PackedStringArray`.
    #[func]
    fn anomalies_in_reach(&self) -> Variant {
        answer(self.game.nearby(command::ANOMALY_REACH).map(|near| {
            let is_anomaly = |it: &&Entity| matches!(it.kind, EntityKind::Site(SiteKind::Anomaly));
            let names = near
                .iter()
                .filter(is_anomaly)
                .map(|site| self.name(RecordType::Site, site.id.as_str()));
            names.map(GString::from).collect::<PackedStringArray>()
        }))
    }

    /// Places to go to in the realm that the player is in, an `Array[Dictionary]`: first the bodies
    /// of packs that have regions, then the authored sites, both in the order of the IDs. Each has the `name`
    /// and what `teleport` takes, `body` and `position`. A body has no place of its own, so this is
    /// one on its ground at the equator, far from the poles (ADR 0016, M4).
    #[func]
    fn destinations(&self) -> Variant {
        let places = self.places().map_err(|error| error.to_string());
        answer(places.map(|places| {
            let places = places.iter().map(|(name, place)| {
                vdict! {
                    "name" => *name,
                    "body" => place.body.as_str(),
                    "position" => &PackedFloat64Array::from(place.coordinates),
                }
            });
            places.collect::<Array<VarDictionary>>()
        }))
    }

    /// Puts the player on the body with this path ID, at three coordinates like those of
    /// `player_position`.
    #[func]
    fn teleport(&mut self, body: GString, position: PackedFloat64Array) -> GString {
        self.act(place(&body, &position).map(|to| Command::Teleport { to }))
    }

    /// Goes through the anomaly that is in reach. Where there are more, it is the first by ID.
    #[func]
    fn use_anomaly(&mut self) -> GString {
        self.act(Ok(Command::UseAnomaly))
    }
}

impl Core {
    fn places(&self) -> Result<Vec<(&str, Position)>, LookupError> {
        let setting = self.game.setting();
        let here = realm_of(self.game.player().position.body.as_str());
        let ids = |of| {
            setting
                .records(of)
                .filter(|(id, _)| realm_of(id) == here)
                .map(|(id, _)| id)
        };
        let mut places = Vec::new();
        for id in ids(RecordType::Body) {
            let (Some(shape), Ok(body)) = (setting.body(id), id.parse()) else {
                continue;
            };
            let coordinates = [shape.radius, 0.0, 0.0];
            if let Some(ground) = self.game.ground(&Position { body, coordinates })? {
                places.push((self.name(RecordType::Body, id), ground));
            }
        }
        for id in ids(RecordType::Site) {
            let Ok(path) = id.parse() else { continue };
            // A save that somebody edited can have an item with the ID of a site.
            if let Some(site) = self.game.entity(&path)?
                && matches!(site.kind, EntityKind::Site(_))
            {
                places.push((self.name(RecordType::Site, id), site.position));
            }
        }
        Ok(places)
    }
}

/// The first name in the path of anything in the world.
fn realm_of(id: &str) -> Option<&str> {
    id.split('/').nth(1)
}
