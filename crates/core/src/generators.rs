//! The generators: pure functions that make the generated layer of the world from
//! a seed. A change to what one gives bumps its version and adds golden lines
//! (AGENTS.md, rule 6). The scale, the slots and the defaults are explained in
//! `docs/adr/0003-path-ids-generators-and-world-scale.md`.
//!
//! Lengths are in metres. Whatever fills a slot draws from that slot's own child
//! seed, so no slot can change what is in another.

use std::{collections::BTreeMap, fmt, num::NonZeroU32};

use crate::{
    determinism::{ContentHasher, NonFinite, Rng, child_seed},
    environment::Environment,
    noise::noise,
    path_id::{InvalidPathId, PathId},
    region::Region,
    transport::Line,
};

mod galaxy;
mod line;
mod port;
mod species;
mod system;

pub use galaxy::{Cell, GalaxyParams, MOST_CELL, System};
use galaxy::{GALAXY, GalaxyGenerator};
pub(crate) use line::KINDS as LINE_KINDS_MADE;
use line::{LINE, LineGenerator};
pub use line::{LineParams, LinePort};
pub use port::{MOST_PORTS, PortParams, PortSlot};
use port::{PORT, PortGenerator};
pub use species::{
    Behaviour, Biome, BiomeKind, BodyPlan, Diet, MOST_SPECIES, Species, SpeciesParams, Wildlife,
};
use species::{SPECIES, SpeciesGenerator};
pub use system::{BodyKind, SystemBody, SystemParams};
pub(crate) use system::{LARGEST_RADIUS, SMALLEST_RADIUS};
use system::{SYSTEM, SystemGenerator};

/// Makes one kind of content, always the same for the same input.
pub trait Generator {
    fn name(&self) -> &'static str;

    fn version(&self) -> u32;

    /// What `parent` holds. Everything in it has `parent`'s ID plus a slot.
    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError>;
}

/// The generators in use, in order of their names.
pub struct GeneratorSet(BTreeMap<&'static str, Box<dyn Generator>>);

impl GeneratorSet {
    /// `galaxy`, `line`, `port`, `region`, `resident`, `site`, `species`, `system` and
    /// `terrain`.
    pub fn standard() -> Self {
        let mut set = Self(BTreeMap::new());
        set.insert(Box::new(TerrainGenerator));
        set.insert(Box::new(RegionGenerator));
        set.insert(Box::new(SiteGenerator));
        set.insert(Box::new(ResidentGenerator));
        set.insert(Box::new(GalaxyGenerator));
        set.insert(Box::new(SystemGenerator));
        set.insert(Box::new(SpeciesGenerator));
        set.insert(Box::new(PortGenerator));
        set.insert(Box::new(LineGenerator));
        set
    }

    /// Adds a generator, in place of the one with its name if there is one.
    pub fn insert(&mut self, generator: Box<dyn Generator>) {
        self.0.insert(generator.name(), generator);
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Generator> {
        self.0.values().map(|generator| &**generator)
    }

    /// Runs the generator that takes `params`.
    pub fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        self.0[params.generator()].generate(world_seed, parent, params)
    }
}

/// What a generator needs to know beside the seed and the parent.
#[derive(Clone, Debug, PartialEq)]
pub enum Params {
    /// The parent is a body.
    Terrain { body: Body, params: TerrainParams },
    /// The parent is a region of `body`.
    Region { body: Body, params: RegionParams },
    /// The parent is a site of this kind.
    Site { kind: SiteKind, params: SiteParams },
    /// The parent is a settlement with these buildings.
    Resident {
        buildings: Vec<(PathId, BuildingKind)>,
        params: ResidentParams,
    },
    /// The parent is a realm with `grid` cells of systems along each side.
    Galaxy {
        grid: NonZeroU32,
        cell: Cell,
        params: GalaxyParams,
    },
    /// The parent is a system.
    System { params: SystemParams },
    /// The parent is a body with this environment.
    Species {
        environment: Environment,
        params: SpeciesParams,
    },
    /// The parent is a body.
    Port { body: Body, params: PortParams },
    /// The parent is a body of this reference radius with these ports.
    Line {
        radius: f64,
        ports: Vec<LinePort>,
        params: LineParams,
    },
}

impl Params {
    /// The name of the generator that takes these.
    pub fn generator(&self) -> &'static str {
        match self {
            Self::Terrain { .. } => TERRAIN,
            Self::Region { .. } => REGION,
            Self::Site { .. } => SITE,
            Self::Resident { .. } => RESIDENT,
            Self::Galaxy { .. } => GALAXY,
            Self::System { .. } => SYSTEM,
            Self::Species { .. } => SPECIES,
            Self::Port { .. } => PORT,
            Self::Line { .. } => LINE,
        }
    }
}

/// What a generator made, by slot.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Terrain(Terrain),
    Region(Vec<Site>),
    Site(Vec<Building>),
    Resident(Vec<Resident>),
    /// The one system of a cell.
    Galaxy(System),
    /// The bodies of a system: the star, then each planet with its moons after it.
    System(Vec<SystemBody>),
    /// The biomes of a body and its species.
    Species(Wildlife),
    /// The port slots of a body, in order.
    Port(Vec<PortSlot>),
    /// The lines between the ports of a body, in the order of their port slots.
    Line(Vec<Line>),
}

