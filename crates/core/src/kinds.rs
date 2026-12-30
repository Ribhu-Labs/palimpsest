//! The kinds that an entity of a setting can have (`docs/adr/0018-assets-of-milestone-2.md`, D7).

use crate::{
    generators::{BuildingKind, SiteKind},
    lookup::EntityKind,
    record::{BUILDING_KINDS, RecordType, SITE_KINDS},
    setting::Setting,
};

impl Setting {
    /// Every kind that an entity of this setting can have, whether or not the world of a game
    /// has one: the sites, the buildings, the container, the item kinds of the packs in the
    /// order of their IDs, and the resident.
    pub fn entity_kinds(&self) -> Vec<EntityKind> {
        let items = self.records(RecordType::ItemKind);
        let sites = SITE_KINDS.into_iter().map(EntityKind::Site);
        let buildings = BUILDING_KINDS.into_iter().map(EntityKind::Building);
        let items = items.map(|(id, _)| EntityKind::Item(id.to_owned()));
        let fixed = sites.chain(buildings).chain([EntityKind::Container]);
        fixed.chain(items).chain([EntityKind::Resident]).collect()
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
    | EntityKind::Resident => {}
};
