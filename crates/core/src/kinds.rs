//! The kinds that an entity of a setting can have (`docs/adr/0018-assets-of-milestone-2.md`, D7).

use crate::{
    generators::{BuildingKind, LINE_KINDS_MADE, SiteKind},
    lookup::EntityKind,
    record::{BUILDING_KINDS, RecordType, SITE_KINDS},
    setting::Setting,
    transport::{LINE_KINDS, LineKind},
};

impl Setting {
    /// Every kind that an entity of this setting can have, whether or not the world of a game
    /// has one: the sites, the buildings, the container, the item kinds of the packs in the
    /// order of their IDs, the resident, the vehicle of each kind of line that the packs have or
    /// that the generator `line` makes, the animal, if something can live on a body of the
    /// packs or in a realm with generated systems, and the ship, if they have one. Those of
    /// `line` are listed for every setting, also for one whose world can have no generated line.
    pub fn entity_kinds(&self) -> Vec<EntityKind> {
        let items = self.records(RecordType::ItemKind);
        let sites = SITE_KINDS.into_iter().map(EntityKind::Site);
        let buildings = BUILDING_KINDS.into_iter().map(EntityKind::Building);
        let items = items.map(|(id, _)| EntityKind::Item(id.to_owned()));
        let fixed = sites.chain(buildings).chain([EntityKind::Container]);
        let lines = self.records(RecordType::Line);
        let lines: Vec<_> = lines.filter_map(|(id, _)| self.line(id)).collect();
        let vehicles = LINE_KINDS.into_iter();
        let vehicles = vehicles.filter(|kind| {
            let made = LINE_KINDS_MADE.iter().any(|(made, _)| made == kind);
            made || lines.iter().any(|line| line.kind == *kind)
        });
        let rest = [EntityKind::Resident].into_iter();
        let mut bodies = self.records(RecordType::Body);
        let mut realms = self.records(RecordType::Realm);
        let wildlife = bodies.any(|(id, _)| self.habitat(id).is_some())
            || realms.any(|(id, _)| self.system_grid(id).is_some());
        fixed
            .chain(items)
            .chain(rest)
            .chain(vehicles.map(EntityKind::Vehicle))
            .chain(wildlife.then_some(EntityKind::Animal))
            .chain(self.ship().map(|_| EntityKind::Ship))
            .collect()
    }
}

/// Never called: a new kind does not compile until it is added here. Add it to the list above
/// too, or a new kind of site or building to `SITE_KINDS` or `BUILDING_KINDS`.
const _: fn(EntityKind) = |kind| match kind {
    EntityKind::Site(
        SiteKind::Settlement | SiteKind::Ruin | SiteKind::Cave | SiteKind::Wild | SiteKind::Anomaly,
    )
    | EntityKind::Building(
        BuildingKind::House
        | BuildingKind::Workshop
        | BuildingKind::Store
        | BuildingKind::Ruin
        | BuildingKind::Shelter,
    )
    | EntityKind::Container
    | EntityKind::Item(_)
    | EntityKind::Resident
    | EntityKind::Ship
    | EntityKind::Animal
    | EntityKind::Vehicle(
        LineKind::Tram | LineKind::Train | LineKind::Bus | LineKind::Shuttle | LineKind::Ferry,
    ) => {}
};