impl Content {
    /// The hash of this content alone. It is not the hash in golden data, which also
    /// covers the inputs (ADR 0003, D9 and D10).
    pub fn hash(&self) -> Result<String, NonFinite> {
        let mut hasher = ContentHasher::default();
        match self {
            Self::Terrain(terrain) => terrain.write(&mut hasher)?,
            Self::Region(sites) => {
                hasher.len(sites.len());
                for site in sites {
                    hasher.str(site.id.as_str());
                    hasher.str(site.kind.name());
                    floats(&mut hasher, &site.direction)?;
                }
            }
            Self::Site(buildings) => {
                hasher.len(buildings.len());
                for building in buildings {
                    hasher.str(building.id.as_str());
                    hasher.str(building.kind.name());
                    floats(&mut hasher, &building.position)?;
                    floats(&mut hasher, &building.footprint)?;
                    hasher.len(building.containers.len());
                    for container in &building.containers {
                        hasher.str(container.id.as_str());
                        floats(&mut hasher, &container.position)?;
                        write_items(&mut hasher, &container.items)?;
                    }
                    write_items(&mut hasher, &building.items)?;
                }
            }
            Self::Resident(residents) => {
                hasher.len(residents.len());
                for resident in residents {
                    hasher.str(resident.id.as_str());
                    hasher.str(resident.home.as_str());
                    hasher.str(resident.work.as_str());
                    hasher.u64(resident.shift_start.into());
                    hasher.u64(resident.shift_length.into());
                }
            }
            Self::Galaxy(system) => {
                hasher.str(system.id.as_str());
                floats(&mut hasher, &system.position)?;
            }
            Self::System(bodies) => {
                hasher.len(bodies.len());
                for body in bodies {
                    body.write(&mut hasher)?;
                }
            }
            Self::Species(wildlife) => wildlife.write(&mut hasher)?,
            Self::Port(slots) => {
                hasher.len(slots.len());
                for slot in slots {
                    slot.write(&mut hasher);
                }
            }
            Self::Line(lines) => {
                hasher.len(lines.len());
                for one in lines {
                    line::write(one, &mut hasher);
                }
            }
        }
        Ok(hasher.finish())
    }
}

fn write_items(hasher: &mut ContentHasher, items: &[Item]) -> Result<(), NonFinite> {
    hasher.len(items.len());
    for item in items {
        hasher.str(item.id.as_str());
        hasher.str(&item.kind);
        floats(hasher, &item.position)?;
    }
    Ok(())
}

fn floats(hasher: &mut ContentHasher, values: &[f64]) -> Result<(), NonFinite> {
    values.iter().try_for_each(|&value| hasher.f64(value))
}

/// Why a generator made nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerateError(String);

impl GenerateError {
    fn wrong_params(generator: &str, params: &Params) -> Self {
        Self(format!(
            "the {generator} generator got parameters for {}",
            params.generator()
        ))
    }
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GenerateError {}

impl From<InvalidPathId> for GenerateError {
    fn from(error: InvalidPathId) -> Self {
        Self(error.to_string())
    }
}

/// The random numbers of one slot.
fn slot_rng(world_seed: u64, parent: &PathId, generator: &str, slot: &str) -> Rng {
    Rng::from_seed(child_seed(world_seed, parent.as_str(), generator, slot))
}

/// The option that suits `id` best. When an option comes or goes, only the IDs
/// that it suits best change, whatever the order of the options is.
fn pick<T: fmt::Display>(
    world_seed: u64,
    id: &PathId,
    generator: &str,
    options: impl Iterator<Item = T>,
) -> Option<T> {
    options.max_by_key(|o| child_seed(world_seed, id.as_str(), generator, &o.to_string()))
}

/// The largest chance that a generator takes, and the most that the chances of one region slot
/// add up to.
pub const MOST_CHANCE: f64 = 1.0;

/// Refuses parameters that are not chances, from 0 to [`MOST_CHANCE`].
fn check_chances(chances: &[f64]) -> Result<(), GenerateError> {
    if chances
        .iter()
        .all(|chance| (0.0..=MOST_CHANCE).contains(chance))
    {
        Ok(())
    } else {
        Err(GenerateError(format!(
            "a chance is from 0 to {MOST_CHANCE}: {chances:?}"
        )))
    }
}

/// What the generators need to know of a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// The reference radius, at true scale.
    pub radius: f64,
    /// Each of the six faces has this many regions along each side.
    pub region_grid: NonZeroU32,
}

// -- terrain ------------------------------------------------------------------

const TERRAIN: &str = "terrain";

/// The most wavelengths of the first octave that the terrain of a body has in its radius.
pub const MOST_WAVES: u32 = 1 << 20;

/// The most octaves that a terrain has.
pub const MOST_OCTAVES: u32 = 32;

/// Noise in octaves. Each has half the height and half the wavelength of the one
/// before. The generator refuses a value outside the range that its field names.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainParams {
    /// The most that the first octave raises or lowers the ground. All octaves
    /// together stay within about twice this. From 0 to the body's radius.
    pub amplitude: f64,
    /// The size of the largest features. Above 0, and the body's radius is at most
    /// [`MOST_WAVES`] times this.
    pub wavelength: f64,
    /// How many octaves there are, from 0 to [`MOST_OCTAVES`]. With 0 the ground is flat.
    pub octaves: u32,
}

impl Default for TerrainParams {
    fn default() -> Self {
        Self {
            amplitude: 2_000.0,
            wavelength: 200_000.0,
            octaves: 12,
        }
    }
}

/// The ground of one body.
#[derive(Clone, Debug, PartialEq)]
pub struct Terrain {
    amplitude: f64,
    /// Wavelengths of the first octave in the body's radius.
    waves: f64,
    /// The seed of each octave.
    octaves: Vec<u64>,
}

impl Terrain {
    /// The height of the ground above the body's reference radius, where the
    /// body-fixed unit vector `direction` meets it.
    pub fn height(&self, direction: [f64; 3]) -> f64 {
        let (mut height, mut amplitude, mut waves) = (0.0, self.amplitude, self.waves);
        for &seed in &self.octaves {
            height += amplitude * noise(seed, direction.map(|x| x * waves));
            amplitude *= 0.5;
            waves *= 2.0;
        }
        height
    }

    /// Terrain has no end of points, so its hash takes a fixed grid of them.
    fn write(&self, hasher: &mut ContentHasher) -> Result<(), NonFinite> {
        const GRID: NonZeroU32 = NonZeroU32::new(8).unwrap();
        for face in 0..6 {
            for i in 0..GRID.get() {
                for j in 0..GRID.get() {
                    let middle = Region { face, i, j }.direction(GRID, [0.5, 0.5]);
                    hasher.f64(self.height(middle))?;
                }
            }
        }
        Ok(())
    }
}

struct TerrainGenerator;

