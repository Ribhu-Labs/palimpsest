//! The entities of the world, built from the layers when asked for and never stored
//! (`docs/adr/0005-core-api-facts-and-state.md`).

use std::{cell::Cell, collections::BTreeMap, fmt, iter, num::NonZeroU32};

use toml::Value;

use crate::{
    fact::{Place, Position, StoredItem, StoredResident},
    generators::{
        self, Building, BuildingKind, Container, Content, GenerateError, GeneratorSet, Item,
        Params, Resident, Site, SiteKind, Terrain,
    },
    path_id::{Layer, PathId},
    record::{BUILDING_KINDS, RecordType},
    region::Region,
    schedule::{LocalHour, Now},
    setting::{Record, Setting},
    system::Made,
    transport::{KeptLines, LineKind},
    wildlife::ANIMAL_DISTANCE,
};

/// Anything in a region, a site or what is in one, a vehicle of a line that is on the ground, an
/// animal, or the ship.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Entity {
    pub id: PathId,
    pub kind: EntityKind,
    /// What it is directly in: a region, a site, a building or a container, and of a vehicle
    /// its line, of an animal its herd, which is no entity, and of the ship its site, or the
    /// region under it while it is flown. That of an
    /// item that the player carries is the player, that of one in the air
    /// is the region under it, and that of a promoted item whose region the world no longer has
    /// is the body. A landed ship whose site the world no longer has is in the region of that
    /// site, and the ship is in the body where the world has no region for it. That of a resident
    /// is their home or the building they work in, or the site when they are on the way between
    /// the two.
    pub parent: PathId,
    /// On the ground, but for an item in the air, a flier that acts and the ship while it is flown,
    /// which is where the player is. That of a site or a building is its centre.
    /// An item that the player dropped is where it was dropped, one that they threw is where it
    /// landed, or where its flight has brought it, and one that they carry is where they are. A
    /// resident is where their schedule puts them at the time of the query: at the centre of a
    /// building, or on the straight line between two. A vehicle is where its timetable puts it
    /// then, but for one of a suspended line, which finishes its run and stays at that end
    /// (ADR 0021, D43), and an animal where it has roamed to, or, while it acts, where it has gone.
    pub position: Position,
    /// Which way it faces: the unit quaternion `[x, y, z, w]` that turns its own axes, right,
    /// forward and up, onto those of its body, as
    /// [`Motion::attitude`](crate::flight::Motion::attitude) does. `None` for what has no
    /// direction: all but the ship, the animals and the vehicles. That of the ship that is flown
    /// is its attitude. A landed one is level on the plane of its site, or where it stands if the
    /// world no longer has the site. An animal is level where it is and faces the way that it
    /// goes, and a hunter that acts faces the player. Another animal that stands still faces as it
    /// did if it acts, and a way of its own if it only roams. A vehicle is level where it is and
    /// faces the way that it goes, and while it waits at a stop the way that it will leave.
    pub direction: Option<[f64; 4]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntityKind {
    Site(SiteKind),
    Building(BuildingKind),
    Container,
    /// The name of its item kind.
    Item(String),
    Resident,
    /// A vehicle of a line of the transport network.
    Vehicle(LineKind),
    /// The ship, which stands at a site or is flown. [`Entity::parent`] says what it is in.
    Ship,
    /// An individual of a herd ([`wildlife`](crate::wildlife)).
    Animal,
}

/// Why a query has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LookupError {
    /// The radius reaches more than [`MOST_REGIONS`] regions.
    TooWide,
    Generate(GenerateError),
}

impl fmt::Display for LookupError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::TooWide => write!(f, "the radius reaches more than {MOST_REGIONS} regions"),
            Self::Generate(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for LookupError {}

impl From<GenerateError> for LookupError {
    fn from(error: GenerateError) -> Self {
        Self::Generate(error)
    }
}

/// The most regions that one query reads.
pub const MOST_REGIONS: u64 = 1_000;

/// What the layers of one game are made from.
pub(crate) struct World<'a> {
    pub setting: &'a Setting,
    pub generators: &'a GeneratorSet,
    pub seed: u64,
    /// The generated bodies made last, for as long as this is there.
    pub made: Made,
    /// Where a view of a [`Core`](crate::command::Core) has the generated lines that the core keeps.
    pub kept_lines: Option<&'a KeptLines>,
}

impl<'a> World<'a> {
    pub fn new(setting: &'a Setting, generators: &'a GeneratorSet, seed: u64) -> Self {
        Self {
            setting,
            generators,
            seed,
            made: Made::default(),
            kept_lines: None,
        }
    }
}

/// No generator puts anything farther than this from the centre of its site, in metres.
/// A settlement is the largest: three rows of four lots, each 24 m wide.
const SITE_REACH: f64 = 60.0;

/// An entity as generators and packs give it, before it is put on the ground.
pub(crate) struct InSite {
    id: PathId,
    pub(crate) kind: EntityKind,
    parent: PathId,
    /// In metres from the centre of its site.
    place: [f64; 2],
    /// How large a building is along each axis. Zero for anything else.
    footprint: [f64; 2],
}

