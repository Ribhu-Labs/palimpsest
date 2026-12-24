//! The entities of the world, built from the layers when asked for and never stored
//! (`docs/adr/0005-core-api-facts-and-state.md`).

use std::{collections::BTreeMap, fmt, num::NonZeroU32};

use toml::Value;

use crate::{
    fact::Position,
    generators::{
        Building, BuildingKind, Container, Content, GenerateError, GeneratorSet, Item, Params,
        Resident, Site, SiteKind, Terrain,
    },
    path_id::{Layer, PathId},
    record::{BUILDING_KINDS, RecordType},
    region::Region,
    schedule::{LocalHour, Now},
    setting::{Record, Setting},
};

/// Anything in a region: a site, or what is in one.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Entity {
    pub id: PathId,
    pub kind: EntityKind,
    /// What it is directly in: a region, a site, a building or a container. That of an item
    /// that the player carries is the player, and that of a promoted item whose region the
    /// world no longer has is the body. That of a resident is their home or the building they
    /// work in, or the site when they are on the way between the two.
    pub parent: PathId,
    /// On the ground. That of a site or a building is its centre. An item that the player
    /// dropped is where it was dropped, and one that they carry is where they are. A resident
    /// is where their schedule puts them at the time of the query: at the centre of a building,
    /// or on the straight line between two.
    pub position: Position,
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
}

/// No generator puts anything farther than this from the centre of its site, in metres.
/// A settlement is the largest: three rows of four lots, each 24 m wide.
const SITE_REACH: f64 = 60.0;

/// An entity as generators and packs give it, before it is put on the ground.
struct InSite {
    id: PathId,
    kind: EntityKind,
    parent: PathId,
    /// In metres from the centre of its site.
    place: [f64; 2],
    /// How large a building is along each axis. Zero for anything else.
    footprint: [f64; 2],
}

/// The ground of one body.
pub(crate) struct Ground {
    body: PathId,
    radius: f64,
    region_grid: NonZeroU32,
    terrain: Terrain,
}

impl Ground {
    /// How far the ground is from the centre of the body along the unit vector `direction`.
    pub fn radius_at(&self, direction: [f64; 3]) -> f64 {
        self.radius + self.terrain.height(direction)
    }

    /// Where the unit vector `direction` meets the ground.
    fn at(&self, direction: [f64; 3]) -> Position {
        let height = self.radius_at(direction);
        Position {
            body: self.body.clone(),
            coordinates: direction.map(|x| x * height),
        }
    }