impl Generator for TerrainGenerator {
    fn name(&self) -> &'static str {
        TERRAIN
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let Params::Terrain { body, params } = params else {
            return Err(GenerateError::wrong_params(TERRAIN, params));
        };
        let waves = body.radius / params.wavelength;
        // At MOST_WAVES and MOST_OCTAVES, noise is still within its 2^53. No NaN
        // is in a range.
        let valid = (f64::MIN_POSITIVE..f64::INFINITY).contains(&body.radius)
            && (0.0..=body.radius).contains(&params.amplitude)
            && params.wavelength > 0.0
            && waves <= f64::from(MOST_WAVES)
            && params.octaves <= MOST_OCTAVES;
        if !valid {
            return Err(GenerateError(format!(
                "no terrain can have {params:?} on a body of radius {}",
                body.radius
            )));
        }
        let seed = |k| child_seed(world_seed, parent.as_str(), TERRAIN, &format!("octave-{k}"));
        Ok(Content::Terrain(Terrain {
            amplitude: params.amplitude,
            waves,
            octaves: (1..=params.octaves).map(seed).collect(),
        }))
    }
}

// -- region -------------------------------------------------------------------

const REGION: &str = "region";

/// How likely it is that one of a region's site slots holds a site of the kind that a field names.
/// The rest of 1 is the chance that it is empty. The generator refuses a chance
/// outside the range that its field names. It also refuses chances that add up to
/// more than 1 + 1e-9: they may add up to 1, and the 1e-9 is for rounding.
///
/// What a setting has here is what a body of a pack gets. A generated body has fewer settlements
/// where its environment harms, and more ruins in their place (ADR 0019, D21).
///
/// The sum is over all four chances as a setting has them after its packs are merged,
/// and a chance that no pack sets has its default. So a pack that raises one chance may
/// have to lower another: a setting whose packs set only `params.settlement = 0.6` for
/// `region` does not load, because 0.6 + 0.15 + 0.15 + 0.2 = 1.1.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionParams {
    /// From 0 to 1, both included.
    pub settlement: f64,
    /// From 0 to 1, both included.
    pub ruin: f64,
    /// From 0 to 1, both included.
    pub cave: f64,
    /// From 0 to 1, both included.
    pub wild: f64,
}

impl Default for RegionParams {
    fn default() -> Self {
        Self {
            settlement: 0.1,
            ruin: 0.15,
            cave: 0.15,
            wild: 0.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKind {
    Settlement,
    Ruin,
    Cave,
    Wild,
    /// Leads to another one, which can be in another realm. Only packs make it.
    Anomaly,
}

impl SiteKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Settlement => "settlement",
            Self::Ruin => "ruin",
            Self::Cave => "cave",
            Self::Wild => "wild",
            Self::Anomaly => "anomaly",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub id: PathId,
    pub kind: SiteKind,
    /// The body-fixed unit vector to the site's centre.
    pub direction: [f64; 3],
}

struct RegionGenerator;

impl Generator for RegionGenerator {
    fn name(&self) -> &'static str {
        REGION
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let Params::Region { body, params } = params else {
            return Err(GenerateError::wrong_params(REGION, params));
        };
        let kinds = [
            (SiteKind::Settlement, params.settlement),
            (SiteKind::Ruin, params.ruin),
            (SiteKind::Cave, params.cave),
            (SiteKind::Wild, params.wild),
        ];
        let chances = kinds.map(|(_, chance)| chance);
        check_chances(&chances)?;
        // Chances that add up to 1 on paper can add up to a little more here.
        if chances.iter().sum::<f64>() > MOST_CHANCE + 1e-9 {
            return Err(GenerateError(format!(
                "the chances of all site kinds add up to more than {MOST_CHANCE}: {chances:?}"
            )));
        }
        let region = Region::from_slot(parent.slot(), body.region_grid)
            .ok_or_else(|| GenerateError(format!("{parent} is not a region of its body")))?;

        let mut sites = Vec::new();
        // Each slot has a quarter of the region, so sites stay apart.
        for (k, quarter) in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
            .into_iter()
            .enumerate()
        {
            let slot = format!("site-{k}");
            let mut rng = slot_rng(world_seed, parent, REGION, &slot);
            let mut left = rng.unit();
            let kind = kinds.iter().find(|(_, chance)| {
                left -= chance;
                left < 0.0
            });
            if let Some(&(kind, _)) = kind {
                let part = quarter.map(|corner| (corner + 0.2 + 0.6 * rng.unit()) / 2.0);
                sites.push(Site {
                    id: parent.child(&slot)?,
                    kind,
                    direction: region.direction(body.region_grid, part),
                });
            }
        }
        Ok(Content::Region(sites))
    }
}

// -- site ---------------------------------------------------------------------

const SITE: &str = "site";

/// What can be in a site, and how likely it is that a slot in it is filled. The
/// generator refuses a chance outside the range that its field names.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteParams {
    /// What an item can be. With none, there are no items. A kind with a NUL is
    /// refused.
    pub item_kinds: Vec<String>,
    /// How likely it is that a building slot is filled. From 0 to 1, both included.
    /// A site's first building of each kind always stands.
    pub building_chance: f64,
    /// How likely it is that a container slot is filled. From 0 to 1, both included.
    pub container_chance: f64,
    /// How likely it is that an item slot is filled. From 0 to 1, both included.
    pub item_chance: f64,
}

impl Default for SiteParams {
    fn default() -> Self {
        Self {
            item_kinds: Vec::new(),
            building_chance: 0.7,
            container_chance: 0.6,
            item_chance: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingKind {
    House,
    Workshop,
    Store,
    Ruin,
    Shelter,
}

impl BuildingKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::House => "house",
            Self::Workshop => "workshop",
            Self::Store => "store",
            Self::Ruin => "ruin",
            Self::Shelter => "shelter",
        }
    }
}

/// Every position in a site is in metres from the site's centre, along two axes
/// at right angles on the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    pub id: PathId,
    pub kind: BuildingKind,
    /// The building's centre.
    pub position: [f64; 2],
    /// Its size along each axis.
    pub footprint: [f64; 2],
    pub containers: Vec<Container>,
    /// The items that lie in the building, outside its containers.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub id: PathId,
    pub position: [f64; 2],
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: PathId,
    /// One of [`SiteParams::item_kinds`].
    pub kind: String,
    pub position: [f64; 2],
}

/// Each building slot has a square lot of this size, four to a row.
const LOT: f64 = 24.0;
/// The least distance between two buildings.
const GAP: f64 = 4.0;