/// The ground of one body.
pub(crate) struct Ground {
    pub(crate) body: PathId,
    pub(crate) radius: f64,
    pub(crate) region_grid: NonZeroU32,
    terrain: Terrain,
}

impl Ground {
    /// How far the ground is from the centre of the body along the unit vector `direction`.
    pub fn radius_at(&self, direction: [f64; 3]) -> f64 {
        self.radius + self.terrain.height(direction)
    }

    /// Where the unit vector `direction` meets the ground.
    pub(crate) fn at(&self, direction: [f64; 3]) -> Position {
        let height = self.radius_at(direction);
        Position {
            body: self.body.clone(),
            coordinates: direction.map(|x| x * height),
        }
    }

    /// Where a place on the plane of `site` is on the ground.
    fn on_site(&self, site: &Site, [a, b]: [f64; 2]) -> Position {
        let (up, [first, second]) = (site.direction, plane(site));
        let point = [0, 1, 2].map(|k| up[k] * self.radius + first[k] * a + second[k] * b);
        self.at(unit(point))
    }

    /// Puts an entity of `site` on the ground. Its place is on the plane of the site.
    fn place(&self, site: &Site, made: InSite) -> Entity {
        Entity {
            position: self.on_site(site, made.place),
            id: made.id,
            kind: made.kind,
            parent: made.parent,
            direction: None,
        }
    }

    /// The place on the plane of `site` that [`Ground::place`] puts on the ground in this
    /// direction, or above or below it. `None` if there is none: it is round the body.
    fn on_plane(&self, site: &Site, direction: [f64; 3]) -> Option<[f64; 2]> {
        let along = dot(direction, site.direction);
        let axes = plane(site);
        (along > 0.0).then(|| axes.map(|axis| dot(direction, axis) * self.radius / along))
    }
}

/// The axes of the plane that touches the reference sphere at the centre of a site. The
/// first one points the way that `i` of the region grows. The second is a quarter turn to
/// the left of it, seen from above.
pub(crate) fn plane(site: &Site) -> [[f64; 3]; 2] {
    plane_at(site.direction)
}

/// [`plane`] where the unit vector `up` points away from the body.
pub(crate) fn plane_at(up: [f64; 3]) -> [[f64; 3]; 2] {
    // The face looks along this axis, and `i` counts along the next one.
    let axis = usize::from(Region::at(up, NonZeroU32::MIN).face / 2);
    let mut first = up.map(|x| -x * up[(axis + 1) % 3]);
    first[(axis + 1) % 3] += 1.0;
    let first = unit(first);
    let second = [0, 1, 2].map(|k| {
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        up[a] * first[b] - up[b] * first[a]
    });
    [first, second]
}

