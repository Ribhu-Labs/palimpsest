//! The entities of the world, built from the layers when asked for and never stored
//! (`docs/adr/0005-core-api-facts-and-state.md`).

use std::{fmt, num::NonZeroU32};

use toml::Value;

use crate::{
    fact::Position,
    generators::{
        Building, BuildingKind, Content, GenerateError, GeneratorSet, Item, Params, Site, SiteKind,
        Terrain,
    },
    path_id::{Layer, PathId},
    record::{BUILDING_KINDS, RecordType},
    region::Region,
    setting::{Record, Setting},
};

/// Anything in a region: a site, or what is in one.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Entity {
    pub id: PathId,
    pub kind: EntityKind,
    /// On the ground. That of a site or a building is its centre.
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
    /// In metres from the centre of its site.
    place: [f64; 2],
}

/// The ground of one body.
struct Ground {
    body: PathId,
    radius: f64,
    region_grid: NonZeroU32,
    terrain: Terrain,
}

impl Ground {
    /// Where the unit vector `direction` meets the ground.
    fn at(&self, direction: [f64; 3]) -> Position {
        let height = self.radius + self.terrain.height(direction);
        Position {
            body: self.body.clone(),
            coordinates: direction.map(|x| x * height),
        }
    }

    /// Puts an entity of `site` on the ground. Its place is on the plane that touches the
    /// reference sphere at the centre of the site. The first axis there points the way that
    /// `i` of the region grows. The second is a quarter turn to the left of it, seen from
    /// above.
    fn place(&self, site: &Site, InSite { id, kind, place }: InSite) -> Entity {
        let up = site.direction;
        // The face looks along this axis, and `i` counts along the next one.
        let axis = usize::from(Region::at(up, NonZeroU32::MIN).face / 2);
        let mut first = up.map(|x| -x * up[(axis + 1) % 3]);
        first[(axis + 1) % 3] += 1.0;
        let first = unit(first);
        let point = [0, 1, 2].map(|k| {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            let second = up[a] * first[b] - up[b] * first[a];
            up[k] * self.radius + first[k] * place[0] + second * place[1]
        });
        let position = self.at(unit(point));
        Entity { id, kind, position }
    }
}

impl World<'_> {
    /// `None` if no pack has the body, or if it has no regions. No generator makes a
    /// body, so every body in the world has a record.
    fn ground(&self, body: &PathId) -> Result<Option<Ground>, GenerateError> {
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

    /// The ground above or below a position.
    pub fn on_ground(&self, position: &Position) -> Result<Option<Position>, GenerateError> {
        let ground = self.ground(&position.body)?;
        Ok(ground.map(|ground| ground.at(unit(position.coordinates))))
    }

    /// The region that a position is in. `None` if there is no such place.
    pub fn region(&self, position: &Position) -> Option<Region> {
        let grid = self.setting.body(position.body.as_str())?.region_grid;
        let place = position.coordinates;
        // No direction leads from the centre to a region.
        let valid = place.iter().all(|x| x.is_finite()) && place != [0.0; 3];
        valid.then(|| Region::at(place, grid))
    }

    /// Finds an entity from the top down: a body that a pack has, a region of its grid,
    /// a site that is in the region, and then what is in the site. So a generator only
    /// runs for a parent that is in the world (ADR 0003, D2).
    pub fn entity(&self, id: &PathId) -> Result<Option<Entity>, GenerateError> {
        // Realm, system, body, region, site: a body is directly under a system, and that
        // under a realm.
        let mut slots = id.path().splitn(6, '/');
        let mut next = || slots.next();
        let (Some(realm), Some(system), Some(body), Some(region), Some(slot)) =
            (next(), next(), next(), next(), next())
        else {
            return Ok(None);
        };
        let body = PathId::new(Layer::Auth, &format!("{realm}/{system}/{body}"))?;
        let Some(ground) = self.ground(&body)? else {
            return Ok(None);
        };
        let Some(region) = Region::from_slot(region, ground.region_grid) else {
            return Ok(None);
        };
        let sites = self.sites(&ground, region)?;
        let Some(site) = sites.iter().find(|site| site.id.slot() == slot) else {
            return Ok(None);
        };
        let found = self.in_site(site)?.into_iter().find(|made| made.id == *id);
        Ok(found.map(|made| ground.place(site, made)))
    }

    /// Everything within `radius` of `from`, in the order of the IDs.
    pub fn nearby(&self, from: &Position, radius: f64) -> Result<Vec<Entity>, LookupError> {
        let ground = self.ground(&from.body)?;
        let Some(ground) = ground.filter(|_| radius >= 0.0) else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        let mut add = |site: &Site| -> Result<(), GenerateError> {
            let made = self.in_site(site)?.into_iter();
            let near = |e: &Entity| distance(e.position.coordinates, from.coordinates) <= radius;
            found.extend(made.map(|made| ground.place(site, made)).filter(near));
            Ok(())
        };
        for region in regions_near(&ground, from.coordinates, radius)? {
            for site in self.sites(&ground, region)? {
                if site.id.layer() == Layer::Gen {
                    add(&site)?;
                }
            }
        }
        // A pack can put a thing any distance from the centre of its site.
        // shortcut: this reads every authored site of the body and, for each, every
        // authored building and item; index them when a setting has thousands.
        let prefix = format!("{}/", ground.body);
        for (id, _) in self.setting.records(RecordType::Site) {
            if id.starts_with(&prefix) {
                let site = self.setting.site(id);
                add(&site.expect("checked when the setting loaded"))?;
            }
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(found)
    }

    /// The sites that are in the world in a region of the body's grid.
    fn sites(&self, ground: &Ground, region: Region) -> Result<Vec<Site>, GenerateError> {
        let sites = self
            .setting
            .sites(self.generators, self.seed, &ground.body, region)?;
        Ok(sites.unwrap_or_default())
    }

    /// A site that is in the world, and everything in it: what packs put in an authored
    /// one, and what the generator puts in a generated one.
    fn in_site(&self, site: &Site) -> Result<Vec<InSite>, GenerateError> {
        let entity = |id, kind, place| InSite { id, kind, place };
        let kind = EntityKind::Site(site.kind);
        let mut found = vec![entity(site.id.clone(), kind, [0.0; 2])];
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
        let item = |item: Item| entity(item.id, EntityKind::Item(item.kind), item.position);
        for building in buildings {
            let Building {
                id, kind, position, ..
            } = building;
            found.push(entity(id, EntityKind::Building(kind), position));
            found.extend(building.items.into_iter().map(item));
            for container in building.containers {
                let kind = EntityKind::Container;
                found.push(entity(container.id, kind, container.position));
                found.extend(container.items.into_iter().map(item));
            }
        }
        Ok(found)
    }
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
        place: record.floats("position")?,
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

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|k| a[k] - b[k]))
}

/// The unit vector in the direction of `vector`, which is not zero.
fn unit(vector: [f64; 3]) -> [f64; 3] {
    // The square of a very large or a very small number is no number of use.
    let most = vector
        .iter()
        .fold(0.0, |most, x| if x.abs() > most { x.abs() } else { most });
    let vector = vector.map(|x| x / most);
    let length = length(vector);
    vector.map(|x| x / length)
}