/// The building slots of a site: how many there are of each kind.
fn building_slots(kind: SiteKind) -> &'static [(BuildingKind, u32)] {
    match kind {
        SiteKind::Settlement => &[
            (BuildingKind::House, 8),
            (BuildingKind::Workshop, 3),
            (BuildingKind::Store, 1),
        ],
        SiteKind::Ruin => &[(BuildingKind::Ruin, 4)],
        SiteKind::Cave => &[(BuildingKind::Shelter, 1)],
        SiteKind::Wild | SiteKind::Anomaly => &[],
    }
}

/// Fills the item slots of `parent`, a building or a container.
fn items(
    world_seed: u64,
    parent: &PathId,
    params: &SiteParams,
    position: impl Fn(&mut Rng) -> [f64; 2],
) -> Result<Vec<Item>, GenerateError> {
    let mut items = Vec::new();
    for k in 1..=3 {
        let slot = format!("item-{k}");
        let mut rng = slot_rng(world_seed, parent, SITE, &slot);
        let id = parent.child(&slot)?;
        let kind = pick(world_seed, &id, SITE, params.item_kinds.iter());
        if let Some(kind) = kind
            && rng.unit() < params.item_chance
        {
            items.push(Item {
                kind: kind.clone(),
                position: position(&mut rng),
                id,
            });
        }
    }
    Ok(items)
}

struct SiteGenerator;

impl Generator for SiteGenerator {
    fn name(&self) -> &'static str {
        SITE
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let Params::Site { kind, params } = params else {
            return Err(GenerateError::wrong_params(SITE, params));
        };
        check_chances(&[
            params.building_chance,
            params.container_chance,
            params.item_chance,
        ])?;
        if let Some(kind) = params.item_kinds.iter().find(|kind| kind.contains('\0')) {
            return Err(GenerateError(format!("an item kind holds a NUL: {kind:?}")));
        }
        let slots = building_slots(*kind);
        // The lots lie in rows of four, around the site's centre.
        let lots: u32 = slots.iter().map(|(_, count)| count).sum();
        let (columns, rows) = (lots.min(4), lots.div_ceil(4));
        let slots = slots
            .iter()
            .flat_map(|&(kind, count)| (1..=count).map(move |k| (kind, k)));

        let mut buildings = Vec::new();
        for (lot, (kind, k)) in (0u32..).zip(slots) {
            let slot = format!("{}-{k}", kind.name());
            let mut rng = slot_rng(world_seed, parent, SITE, &slot);
            if rng.unit() >= params.building_chance && k > 1 {
                continue;
            }
            let id = parent.child(&slot)?;
            let lot = [
                f64::from(lot % 4) - f64::from(columns - 1) / 2.0,
                f64::from(lot / 4) - f64::from(rows - 1) / 2.0,
            ];
            let footprint = [(); 2].map(|()| 6.0 + 6.0 * rng.unit());
            let position = [0, 1].map(|axis| {
                let room = LOT - GAP - footprint[axis];
                lot[axis] * LOT + (rng.unit() - 0.5) * room
            });
            // Half a metre from the walls at least.
            let inside = |rng: &mut Rng| {
                [0, 1].map(|axis| position[axis] + (rng.unit() - 0.5) * (footprint[axis] - 1.0))
            };

            let mut containers = Vec::new();
            for k in 1..=2 {
                let slot = format!("locker-{k}");
                let mut rng = slot_rng(world_seed, &id, SITE, &slot);
                if rng.unit() < params.container_chance {
                    let id = id.child(&slot)?;
                    let position = inside(&mut rng);
                    containers.push(Container {
                        items: items(world_seed, &id, params, |_| position)?,
                        id,
                        position,
                    });
                }
            }
            buildings.push(Building {
                items: items(world_seed, &id, params, inside)?,
                id,
                kind,
                position,
                footprint,
                containers,
            });
        }
        Ok(Content::Site(buildings))
    }
}

// -- resident -----------------------------------------------------------------

const RESIDENT: &str = "resident";

/// The most residents that a settlement has.
pub const MOST_RESIDENTS: u32 = 1_000;

#[derive(Clone, Debug, PartialEq)]
pub struct ResidentParams {
    /// How many residents a settlement has, at most [`MOST_RESIDENTS`]. More are refused,
    /// because packs set this and each resident takes memory.
    pub residents: u32,
}