impl World<'_> {
    /// `None` if there is no such body, or if it has no regions.
    pub fn ground(&self, body: &PathId) -> Result<Option<Ground>, GenerateError> {
        let Some(shape) = self.bodies().try_shape(body)? else {
            return Ok(None);
        };
        let params = Params::Terrain {
            body: shape,
            params: self.setting.generator_params().terrain.clone(),
        };
        let Content::Terrain(terrain) = self.generators.generate(self.seed, body, &params)? else {
            unreachable!("the terrain generator makes terrain");
        };
        Ok(Some(Ground {
            body: body.clone(),
            radius: shape.radius,
            region_grid: shape.region_grid,
            terrain,
        }))
    }

    /// The ground above or below a position. `None` if there is no such place, or if the
    /// ground is too far from the centre of the body for a number.
    pub fn on_ground(&self, position: &Position) -> Result<Option<Position>, GenerateError> {
        let ground = self.ground(&position.body)?;
        let place = ground.map(|ground| ground.at(unit(position.coordinates)));
        Ok(place.filter(|place| self.region(place).is_some()))
    }

    /// The region that a position is in. `None` if there is no such place.
    pub fn region(&self, position: &Position) -> Option<Region> {
        let grid = self.bodies().shape(&position.body)?.region_grid;
        let place = position.coordinates;
        has_direction(place).then(|| Region::at(place, grid))
    }

    /// The ID of the region that a position is in, as [`World::region`] has it.
    pub fn region_id(&self, position: &Position) -> Option<PathId> {
        let region = self.region(position)?;
        position.body.child(&region.slot()).ok()
    }

    /// What a thing that lies at `position` is directly in: the building there, or else the
    /// site, or else the region. `None` if there is no such place.
    pub fn parent_at(&self, position: &Position) -> Result<Option<PathId>, LookupError> {
        let Some(region) = self.region_id(position) else {
            return Ok(None);
        };
        Ok(Some(self.building_or_site(position)?.unwrap_or(region)))
    }

    /// The entity with this ID. No two have the same.
    pub fn entity(&self, id: &PathId, now: Now) -> Result<Option<Entity>, GenerateError> {
        if let Some(vehicle) = self.vehicle_with_id(id, now)? {
            return Ok(Some(vehicle));
        }
        if let Some(animal) = self.animal_with_id(id, now)? {
            return Ok(Some(animal));
        }
        let inside = |ground: &Ground, site: &Site| {
            self.with_residents(ground, site, now, |resident| resident.id == *id)
        };
        Ok(self.at_path(id, inside, |made| made.id == *id)?.pop())
    }

    /// Everything that is directly in the region, site, building, container or line with this
    /// ID, but for the ship, which [`crate::command::Core::contents`] adds.
    pub fn contents(&self, id: &PathId, now: Now) -> Result<Vec<Entity>, GenerateError> {
        let inside = |ground: &Ground, site: &Site| {
            let can_be = |r: &Resident| [&site.id, &r.home, &r.work].contains(&id);
            self.with_residents(ground, site, now, can_be)
        };
        let mut found = self.at_path(id, inside, |made| made.parent == *id)?;
        found.extend(self.vehicles_of(id, now)?);
        Ok(found)
    }

    /// The `wanted` ones of the sites of a region, if `id` is that of a region, or else of a
    /// site and all that `inside` says is in it, if `id` is that of the site or of something in
    /// it.
    ///
    /// Goes from the top down: a body of the game, a region of its grid, a site that is
    /// in the region, and then what is in the site. So a generator only runs for a parent
    /// that is in the world (ADR 0003, D2).
    fn at_path(
        &self,
        id: &PathId,
        inside: impl Fn(&Ground, &Site) -> Result<Vec<InSite>, GenerateError>,
        wanted: impl Fn(&InSite) -> bool,
    ) -> Result<Vec<Entity>, GenerateError> {
        let Some((body, region, slot)) = way(id) else {
            return Ok(Vec::new());
        };
        let Some(ground) = self.ground(&self.bodies().id_at(body)?)? else {
            return Ok(Vec::new());
        };
        let Some(region) = Region::from_slot(region, ground.region_grid) else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for site in self.sites(&ground, region)? {
            let made = match slot {
                None => vec![site_itself(&site)?],
                Some(slot) if site.id.slot() == slot => inside(&ground, &site)?,
                Some(_) => continue,
            };
            let made = made.into_iter().filter(&wanted);
            found.extend(made.map(|made| ground.place(&site, made)));
        }
        Ok(found)
    }

    /// Everything within `radius` of `from` that is made, runs or roams there, in no given
    /// order: [`crate::command::Core::nearby`] sorts it with what is stored. Of the animals
    /// only those that [`crate::wildlife::MOST_ANIMALS`] and [`ANIMAL_DISTANCE`] allow.
    pub fn nearby(
        &self,
        from: &Position,
        radius: f64,
        now: Now,
    ) -> Result<Vec<Entity>, LookupError> {
        let ground = self.ground(&from.body)?;
        let Some(ground) = ground.filter(|_| radius >= 0.0) else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        let near = |e: &Entity| within(&e.position, from, radius);
        for site in self.sites_near(&ground, from.coordinates, radius)? {
            let made = self
                .with_residents(&ground, &site, now, |_| true)?
                .into_iter();
            found.extend(made.map(|made| ground.place(&site, made)).filter(near));
        }
        let vehicles = self.vehicles_near(&ground, now)?.into_iter();
        found.extend(vehicles.filter(near));
        let animals = self.animals_near(&ground, from.coordinates, ANIMAL_DISTANCE, now)?;
        let close = |e: &Entity| near(e) && within(&e.position, from, ANIMAL_DISTANCE);
        found.extend(animals.into_iter().filter(close));
        Ok(found)
    }

    /// The place on the ground at `place` on the plane of the site with this ID, in metres from
    /// its centre. `None` if the world has no such site, or the ground there is no place.
    pub fn on_site(&self, id: &PathId, place: [f64; 2]) -> Result<Option<Position>, GenerateError> {
        let Some((body, region, Some(_))) = way(id) else {
            return Ok(None);
        };
        let Some(ground) = self.ground(&self.bodies().id_at(body)?)? else {
            return Ok(None);
        };
        let Some(region) = Region::from_slot(region, ground.region_grid) else {
            return Ok(None);
        };
        let sites = self.sites(&ground, region)?;
        let found = sites.iter().find(|site| site.id == *id);
        let position = found.map(|site| ground.on_site(site, place));
        Ok(position.filter(|position| self.region(position).is_some()))
    }

    /// The authored sites of the body of `from`, and the sites of the region that it is over,
    /// each once, in the order of their IDs.
    pub fn sites_to_land_at(&self, from: &Position) -> Result<Vec<Entity>, GenerateError> {
        let Some(ground) = self.ground(&from.body)? else {
            return Ok(Vec::new());
        };
        let Some(region) = self.region(from) else {
            return Ok(Vec::new());
        };
        let mut sites = self.sites(&ground, region)?;
        let prefix = format!("{}/", ground.body);
        for (id, _) in self.setting.records(RecordType::Site) {
            if id.starts_with(&prefix) {
                let site = self.setting.site(id);
                sites.push(site.expect("checked when the setting loaded"));
            }
        }
        // An authored site of the region is there twice.
        sites.sort_by(|a, b| a.id.cmp(&b.id));
        sites.dedup_by(|a, b| a.id == b.id);
        let entity = |site: &Site| Ok(ground.place(site, site_itself(site)?));
        sites.iter().map(entity).collect()
    }

    /// The building that a position is in, or else the site. How high it is does not matter,
    /// as it does not for the region. A site reaches as far as a generator can put a thing in
    /// it, whoever made it. Where several overlap, it is the one whose ID comes first.
    pub fn building_or_site(&self, position: &Position) -> Result<Option<PathId>, LookupError> {
        let [building, site] = self.around(position)?;
        Ok(building.or(site))
    }

    /// Whether a position is in a building, as [`World::building_or_site`] has it. Where the
    /// lookup cannot tell, it is in none.
    pub(crate) fn in_building(&self, position: &Position) -> bool {
        matches!(self.around(position), Ok([Some(_), _]))
    }

    /// The building and the site that a position is in, each the one whose ID comes first.
    fn around(&self, position: &Position) -> Result<[Option<PathId>; 2], LookupError> {
        let Some(ground) = self.ground(&position.body)? else {
            return Ok([None, None]);
        };
        let direction = unit(position.coordinates);
        let (mut buildings, mut sites) = (Vec::new(), Vec::new());
        for site in self.sites_near(&ground, direction, 0.0)? {
            let Some(here) = ground.on_plane(&site, direction) else {
                continue;
            };
            let reaches = here[0] * here[0] + here[1] * here[1] <= SITE_REACH * SITE_REACH;
            // A generator puts nothing farther than that, so a live step that asks need not run
            // it for a site that is.
            if !reaches && site.id.layer() == Layer::Gen {
                continue;
            }
            for made in self.in_site(&site)? {
                let covers = |k: usize| (here[k] - made.place[k]).abs() <= made.footprint[k] / 2.0;
                if matches!(made.kind, EntityKind::Building(_)) && covers(0) && covers(1) {
                    buildings.push(made.id);
                }
            }
            if reaches {
                sites.push(site.id);
            }
        }
        Ok([buildings.into_iter().min(), sites.into_iter().min()])
    }

    /// Every site that can have something within `radius` of `from`, and some more.
    fn sites_near(
        &self,
        ground: &Ground,
        from: [f64; 3],
        radius: f64,
    ) -> Result<Vec<Site>, LookupError> {
        let mut found = Vec::new();
        for region in regions_near(ground, from, radius)? {
            let sites = self.sites(ground, region)?.into_iter();
            found.extend(sites.filter(|site| site.id.layer() == Layer::Gen));
        }
        // A pack can put a thing any distance from the centre of its site.
        // shortcut: this gives every authored site of the body, and for each its caller
        // reads every authored building and item; index them when a setting has thousands.
        let prefix = format!("{}/", ground.body);
        for (id, _) in self.setting.records(RecordType::Site) {
            if id.starts_with(&prefix) {
                let site = self.setting.site(id);
                found.push(site.expect("checked when the setting loaded"));
            }
        }
        Ok(found)
    }

    /// The sites that are in the world in a region of the body's grid.
    pub(crate) fn sites(
        &self,
        ground: &Ground,
        region: Region,
    ) -> Result<Vec<Site>, GenerateError> {
        let shape = generators::Body {
            radius: ground.radius,
            region_grid: ground.region_grid,
        };
        let chances = self.bodies().region_chances(&ground.body)?;
        self.setting.sites_on(
            self.generators,
            self.seed,
            &ground.body,
            shape,
            chances,
            region,
        )
    }

    /// What [`World::in_site`] gives, and of the residents of a generated settlement those
    /// that are `wanted`, where their schedules have them.
    fn with_residents(
        &self,
        ground: &Ground,
        site: &Site,
        now: Now,
        wanted: impl Fn(&Resident) -> bool,
    ) -> Result<Vec<InSite>, GenerateError> {
        let mut found = self.in_site(site)?;
        let places = found.iter().filter_map(|made| match made.kind {
            EntityKind::Building(_) => Some((made.id.clone(), made.place)),
            _ => None,
        });
        let places: BTreeMap<_, _> = places.collect();
        let residents = self.residents(site, &found)?;
        // The killed are gone: nothing is evaluated for them (ADR 0022, C7).
        let alive = |resident: &Resident| !now.kills.dead.contains_key(&resident.id);
        let mut residents = residents
            .into_iter()
            .filter(wanted)
            .filter(alive)
            .peekable();
        if residents.peek().is_none() {
            return Ok(found);
        }
        let hour = LocalHour::at(self.bodies(), &ground.body, site.direction, now);
        found.extend(residents.filter_map(|resident| {
            // Nobody lives or works in a building that is not there.
            let (home, work) = (places.get(&resident.home)?, places.get(&resident.work)?);
            let (building, place) = hour.place(&resident, *home, *work);
            Some(InSite {
                parent: building.unwrap_or(&site.id).clone(),
                kind: EntityKind::Resident,
                place,
                footprint: [0.0; 2],
                id: resident.id,
            })
        }));
        Ok(found)
    }

    /// The residents that the generator gives a site, from what [`World::in_site`] gives of it:
    /// only a generated settlement has any.
    fn residents(&self, site: &Site, found: &[InSite]) -> Result<Vec<Resident>, GenerateError> {
        if site.id.layer() == Layer::Auth || site.kind != SiteKind::Settlement {
            return Ok(Vec::new());
        }
        let buildings = found.iter().filter_map(|made| match made.kind {
            EntityKind::Building(kind) => Some((made.id.clone(), kind)),
            _ => None,
        });
        let params = Params::Resident {
            buildings: buildings.collect(),
            params: self.setting.generator_params().resident.clone(),
        };
        let made = self.generators.generate(self.seed, &site.id, &params)?;
        let Content::Resident(mut residents) = made else {
            unreachable!("the resident generator makes residents");
        };
        // A kill copies what one has into the save, and a load refuses what none can have.
        residents.retain(|one| StoredResident::from(one).fits(&one.id));
        Ok(residents)
    }

    /// The resident with this ID as the generator gives them, which a kill copies into the save.
    /// `None` for what is no resident.
    pub fn resident(&self, id: &PathId) -> Result<Option<StoredResident>, GenerateError> {
        let found = Cell::new(None);
        let inside = |_: &Ground, site: &Site| {
            let residents = self.residents(site, &self.in_site(site)?)?;
            let one = residents.into_iter().find(|one| one.id == *id);
            found.set(one.as_ref().map(StoredResident::from));
            Ok(Vec::new())
        };
        self.at_path(id, inside, |_| false)?;
        Ok(found.into_inner())
    }

    /// A site that is in the world, and everything in it but its residents: what packs put in
    /// an authored one, and what the generator puts in a generated one.
    pub(crate) fn in_site(&self, site: &Site) -> Result<Vec<InSite>, GenerateError> {
        let mut found = vec![site_itself(site)?];
        if site.id.layer() == Layer::Auth {
            let prefix = format!("{}/", site.id);
            for record_type in [RecordType::Building, RecordType::Item] {
                let records = self.setting.records(record_type);
                for (id, record) in records.filter(|(id, _)| id.starts_with(&prefix)) {
                    let made = authored(record_type, id, record);
                    found.push(made.expect("checked when the setting loaded"));
                }
            }
            return Ok(found);
        }
        let buildings = self
            .setting
            .buildings(self.generators, self.seed, &site.id, site.kind)?;
        let thing = |parent: &PathId, id, kind, place| InSite {
            id,
            kind,
            parent: parent.clone(),
            place,
            footprint: [0.0; 2],
        };
        let item = |parent: &PathId, item: Item| {
            thing(parent, item.id, EntityKind::Item(item.kind), item.position)
        };
        for building in buildings {
            let Building { id, items, .. } = building;
            for container in building.containers {
                let Container { id: inside, .. } = container;
                found.extend(container.items.into_iter().map(|i| item(&inside, i)));
                let kind = EntityKind::Container;
                found.push(thing(&id, inside, kind, container.position));
            }
            found.extend(items.into_iter().map(|i| item(&id, i)));
            let kind = EntityKind::Building(building.kind);
            found.push(InSite {
                footprint: building.footprint,
                ..thing(&site.id, id, kind, building.position)
            });
        }
        Ok(found)
    }
}