    /// Puts an entity of `site` on the ground. Its place is on the plane of the site.
    fn place(&self, site: &Site, made: InSite) -> Entity {
        let (up, [first, second]) = (site.direction, plane(site));
        let [a, b] = made.place;
        let point = [0, 1, 2].map(|k| up[k] * self.radius + first[k] * a + second[k] * b);
        Entity {
            id: made.id,
            kind: made.kind,
            parent: made.parent,
            position: self.at(unit(point)),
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
fn plane(site: &Site) -> [[f64; 3]; 2] {
    let up = site.direction;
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
    /// `None` if no pack has the body, or if it has no regions. No generator makes a
    /// body, so every body in the world has a record.
    pub fn ground(&self, body: &PathId) -> Result<Option<Ground>, GenerateError> {
        let Some(shape) = self.setting.body(body.as_str()) else {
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
        let grid = self.setting.body(position.body.as_str())?.region_grid;
        let place = position.coordinates;
        // No direction leads from the centre to a region.
        let valid = place.iter().all(|x| x.is_finite()) && place != [0.0; 3];
        valid.then(|| Region::at(place, grid))
    }

    /// The entity with this ID. No two have the same.
    pub fn entity(&self, id: &PathId, now: Now) -> Result<Option<Entity>, GenerateError> {
        let inside = |ground: &Ground, site: &Site| {
            self.with_residents(ground, site, now, |resident| resident.id == *id)
        };
        Ok(self.at_path(id, inside, |made| made.id == *id)?.pop())
    }

    /// Everything that is directly in the region, site, building or container with this ID.
    pub fn contents(&self, id: &PathId, now: Now) -> Result<Vec<Entity>, GenerateError> {
        let inside = |ground: &Ground, site: &Site| {
            let can_be = |r: &Resident| [&site.id, &r.home, &r.work].contains(&id);
            self.with_residents(ground, site, now, can_be)
        };
        self.at_path(id, inside, |made| made.parent == *id)
    }

    /// The `wanted` ones of the sites of a region, if `id` is that of a region, or else of a
    /// site and all that `inside` says is in it, if `id` is that of the site or of something in
    /// it.
    ///
    /// Goes from the top down: a body that a pack has, a region of its grid, a site that is
    /// in the region, and then what is in the site. So a generator only runs for a parent
    /// that is in the world (ADR 0003, D2).
    fn at_path(
        &self,
        id: &PathId,
        inside: impl Fn(&Ground, &Site) -> Result<Vec<InSite>, GenerateError>,
        wanted: impl Fn(&InSite) -> bool,
    ) -> Result<Vec<Entity>, GenerateError> {
        // Realm, system, body, region, site: a body is directly under a system, and that
        // under a realm.
        let mut slots = id.path().splitn(6, '/');
        let mut next = || slots.next();
        let (Some(realm), Some(system), Some(body), Some(region)) =
            (next(), next(), next(), next())
        else {
            return Ok(Vec::new());
        };
        let slot = next();
        let body = PathId::new(Layer::Auth, &format!("{realm}/{system}/{body}"))?;
        let Some(ground) = self.ground(&body)? else {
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

    /// What a promoted item is in that was dropped in `parent`, at a place on `body`
    /// (`docs/adr/0006-save-format.md`, W7): the nearest step of the ID of `parent` that is in
    /// the world, itself included, or else the body. `None` if no pack has the body.
    fn nearest(&self, parent: &PathId, body: &PathId) -> Result<Option<PathId>, GenerateError> {
        let has_body = self.setting.record(RecordType::Body, body.as_str());
        if has_body.is_none() {
            return Ok(None);
        }
        // Nothing is in an item. A resident is not looked at, so nothing is in one either.
        let holds = |made: &InSite| {
            is_step(made.id.as_str(), parent.as_str()) && !matches!(made.kind, EntityKind::Item(_))
        };
        let steps = self.at_path(parent, |_, site| self.in_site(site), holds)?;
        let steps = steps.into_iter().map(|made| made.id);
        if let Some(nearest) = steps.max_by_key(|id| id.as_str().len()) {
            return Ok(Some(nearest));
        }
        let region = || {
            let grid = self.setting.body(body.as_str())?.region_grid;
            let below = parent.path().strip_prefix(body.path())?.strip_prefix('/')?;
            let region = Region::from_slot(below.split('/').next()?, grid)?;
            body.child(&region.slot()).ok()
        };
        Ok(Some(region().unwrap_or_else(|| body.clone())))
    }

    /// Everything within `radius` of `from`, in the order of the IDs.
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
        found.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(found)
    }

    /// The building that a position is in, or else the site. How high it is does not matter,
    /// as it does not for the region. A site reaches as far as a generator can put a thing in
    /// it, whoever made it. Where several overlap, it is the one whose ID comes first.
    pub fn building_or_site(&self, position: &Position) -> Result<Option<PathId>, LookupError> {
        let Some(ground) = self.ground(&position.body)? else {
            return Ok(None);
        };
        let direction = unit(position.coordinates);
        let (mut buildings, mut sites) = (Vec::new(), Vec::new());
        for site in self.sites_near(&ground, direction, 0.0)? {
            let Some(here) = ground.on_plane(&site, direction) else {
                continue;
            };
            for made in self.in_site(&site)? {
                let within = |k: usize| (here[k] - made.place[k]).abs() <= made.footprint[k] / 2.0;
                if matches!(made.kind, EntityKind::Building(_)) && within(0) && within(1) {
                    buildings.push(made.id);
                }
            }
            if here[0] * here[0] + here[1] * here[1] <= SITE_REACH * SITE_REACH {
                sites.push(site.id);
            }
        }
        Ok(buildings
            .into_iter()
            .min()
            .or_else(|| sites.into_iter().min()))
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
    fn sites(&self, ground: &Ground, region: Region) -> Result<Vec<Site>, GenerateError> {
        let sites = self
            .setting
            .sites(self.generators, self.seed, &ground.body, region)?;
        Ok(sites.unwrap_or_default())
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
        if site.id.layer() == Layer::Auth || site.kind != SiteKind::Settlement {
            return Ok(found);
        }
        let mut places = BTreeMap::new();
        let mut buildings = Vec::new();
        for made in &found {
            if let EntityKind::Building(kind) = made.kind {
                places.insert(made.id.clone(), made.place);
                buildings.push((made.id.clone(), kind));
            }
        }
        let params = Params::Resident {
            buildings,
            params: self.setting.generator_params().resident.clone(),
        };
        let made = self.generators.generate(self.seed, &site.id, &params)?;
        let Content::Resident(residents) = made else {
            unreachable!("the resident generator makes residents");
        };
        let mut residents = residents.into_iter().filter(wanted).peekable();
        if residents.peek().is_none() {
            return Ok(found);
        }
        let hour = LocalHour::at(self.setting, &ground.body, site.direction, now);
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

    /// A site that is in the world, and everything in it but its residents: what packs put in
    /// an authored one, and what the generator puts in a generated one.
    fn in_site(&self, site: &Site) -> Result<Vec<InSite>, GenerateError> {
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
        let params = Params::Site {
            kind: site.kind,
            params: self.setting.generator_params().site.clone(),
        };
        let made = self.generators.generate(self.seed, &site.id, &params)?;
        let Content::Site(buildings) = made else {
            unreachable!("the site generator makes buildings");
        };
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

/// What promoted items are in now, for one query or one load. It works out each parent once.
pub(crate) struct Parents<'a> {
    world: World<'a>,
    /// By the parent and the body that the save has.
    known: BTreeMap<(&'a PathId, &'a PathId), Option<PathId>>,
}

impl<'a> Parents<'a> {
    pub fn new(world: World<'a>) -> Self {
        let known = BTreeMap::new();
        Self { world, known }
    }

    /// What an item is in that was dropped in `parent`, at a place on `body`. `None` if no pack
    /// has the body.
    pub fn now(
        &mut self,
        parent: &'a PathId,
        body: &'a PathId,
    ) -> Result<Option<PathId>, GenerateError> {
        if let Some(known) = self.known.get(&(parent, body)) {
            return Ok(known.clone());
        }
        let now = self.world.nearest(parent, body)?;
        self.known.insert((parent, body), now.clone());
        Ok(now)
    }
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
fn regions_near(ground: &Ground, from: [f64; 3], radius: f64) -> Result<Vec<Region>, LookupError> {
    // On its own face, a unit vector has at least this along the axis: 1 / sqrt(3).
    const LEAST: f64 = 0.577;
    let middle = unit(from);
    // A sphere around `from` covers this angle, seen from the centre of the body. If the
    // centre is in it, that is every direction, and no two unit vectors are more than 2
    // apart.
    let sine = radius / length(from);
    let reach = if sine < 1.0 {
        sine * (2.0 / (1.0 + (1.0 - sine * sine).sqrt())).sqrt()
    } else {
        2.0
    };
    // The site's centre can be this much farther.
    let reach = reach + SITE_REACH / ground.radius;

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

fn length(vector: [f64; 3]) -> f64 {
    let [x, y, z] = vector;
    (x * x + y * y + z * z).sqrt()
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether two positions are on one body and at most `radius` metres apart, in a straight line.
pub(crate) fn within(a: &Position, b: &Position, radius: f64) -> bool {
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