impl Default for ResidentParams {
    fn default() -> Self {
        Self { residents: 12 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resident {
    pub id: PathId,
    pub home: PathId,
    /// The building the resident works in.
    pub work: PathId,
    /// The hour of the day at which work starts, and how many hours it takes. A
    /// shift ends on the day it starts.
    pub shift_start: u32,
    pub shift_length: u32,
}

struct ResidentGenerator;

impl Generator for ResidentGenerator {
    fn name(&self) -> &'static str {
        RESIDENT
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let Params::Resident { buildings, params } = params else {
            return Err(GenerateError::wrong_params(RESIDENT, params));
        };
        if params.residents > MOST_RESIDENTS {
            return Err(GenerateError(format!(
                "a settlement has at most {MOST_RESIDENTS} residents, not {}",
                params.residents
            )));
        }
        let of_kind = |kinds: &'static [BuildingKind]| {
            let found = buildings.iter().filter(|(_, kind)| kinds.contains(kind));
            found.map(|(id, _)| id)
        };
        let mut residents = Vec::new();
        for k in 1..=params.residents {
            let slot = format!("resident-{k}");
            let id = parent.child(&slot)?;
            let homes = of_kind(&[BuildingKind::House]);
            let works = of_kind(&[BuildingKind::Workshop, BuildingKind::Store]);
            let (Some(home), Some(work)) = (
                pick(world_seed, &id, RESIDENT, homes),
                pick(world_seed, &id, RESIDENT, works),
            ) else {
                break;
            };
            let mut rng = slot_rng(world_seed, parent, RESIDENT, &slot);
            residents.push(Resident {
                home: home.clone(),
                work: work.clone(),
                shift_start: 5 + rng.below(10) as u32,
                shift_length: 6 + rng.below(5) as u32,
                id,
            });
        }
        Ok(Content::Resident(residents))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::SITE_KINDS;
    use proptest::{prop_assert, prop_assert_eq, proptest, sample::select};

    const BODY: Body = Body {
        radius: 3_000_000.0,
        region_grid: NonZeroU32::new(1_000).unwrap(),
    };

    fn id(text: &str) -> PathId {
        text.parse().unwrap()
    }

    fn terrain(seed: u64, params: TerrainParams) -> Terrain {
        let params = Params::Terrain { body: BODY, params };
        match GeneratorSet::standard().generate(seed, &id("auth:/prime/sol/planet"), &params) {
            Ok(Content::Terrain(terrain)) => terrain,
            other => panic!("{other:?}"),
        }
    }

    fn sites(seed: u64, region: Region, params: RegionParams) -> Vec<Site> {
        let parent = id("auth:/prime/sol/planet").child(&region.slot()).unwrap();
        let params = Params::Region { body: BODY, params };
        match GeneratorSet::standard().generate(seed, &parent, &params) {
            Ok(Content::Region(sites)) => sites,
            other => panic!("{other:?}"),
        }
    }

    fn buildings(seed: u64, kind: SiteKind, params: SiteParams) -> Vec<Building> {
        let params = Params::Site { kind, params };
        match GeneratorSet::standard().generate(seed, &id("gen:/prime/site-0"), &params) {
            Ok(Content::Site(buildings)) => buildings,
            other => panic!("{other:?}"),
        }
    }

    fn residents(seed: u64, homes_and_works: &[Building], residents: u32) -> Vec<Resident> {
        let params = Params::Resident {
            buildings: homes_and_works
                .iter()
                .map(|b| (b.id.clone(), b.kind))
                .collect(),
            params: ResidentParams { residents },
        };
        match GeneratorSet::standard().generate(seed, &id("gen:/prime/site-0"), &params) {
            Ok(Content::Resident(residents)) => residents,
            other => panic!("{other:?}"),
        }
    }

    fn site_params(building: f64, container: f64, item: f64) -> SiteParams {
        SiteParams {
            item_kinds: ["lamp", "rope", "flask"].map(String::from).to_vec(),
            building_chance: building,
            container_chance: container,
            item_chance: item,
        }
    }

    /// An input for each generator.
    fn inputs() -> [(PathId, Params); 8] {
        let region = Region {
            face: 3,
            i: 4,
            j: 5,
        };
        let site = id("gen:/prime/site-0");
        let building = |slot, kind| (site.child(slot).unwrap(), kind);
        let terrain = Params::Terrain {
            body: BODY,
            params: TerrainParams::default(),
        };
        let sites = Params::Region {
            body: BODY,
            params: RegionParams::default(),
        };
        let settlement = Params::Site {
            kind: SiteKind::Settlement,
            params: site_params(0.5, 0.5, 0.5),
        };
        let residents = Params::Resident {
            buildings: vec![
                building("house-1", BuildingKind::House),
                building("house-2", BuildingKind::House),
                building("store-1", BuildingKind::Store),
            ],
            params: ResidentParams::default(),
        };
        let galaxy = Params::Galaxy {
            grid: NonZeroU32::new(100).unwrap(),
            cell: Cell { i: 3, j: 4 },
            params: GalaxyParams::default(),
        };
        let system = Params::System {
            params: SystemParams::default(),
        };
        let planet = id("auth:/prime/sol/planet");
        let region = planet.child(&region.slot()).unwrap();
        let species = Params::Species {
            environment: Environment {
                pressure: 101_325.0,
                oxygen: 0.21,
                temperature: 288.0,
                radiation: 0.0,
                toxicity: 0.0,
            },
            params: SpeciesParams::default(),
        };
        let ports = Params::Port {
            body: BODY,
            params: PortParams::default(),
        };
        [
            (id("auth:/prime/sol/planet"), ports),
            (planet, terrain),
            (region, sites),
            (site.clone(), settlement),
            (site.clone(), residents),
            (id("auth:/prime"), galaxy),
            (id("auth:/prime/sol"), system),
            (id("auth:/prime/sol/planet"), species),
        ]
    }

    fn any_site_kind() -> impl proptest::strategy::Strategy<Value = SiteKind> {
        select(SITE_KINDS.to_vec())
    }

    #[test]
    fn the_standard_set_has_these_generators_in_order() {
        let set = GeneratorSet::standard();
        let found: Vec<_> = set.iter().map(|g| (g.name(), g.version())).collect();
        let expected = [
            ("galaxy", 1),
            ("line", 1),
            ("port", 1),
            ("region", 1),
            ("resident", 1),
            ("site", 1),
            ("species", 1),
            ("system", 1),
            ("terrain", 1),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn a_generator_can_be_replaced_by_one_with_its_name() {
        struct Empty;
        impl Generator for Empty {
            fn name(&self) -> &'static str {
                "site"
            }
            fn version(&self) -> u32 {
                9
            }
            fn generate(&self, _: u64, _: &PathId, _: &Params) -> Result<Content, GenerateError> {
                Ok(Content::Site(Vec::new()))
            }
        }
        let mut set = GeneratorSet::standard();
        let before = set.iter().count();
        set.insert(Box::new(Empty));
        assert_eq!(set.iter().count(), before);
        // A settlement, which the standard generator never leaves empty.
        let settlement = Params::Site {
            kind: SiteKind::Settlement,
            params: site_params(1.0, 1.0, 1.0),
        };
        assert_eq!(
            set.generate(0, &id("gen:/prime/site-0"), &settlement),
            Ok(Content::Site(Vec::new()))
        );
    }

    #[test]
    fn bad_parameters_are_refused() {
        let set = GeneratorSet::standard();
        let planet = id("auth:/prime/sol/planet");
        let region = planet.child("r0-1-2").unwrap();
        let refused = |parent: &PathId, params: Params| {
            assert!(set.generate(7, parent, &params).is_err(), "{params:?}");
        };
        let good = TerrainParams::default();
        for params in [
            TerrainParams {
                amplitude: -1.0,
                ..good
            },
            TerrainParams {
                amplitude: 1e7,
                ..good
            },
            TerrainParams {
                amplitude: f64::NAN,
                ..good
            },
            TerrainParams {
                wavelength: 0.0,
                ..good
            },
            TerrainParams {
                wavelength: -5.0,
                ..good
            },
            TerrainParams {
                wavelength: 0.1,
                ..good
            },
            TerrainParams {
                wavelength: f64::NAN,
                ..good
            },
            TerrainParams {
                octaves: 33,
                ..good
            },
        ] {
            refused(&planet, Params::Terrain { body: BODY, params });
        }
        for radius in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let body = Body { radius, ..BODY };
            refused(
                &planet,
                Params::Terrain {
                    body,
                    params: good.clone(),
                },
            );
        }
        let chances = |settlement, wild| Params::Region {
            body: BODY,
            params: RegionParams {
                settlement,
                wild,
                ..RegionParams::default()
            },
        };
        refused(&region, chances(-0.1, 0.1));
        refused(&region, chances(0.1, f64::NAN));
        refused(&region, chances(0.5, 0.5));
        let all = RegionParams {
            settlement: 0.1,
            ruin: 0.7,
            cave: 0.1,
            wild: 0.1 + 2e-16,
        };
        let full = Params::Region {
            body: BODY,
            params: all,
        };
        assert!(set.generate(7, &region, &full).is_ok());
        for parent in [&planet, &planet.child("r0-1-1000").unwrap()] {
            refused(parent, chances(0.1, 0.1));
        }
        for params in [
            site_params(1.1, 0.5, 0.5),
            site_params(0.5, -0.1, 0.5),
            site_params(0.5, 0.5, f64::NAN),
        ] {
            refused(
                &region,
                Params::Site {
                    kind: SiteKind::Cave,
                    params,
                },
            );
        }
    }

    #[test]
    fn terrain_parameters_are_accepted_up_to_their_exact_limits() {
        let makes = |params: &TerrainParams| {
            let params = Params::Terrain {
                body: BODY,
                params: params.clone(),
            };
            GeneratorSet::standard()
                .generate(7, &id("auth:/prime/sol/planet"), &params)
                .is_ok()
        };
        let amplitude = |amplitude| TerrainParams {
            amplitude,
            ..TerrainParams::default()
        };
        let wavelength = |wavelength| TerrainParams {
            wavelength,
            ..TerrainParams::default()
        };
        let octaves = |octaves| TerrainParams {
            octaves,
            ..TerrainParams::default()
        };
        let shortest = BODY.radius / 1_048_576.0;
        // Each limit, and the next value outside it.
        for (limit, outside) in [
            (amplitude(0.0), amplitude(0.0_f64.next_down())),
            (amplitude(BODY.radius), amplitude(BODY.radius.next_up())),
            (wavelength(shortest), wavelength(shortest.next_down())),
            (octaves(32), octaves(33)),
        ] {
            assert!(makes(&limit), "refused: {limit:?}");
            assert!(!makes(&outside), "accepted: {outside:?}");
        }
        // The radius divided by -0 is minus infinity, so the limit of 2^20 lets it by.
        assert!(!makes(&wavelength(-0.0)), "accepted: a wavelength of -0");
    }

    #[test]
    fn chances_are_accepted_up_to_their_exact_limits() {
        fn only<const N: usize>(k: usize, chance: f64) -> [f64; N] {
            let mut chances = [0.0; N];
            chances[k] = chance;
            chances
        }
        let makes = |params: &Params| {
            GeneratorSet::standard()
                .generate(7, &id("auth:/prime/sol/planet/r0-1-2"), params)
                .is_ok()
        };
        let region = |[settlement, ruin, cave, wild]: [f64; 4]| Params::Region {
            body: BODY,
            params: RegionParams {
                settlement,
                ruin,
                cave,
                wild,
            },
        };
        let site = |[building, container, item]: [f64; 3]| Params::Site {
            kind: SiteKind::Settlement,
            params: site_params(building, container, item),
        };
        // Each limit of one chance, and the next value outside it.
        for pair in [[0.0, 0.0_f64.next_down()], [1.0, 1.0_f64.next_up()]] {
            let regions = (0..4).map(|k| pair.map(|chance| region(only(k, chance))));
            let sites = (0..3).map(|k| pair.map(|chance| site(only(k, chance))));
            for [limit, outside] in regions.chain(sites) {
                assert!(makes(&limit), "refused: {limit:?}");
                assert!(!makes(&outside), "accepted: {outside:?}");
            }
        }
        // The same for the sum of a region's chances. Each chance is within its own limits.
        let most = 1.0_f64 + 1e-9;
        let over = most.next_up();
        let [limit, outside] = [[1.0, 1e-9, 0.0, 0.0], [1.0, over - 1.0, 0.0, 0.0]];
        let sums = [limit, outside].map(|chances| chances.iter().sum::<f64>());
        assert_eq!(sums, [most, over]);
        assert!(makes(&region(limit)), "refused: {limit:?}");
        assert!(!makes(&region(outside)), "accepted: {outside:?}");
    }

    #[test]
    fn an_item_kind_with_a_nul_is_refused() {
        for kind in SITE_KINDS {
            let params = SiteParams {
                item_kinds: vec!["rope".into(), "la\0mp".into()],
                ..SiteParams::default()
            };
            let params = Params::Site { kind, params };
            let made = GeneratorSet::standard().generate(7, &id("gen:/prime/site-0"), &params);
            let error = made.unwrap_err().to_string();
            assert!(error.contains(r#""la\0mp""#), "{kind:?}: {error}");
        }
    }

    #[test]
    fn more_than_31_port_slots_are_refused() {
        let made = |ports| {
            let params = Params::Port {
                body: BODY,
                params: PortParams { ports },
            };
            GeneratorSet::standard().generate(7, &id("auth:/prime/sol/planet"), &params)
        };
        let Ok(Content::Port(slots)) = made(31) else {
            panic!("31 port slots are refused");
        };
        assert_eq!(slots.len(), 31);
        for ports in [32, u32::MAX] {
            let error = made(ports).unwrap_err().to_string();
            let expected = format!("a body has at most 31 port slots, not {ports}");
            assert_eq!(error, expected);
        }
    }

    #[test]
    fn more_than_a_thousand_residents_are_refused() {
        let all = buildings(7, SiteKind::Settlement, site_params(1.0, 0.0, 0.0));
        assert_eq!(residents(7, &all, 1_000).len(), 1_000);
        let homes_and_works: Vec<_> = all.into_iter().map(|b| (b.id, b.kind)).collect();
        // The largest count is last: without the check it exhausts memory.
        for residents in [1_001, u32::MAX] {
            for buildings in [Vec::new(), homes_and_works.clone()] {
                let params = Params::Resident {
                    buildings,
                    params: ResidentParams { residents },
                };
                let made = GeneratorSet::standard().generate(7, &id("gen:/prime/site-0"), &params);
                let error = made.unwrap_err().to_string();
                assert!(error.contains(&residents.to_string()), "{error}");
            }
        }
    }

    #[test]
    fn a_generator_refuses_the_parameters_of_another() {
        for generator in GeneratorSet::standard().iter() {
            for (parent, params) in inputs() {
                let made = generator.generate(7, &parent, &params);
                assert_eq!(made.is_ok(), params.generator() == generator.name());
            }
        }
    }

    #[test]
    fn every_kind_of_site_occurs_as_often_as_its_chance_says() {
        let mut found = BTreeMap::new();
        for i in 0..1_000 {
            for site in sites(7, Region { face: 2, i, j: 5 }, RegionParams::default()) {
                *found.entry(site.kind.name()).or_insert(0) += 1;
            }
        }
        for (kind, chance) in [
            ("settlement", 0.1),
            ("ruin", 0.15),
            ("cave", 0.15),
            ("wild", 0.2),
        ] {
            let share = f64::from(found[kind]) / 4_000.0;
            assert!((share - chance).abs() < 0.03, "{kind}: {share}");
        }
    }

    #[test]
    fn a_full_settlement_has_all_its_slots() {
        let all = buildings(7, SiteKind::Settlement, site_params(1.0, 1.0, 1.0));
        let slots: Vec<_> = all.iter().map(|b| b.id.slot()).collect();
        let expected = [
            "house-1",
            "house-2",
            "house-3",
            "house-4",
            "house-5",
            "house-6",
            "house-7",
            "house-8",
            "workshop-1",
            "workshop-2",
            "workshop-3",
            "store-1",
        ];
        assert_eq!(slots, expected);
        for building in &all {
            assert_eq!(building.containers.len(), 2);
            assert_eq!(building.items.len(), 3);
            assert!(building.containers.iter().all(|c| c.items.len() == 3));
        }
        let item = &all[0].containers[1].items[2];
        assert_eq!(
            item.id.as_str(),
            "gen:/prime/site-0/house-1/locker-2/item-3"
        );
    }

    #[test]
    fn without_item_kinds_there_are_no_items() {
        let params = SiteParams {
            item_kinds: Vec::new(),
            ..site_params(1.0, 1.0, 1.0)
        };
        for building in buildings(7, SiteKind::Settlement, params) {
            assert!(building.items.is_empty());
            assert!(building.containers.iter().all(|c| c.items.is_empty()));
        }
    }

    #[test]
    fn nobody_lives_where_there_is_no_home_or_no_work() {
        let all = buildings(7, SiteKind::Settlement, site_params(1.0, 0.0, 0.0));
        let (homes, works) = all.split_at(8);
        assert_eq!(residents(7, homes, 5), []);
        assert_eq!(residents(7, works, 5), []);
        assert_eq!(residents(7, &all, 5).len(), 5);
    }

    proptest! {
        #[test]
        fn the_same_seed_gives_the_same_hash(seed: u64) {
            for (parent, params) in inputs() {
                let hash = || {
                    let made = GeneratorSet::standard().generate(seed, &parent, &params);
                    made.unwrap().hash().unwrap()
                };
                prop_assert_eq!(hash(), hash());
            }
        }

        #[test]
        fn terrain_is_bounded_and_has_no_steps(seed: u64, a in -1.0..1.0, b in -1.0..1.0, face in 0u8..6) {
            let terrain = terrain(seed, TerrainParams::default());
            let one = NonZeroU32::MIN;
            let at = |part: f64| {
                let region = Region { face, i: 0, j: 0 };
                terrain.height(region.direction(one, [part, (b + 1.0) / 2.0]))
            };
            let part = (a + 1.0) / 2.0;
            prop_assert!(at(part).abs() <= 2.0 * 1.04 * 2_000.0);
            // A step of about a metre.
            prop_assert!((at(part) - at(part + 2e-7)).abs() < 1.0);
        }

        #[test]
        fn another_octave_only_adds_detail(seed: u64, octaves in 0u32..12, i in 0u32..1_000, j in 0u32..1_000) {
            let of = |octaves| terrain(seed, TerrainParams { octaves, ..TerrainParams::default() });
            let direction = Region { face: 1, i, j }.direction(BODY.region_grid, [0.3, 0.6]);
            let added = of(octaves + 1).height(direction) - of(octaves).height(direction);
            let most = 1.04 * 2_000.0 / f64::from(1u32 << octaves);
            prop_assert!(added.abs() <= most, "{added} {most}");
        }

        #[test]
        fn a_site_is_in_its_region_and_apart_from_the_others(
            seed: u64, face in 0u8..6, i in 0u32..1_000, j in 0u32..1_000,
        ) {
            let region = Region { face, i, j };
            let full = RegionParams { settlement: 0.25, ruin: 0.25, cave: 0.25, wild: 0.25 };
            let sites = sites(seed, region, full);
            let slots: Vec<_> = sites.iter().map(|site| site.id.slot()).collect();
            prop_assert_eq!(slots, ["site-0", "site-1", "site-2", "site-3"]);
            for (k, site) in sites.iter().enumerate() {
                prop_assert_eq!(Region::at(site.direction, BODY.region_grid), region);
                prop_assert_eq!(&site.id, &id("gen:/prime/sol/planet").child(&region.slot()).unwrap().child(site.id.slot()).unwrap());
                for other in &sites[..k] {
                    let apart = [0, 1, 2].map(|k| BODY.radius * (site.direction[k] - other.direction[k]));
                    let apart = apart.iter().map(|x| x * x).sum::<f64>().sqrt();
                    prop_assert!(apart > 400.0, "{apart}");
                }
            }
        }

        #[test]
        fn a_site_slot_does_not_change_its_siblings(seed: u64, wild in 0.0..0.5, more in 0.0..0.1) {
            // A higher chance for the last kind fills empty slots.
            let of = |wild| sites(seed, Region { face: 3, i: 4, j: 5 }, RegionParams { wild, ..RegionParams::default() });
            let (few, many) = (of(wild), of(wild + more));
            prop_assert!(few.iter().all(|site| many.contains(site)));
        }

        #[test]
        fn a_building_container_or_item_slot_does_not_change_its_siblings(
            seed: u64, kind in any_site_kind(), few in [0.0..=1.0, 0.0..=1.0, 0.0..=1.0],
        ) {
            let of = |[building, container, item]: [f64; 3]| buildings(seed, kind, site_params(building, container, item));
            let all = of([1.0; 3]);
            for building in of(few) {
                let full = all.iter().find(|b| b.id == building.id).unwrap();
                prop_assert_eq!(
                    (building.kind, building.position, building.footprint),
                    (full.kind, full.position, full.footprint)
                );
                prop_assert!(building.items.iter().all(|item| full.items.contains(item)));
                for container in &building.containers {
                    let full = full.containers.iter().find(|c| c.id == container.id).unwrap();
                    prop_assert_eq!(container.position, full.position);
                    prop_assert!(container.items.iter().all(|item| full.items.contains(item)));
                }
            }
        }

        #[test]
        fn a_new_item_kind_changes_only_the_items_that_become_it(seed: u64, place in 0usize..4) {
            let mut params = site_params(1.0, 0.0, 1.0);
            let before = buildings(seed, SiteKind::Ruin, params.clone());
            params.item_kinds.insert(place, "wrench".into());
            let after = buildings(seed, SiteKind::Ruin, params);
            for (old, new) in before.iter().zip(&after).flat_map(|(a, b)| a.items.iter().zip(&b.items)) {
                prop_assert!(old == new || new.kind == "wrench", "{old:?} {new:?}");
            }
        }

        #[test]
        fn a_site_has_its_things_in_place(seed: u64, kind in any_site_kind(), chance in 0.0..=1.0) {
            let site = id("gen:/prime/site-0");
            let buildings = buildings(seed, kind, site_params(chance, chance, chance));
            let has_none = matches!(kind, SiteKind::Wild | SiteKind::Anomaly);
            prop_assert_eq!(buildings.is_empty(), has_none);
            for (k, building) in buildings.iter().enumerate() {
                prop_assert_eq!(&building.id, &site.child(building.id.slot()).unwrap());
                for other in &buildings[..k] {
                    let gap = [0, 1].map(|axis| {
                        (building.position[axis] - other.position[axis]).abs()
                            - (building.footprint[axis] + other.footprint[axis]) / 2.0
                    });
                    prop_assert!(gap[0] > 2.0 || gap[1] > 2.0, "{building:?} {other:?}");
                }
                let inside = |position: [f64; 2]| {
                    (0..2).all(|axis| (position[axis] - building.position[axis]).abs() < building.footprint[axis] / 2.0)
                };
                for item in &building.items {
                    prop_assert!(inside(item.position));
                    prop_assert_eq!(&item.id, &building.id.child(item.id.slot()).unwrap());
                }
                for container in &building.containers {
                    prop_assert!(inside(container.position));
                    prop_assert_eq!(&container.id, &building.id.child(container.id.slot()).unwrap());
                    for item in &container.items {
                        prop_assert_eq!(item.position, container.position);
                        prop_assert_eq!(&item.id, &container.id.child(item.id.slot()).unwrap());
                    }
                }
            }
        }

        #[test]
        fn a_site_is_around_its_centre(seed: u64) {
            for kind in [SiteKind::Settlement, SiteKind::Ruin, SiteKind::Cave] {
                let buildings = buildings(seed, kind, site_params(1.0, 0.0, 0.0));
                for axis in 0..2 {
                    // A building is at most this far from the middle of its lot, so
                    // the mean of all buildings is that near to the mean of all lots.
                    let most = (LOT - GAP - 6.0) / 2.0;
                    let sum: f64 = buildings.iter().map(|b| b.position[axis]).sum();
                    let mean = sum / buildings.len() as f64;
                    prop_assert!(mean.abs() <= most, "{kind:?}: {mean}");
                }
            }
        }

        #[test]
        fn a_resident_has_a_home_a_work_and_a_shift(seed: u64, chance in 0.0..=1.0) {
            let site = id("gen:/prime/site-0");
            let buildings = buildings(seed, SiteKind::Settlement, site_params(chance, 0.0, 0.0));
            let kind = |id: &PathId| buildings.iter().find(|b| b.id == *id).unwrap().kind;
            let residents = residents(seed, &buildings, 12);
            prop_assert_eq!(residents.len(), 12);
            for (k, resident) in (1..).zip(&residents) {
                prop_assert_eq!(&resident.id, &site.child(&format!("resident-{k}")).unwrap());
                prop_assert_eq!(kind(&resident.home), BuildingKind::House);
                prop_assert!(matches!(kind(&resident.work), BuildingKind::Workshop | BuildingKind::Store));
                prop_assert!(resident.shift_length > 0);
                prop_assert!(resident.shift_start + resident.shift_length <= 24);
            }
        }

        #[test]
        fn a_resident_or_building_slot_does_not_change_other_residents(
            seed: u64, few in 0u32..12, gone in 0usize..12,
        ) {
            let mut buildings = buildings(seed, SiteKind::Settlement, site_params(1.0, 0.0, 0.0));
            let all = residents(seed, &buildings, 12);
            prop_assert_eq!(&residents(seed, &buildings, few), &all[..few as usize]);
            // The one store is not the only work, and house-1 not the only home.
            let gone = buildings.remove(gone).id;
            for (before, after) in all.iter().zip(residents(seed, &buildings, 12)) {
                if before.home != gone {
                    prop_assert_eq!(&before.home, &after.home);
                }
                if before.work != gone {
                    prop_assert_eq!(&before.work, &after.work);
                }
                prop_assert_eq!(before.shift_start, after.shift_start);
            }
        }

        #[test]
        fn worlds_differ_by_seed(seed: u64) {
            let set = GeneratorSet::standard();
            for (parent, params) in inputs() {
                let content = |seed| set.generate(seed, &parent, &params).unwrap();
                prop_assert!((1..9).any(|k| content(seed) != content(seed ^ k)));
            }
        }
    }
}