/// What promoted items are in now, for one query or one load (`docs/adr/0006-save-format.md`, W7).
pub(crate) struct Parents<'a> {
    /// By the parent and the body that the save has.
    known: BTreeMap<(&'a PathId, &'a PathId), PathId>,
}

impl<'a> Parents<'a> {
    /// Works them out in the order of their sites, and holds one site at a time: a save can name
    /// hundreds of thousands (ADR 0006, "Limits").
    pub fn new(
        world: &World,
        items: impl Iterator<Item = &'a StoredItem>,
    ) -> Result<Self, GenerateError> {
        let places = items.filter_map(|item| match &item.place {
            Place::In { parent, position } => Some((parent, &position.body)),
            Place::Carried => None,
        });
        let mut places: Vec<_> = places.collect();
        // Many items can lie in one building.
        places.sort();
        places.dedup();
        // Those on a body that the game has. An error of a generator is not a body that is gone.
        let there = places.into_iter().filter_map(|place| {
            let found = world.bodies().find(place.1).transpose()?;
            Some(found.map(|_| place))
        });
        let mut places = there.collect::<Result<Vec<_>, _>>()?;
        // Not the order of the IDs: there `site-1-a` is between `site-1` and `site-1/hut`.
        places.sort_by_key(|(parent, _)| way(parent));

        let mut known = BTreeMap::new();
        // Of the parent before: its way, the ground of its body, its region, the sites there, and
        // what is in its site.
        let (mut last, mut ground, mut region) = (None, None, None);
        let (mut sites, mut things) = (Vec::new(), Vec::new());
        for (parent, body) in places {
            let way = way(parent);
            let is_new_body = way.map(|w| w.0) != last.map(|w: Way| w.0);
            let is_new_region = is_new_body || way.map(|w| w.1) != last.map(|w| w.1);
            if is_new_body {
                ground = match way {
                    Some((body, ..)) => world.ground(&world.bodies().id_at(body)?)?,
                    None => None,
                };
            }
            if is_new_region {
                (region, sites) = (None, Vec::new());
                if let (Some((_, slot, _)), Some(ground)) = (way, &ground) {
                    region = Region::from_slot(slot, ground.region_grid);
                    if let Some(region) = region {
                        sites = world.sites(ground, region)?;
                    }
                }
            }
            if way != last {
                things.clear();
                let slot = way.and_then(|w| w.2);
                for site in sites.iter().filter(|site| Some(site.id.slot()) == slot) {
                    // Nothing is in an item. A resident is not looked at, so nothing is in one
                    // either.
                    let made = world.in_site(site)?.into_iter();
                    let made = made.filter(|made| !matches!(made.kind, EntityKind::Item(_)));
                    things.extend(made.map(|made| made.id));
                }
                things.sort();
                last = way;
            }
            let step = nearest(parent, &things).cloned();
            let region = region.filter(|_| way.is_some_and(|w| w.0 == body.path()));
            let now = step.or_else(|| body.child(&region?.slot()).ok());
            known.insert((parent, body), now.unwrap_or_else(|| body.clone()));
        }
        Ok(Self { known })
    }

    /// What one of the items, or the ship, is in now whose `Place::In` has `parent` and a
    /// position on `body`: the nearest step of the ID of `parent` that is in the world, itself
    /// included, or else the body. `None` if the game has no such body.
    pub fn now(&self, parent: &PathId, body: &PathId) -> Option<PathId> {
        self.known.get(&(parent, body)).cloned()
    }
}

/// The longest step of `id` that is among `things`, which are in order.
fn nearest<'a>(id: &PathId, things: &'a [PathId]) -> Option<&'a PathId> {
    let mut steps = iter::successors(Some(id.as_str()), |step| Some(step.rsplit_once('/')?.0));
    steps.find_map(|step| {
        let at = things.binary_search_by(|thing| thing.as_str().cmp(step));
        Some(&things[at.ok()?])
    })
}

/// The path of a body, the slot of a region, and the slot of a site if there is one.
pub(crate) type Way<'a> = (&'a str, &'a str, Option<&'a str>);

/// The way to a region or to anything in one, from its ID. `None` for an ID above the regions: a
/// body is directly under a system, and that under a realm.
pub(crate) fn way(id: &PathId) -> Option<Way<'_>> {
    let path = id.path();
    let (end, _) = path.match_indices('/').nth(2)?;
    let mut slots = path[end + 1..].split('/');
    Some((&path[..end], slots.next()?, slots.next()))
}

/// Whether `step` is `path` or a step above it. Both are IDs, or both are paths of IDs.
pub(crate) fn is_step(step: &str, path: &str) -> bool {
    let below = path.strip_prefix(step);
    below.is_some_and(|below| below.is_empty() || below.starts_with('/'))
}

/// A site as a thing in its region.
fn site_itself(site: &Site) -> Result<InSite, GenerateError> {
    let (region, _) = site.id.path().rsplit_once('/').unwrap_or_default();
    Ok(InSite {
        id: site.id.clone(),
        kind: EntityKind::Site(site.kind),
        // A region has no record, so its ID is always a generated one.
        parent: PathId::new(Layer::Gen, region)?,
        place: [0.0; 2],
        footprint: [0.0; 2],
    })
}

/// A building or an item of a pack.
fn authored(record_type: RecordType, id: &str, record: &Record) -> Option<InSite> {
    let kind = record.get("kind").and_then(Value::as_str)?;
    let kind = if record_type == RecordType::Building {
        EntityKind::Building(BUILDING_KINDS.into_iter().find(|k| k.name() == kind)?)
    } else {
        EntityKind::Item(kind.to_owned())
    };
    Some(InSite {
        id: id.parse().ok()?,
        kind,
        parent: id.rsplit_once('/')?.0.parse().ok()?,
        place: record.floats("position")?,
        footprint: record.floats("footprint").unwrap_or_default(),
    })
}

/// Every region whose generated sites can hold something within `radius` of `from`, and
/// some more. It is worked out from the angle between two directions from the centre of
/// the body, so how high anything is does not matter.
pub(crate) fn regions_near(
    ground: &Ground,
    from: [f64; 3],
    radius: f64,
) -> Result<Vec<Region>, LookupError> {
    // On its own face, a unit vector has at least this along the axis: 1 / sqrt(3).
    const LEAST: f64 = 0.577;
    let middle = unit(from);
    // The site's centre can be this much farther.
    let reach = reach(radius, length(from)) + SITE_REACH / ground.radius;

    let (mut regions, mut count) = (Vec::new(), 0);
    for face in 0..6 {
        let axis = usize::from(face / 2);
        let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
        let (near, far) = (sign * middle[axis] - reach, sign * middle[axis] + reach);
        if far < LEAST {
            continue;
        }
        let near = if near > LEAST { near } else { LEAST };
        // The region at the lowest (-1) or the highest (1) `i` and `j` within reach.
        let corner = |end: f64| {
            let mut direction = [sign; 3];
            for side in [(axis + 1) % 3, (axis + 2) % 3] {
                let edge = middle[side] + end * reach;
                let across = edge / if edge * end > 0.0 { near } else { far };
                // Just inside the face, whose edge can count as another face.
                let most = 1.0 - f64::EPSILON;
                direction[side] = if across > most {
                    most
                } else if across < -most {
                    -most
                } else {
                    across
                };
            }
            Region::at(direction, ground.region_grid)
        };
        let (low, high) = (corner(-1.0), corner(1.0));
        count += u64::from(high.i - low.i + 1) * u64::from(high.j - low.j + 1);
        if count > MOST_REGIONS {
            return Err(LookupError::TooWide);
        }
        for i in low.i..=high.i {
            regions.extend((low.j..=high.j).map(|j| Region { face, i, j }));
        }
    }
    Ok(regions)
}

/// How far from the direction of a place, as unit vectors, a direction can be that a sphere of
/// `radius` around the place covers, if the place is `from` from the centre of its body. If the
/// centre is in the sphere, that is every direction, and no two unit vectors are more than 2
/// apart.
pub(crate) fn reach(radius: f64, from: f64) -> f64 {
    let sine = radius / from;
    if sine < 1.0 {
        sine * (2.0 / (1.0 + (1.0 - sine * sine).sqrt())).sqrt()
    } else {
        2.0
    }
}

pub(crate) fn length(vector: [f64; 3]) -> f64 {
    let [x, y, z] = vector;
    (x * x + y * y + z * z).sqrt()
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether a direction leads from the centre of a body to this place: none does to the centre.
pub(crate) fn has_direction(place: [f64; 3]) -> bool {
    place.iter().all(|x| x.is_finite()) && place != [0.0; 3]
}

/// Whether two positions are on one body and at most `radius` metres apart, in a straight line.
pub fn within(a: &Position, b: &Position, radius: f64) -> bool {
    let apart = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
    a.body == b.body && length(apart) <= radius
}

/// The unit vector in the direction of `vector`, which is not zero.
pub(crate) fn unit(vector: [f64; 3]) -> [f64; 3] {
    // The square of a very large or a very small number is no number of use.
    let most = vector
        .iter()
        .fold(0.0, |most, x| if x.abs() > most { x.abs() } else { most });
    let vector = vector.map(|x| x / most);
    let length = length(vector);
    vector.map(|x| x / length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{collection::vec, prelude::*, sample::Index};
    use std::{path::Path, sync::LazyLock};

    const MOON: &str = "auth:/rim/lode/pebble";
    const OTHER_MOON: &str = "auth:/rim/lode/pebble-2";

    /// The setting of the sample save, with an authored site whose slot starts like that of its
    /// neighbour, and a body without regions.
    static SETTING: LazyLock<Setting> = LazyLock::new(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1");
        let records = include_str!("../tests/fixtures/saves/v1/pack/records/world.toml");
        let more = r#"
[[body]]
id = "auth:/rim/lode/sun"
name = "Sun"
kind = "star"
radius = 1.0e6

[[site]]
id = "auth:/rim/lode/pebble/r0-3-3/site-1-a"
name = "Upper camp"
kind = "ruin"
position = [0.2, 0.2]

[[building]]
id = "auth:/rim/lode/pebble/r0-3-3/site-1-a/hut"
kind = "ruin"
position = [3.0, -2.0]
footprint = [6.0, 4.0]
"#;
        let text = format!("{records}{more}");
        let path = root.join("setting.toml");
        let setting = Setting::load_with_text(&path, "pack", "records/world.toml", &text);
        setting.unwrap_or_else(|e| panic!("{e}"))
    });

    fn world(generators: &GeneratorSet) -> World<'_> {
        World::new(&SETTING, generators, 7)
    }

    /// Issue 298: where the chances of a generated body are not those of the setting, a site has
    /// one kind, whether its region or its ID is asked.
    #[test]
    fn a_site_of_a_harsh_generated_body_is_the_same_by_its_id_as_in_its_region() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = root.join("tests/fixtures/saves/v1-generated/setting.toml");
        let setting = Setting::load(&path).unwrap_or_else(|e| panic!("{e}"));
        let generators = GeneratorSet::standard();
        let world = World::new(&setting, &generators, 7);
        // A moon of this setting at seed 7, without air at 441 K.
        let moon = "gen:/rim/s0-1/planet-1-moon-1".parse().unwrap();
        let ground = world.ground(&moon).unwrap().unwrap();
        for i in 0..50 {
            let region = Region { face: 0, i, j: 0 };
            for site in world.sites(&ground, region).unwrap() {
                let found = world.site_with_id(&site.id).unwrap();
                assert_eq!(found, Some((ground.body.clone(), site)));
            }
        }
    }

    /// The IDs that the parents are made from: all that is in some regions of the two moons, these
    /// regions, and what is above them or in no world.
    static IDS: LazyLock<Vec<PathId>> = LazyLock::new(|| {
        let generators = GeneratorSet::standard();
        let world = world(&generators);
        let others = [
            "auth:/rim",
            "auth:/rim/lode",
            MOON,
            OTHER_MOON,
            "gen:/rim/lode/sun/r0-0-0/site-1/house-1",
            "gen:/rim/lode/gone/r0-0-0/site-1/house-1",
            "gen:/rim/lode/pebble/r0-5-0/site-1",
        ];
        let mut ids: Vec<PathId> = others.map(|id| id.parse().unwrap()).to_vec();
        for body in [MOON, OTHER_MOON] {
            let ground = world.ground(&body.parse().unwrap()).unwrap().unwrap();
            for slot in ["r5-0-2", "r0-3-3", "r1-2-2"] {
                ids.push(ground.body.child(slot).unwrap());
                let region = Region::from_slot(slot, ground.region_grid).unwrap();
                for site in world.sites(&ground, region).unwrap() {
                    ids.extend(world.in_site(&site).unwrap().into_iter().map(|e| e.id));
                }
            }
        }
        ids
    });

    /// An ID from [`IDS`], changed, and the body that the item lies on: that of the ID, or any.
    fn any_place() -> impl Strategy<Value = (PathId, PathId)> {
        let bodies = [
            MOON,
            OTHER_MOON,
            "auth:/rim/lode/sun",
            "auth:/rim/lode/gone",
        ];
        let other = prop::option::weighted(0.2, prop::sample::select(bodies.to_vec()));
        let edits = vec(0..5_u8, 0..=2);
        (any::<Index>(), edits, other).prop_map(|(at, edits, other)| {
            let mut id = at.get(&IDS).clone();
            for edit in edits {
                let text = id.as_str();
                let changed = match edit {
                    0 => format!("{text}/gone"),
                    1 => format!("{text}-a"),
                    2 => format!("{text}0"),
                    3 => text.rsplit_once('/').unwrap().0.to_owned(),
                    _ if id.layer() == Layer::Gen => format!("auth:/{}", id.path()),
                    _ => format!("gen:/{}", id.path()),
                };
                // There is nothing above a realm.
                id = changed.parse().unwrap_or(id);
            }
            let own = way(&id).map_or(MOON.to_owned(), |(body, ..)| format!("auth:/{body}"));
            let body = other.map_or(own, str::to_owned);
            (id, body.parse().unwrap())
        })
    }

    /// The reference: what [`Parents`] gave before issue 224. It makes the whole site for each
    /// parent.
    fn alone(
        world: &World,
        parent: &PathId,
        body: &PathId,
    ) -> Result<Option<PathId>, GenerateError> {
        let has_body = world.setting.record(RecordType::Body, body.as_str());
        if has_body.is_none() {
            return Ok(None);
        }
        let holds = |made: &InSite| {
            is_step(made.id.as_str(), parent.as_str()) && !matches!(made.kind, EntityKind::Item(_))
        };
        let steps = world.at_path(parent, |_, site| world.in_site(site), holds)?;
        let steps = steps.into_iter().map(|made| made.id);
        if let Some(nearest) = steps.max_by_key(|id| id.as_str().len()) {
            return Ok(Some(nearest));
        }
        let region = || {
            let grid = world.setting.body(body.as_str())?.region_grid;
            let below = parent.path().strip_prefix(body.path())?.strip_prefix('/')?;
            let region = Region::from_slot(below.split('/').next()?, grid)?;
            body.child(&region.slot()).ok()
        };
        Ok(Some(region().unwrap_or_else(|| body.clone())))
    }

    proptest! {
        /// R3 of issue 224.
        #[test]
        fn parents_together_are_what_each_is_alone(places in vec(any_place(), 1..=8)) {
            let generators = GeneratorSet::standard();
            let world = world(&generators);
            let items: Vec<_> = places
                .iter()
                .map(|(parent, body)| StoredItem {
                    item_kind: "wire".to_owned(),
                    place: Place::In {
                        parent: parent.clone(),
                        position: Position {
                            body: body.clone(),
                            coordinates: [1.0, 0.0, 0.0],
                        },
                    },
                })
                .collect();
            let together = Parents::new(&world, items.iter()).unwrap();
            for (parent, body) in &places {
                let alone = alone(&world, parent, body).unwrap();
                prop_assert_eq!(together.now(parent, body), alone, "{} {}", parent, body);
            }
        }
    }
}
