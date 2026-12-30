//! The generator `species`: the biomes of a body and the species that live in them. The
//! decisions behind it are in `docs/adr/0022-life-wildlife-and-combat.md`, "Wildlife".

use std::fmt;

use super::{Content, GenerateError, Generator, Params, floats, pick, slot_rng};
use crate::{
    determinism::{ContentHasher, NonFinite, Rng},
    environment::Environment,
    lookup::unit,
    path_id::PathId,
};

pub(super) const SPECIES: &str = "species";

/// The most species slots that a body has.
pub const MOST_SPECIES: u32 = 32;

/// The bands of latitude end where the sine of it is this: at 30 and about 61 degrees.
const TEMPERATE: f64 = 0.5;
const POLAR: f64 = 0.875;
/// In metres above the reference radius: the highland is from this up.
const HIGHLAND: f64 = 1_000.0;
/// In pascals: no generated species lives in less air.
const LEAST_PRESSURE: f64 = 1_000.0;
/// In kelvin: no generated species lives in a band that is colder or warmer.
const LIVABLE: std::ops::RangeInclusive<f64> = 230.0..=320.0;
/// How likely it is that a species also lives in a biome that is not its first.
const SPREAD: f64 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub struct SpeciesParams {
    /// How many species slots a body has, `species-1` and up, at most [`MOST_SPECIES`].
    pub species: u32,
}

impl Default for SpeciesParams {
    fn default() -> Self {
        Self { species: 6 }
    }
}

/// A band of latitude and height on a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiomeKind {
    EquatorialLowland,
    EquatorialHighland,
    TemperateLowland,
    TemperateHighland,
    PolarLowland,
    PolarHighland,
}

impl BiomeKind {
    pub const ALL: [Self; 6] = [
        Self::EquatorialLowland,
        Self::EquatorialHighland,
        Self::TemperateLowland,
        Self::TemperateHighland,
        Self::PolarLowland,
        Self::PolarHighland,
    ];

    /// As the `biomes` of a `species` record have it.
    pub fn name(self) -> &'static str {
        match self {
            Self::EquatorialLowland => "equatorial-lowland",
            Self::EquatorialHighland => "equatorial-highland",
            Self::TemperateLowland => "temperate-lowland",
            Self::TemperateHighland => "temperate-highland",
            Self::PolarLowland => "polar-lowland",
            Self::PolarHighland => "polar-highland",
        }
    }

    /// The band at the body-fixed `direction`, of any length, and at `height` in metres above
    /// the body's reference radius. `None` if `direction` is zero or not finite.
    pub fn at(direction: [f64; 3], height: f64) -> Option<Self> {
        let sine = unit(direction)[2].abs();
        if sine.is_nan() {
            return None;
        }
        let latitude = usize::from(sine >= TEMPERATE) + usize::from(sine >= POLAR);
        Some(Self::ALL[2 * latitude + usize::from(height >= HIGHLAND)])
    }
}

impl fmt::Display for BiomeKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A biome of one body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biome {
    pub kind: BiomeKind,
    /// The mean in the band, in kelvin.
    pub temperature: f64,
}

impl Biome {
    /// The biome of this kind on a body with this environment.
    pub fn new(kind: BiomeKind, environment: &Environment) -> Self {
        // The lowlands, weighted by the area of each band of latitude, have the body's mean.
        let offset = match kind {
            BiomeKind::EquatorialLowland => 10.0,
            BiomeKind::EquatorialHighland => 0.0,
            BiomeKind::TemperateLowland => -5.0,
            BiomeKind::TemperateHighland => -15.0,
            BiomeKind::PolarLowland => -25.0,
            BiomeKind::PolarHighland => -35.0,
        };
        let temperature = environment.temperature + offset;
        Self {
            kind,
            temperature: if temperature > 0.0 { temperature } else { 0.0 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyPlan {
    Biped,
    Quadruped,
    Hexapod,
    Winged,
}

impl BodyPlan {
    pub const ALL: [Self; 4] = [Self::Biped, Self::Quadruped, Self::Hexapod, Self::Winged];

    pub fn name(self) -> &'static str {
        match self {
            Self::Biped => "biped",
            Self::Quadruped => "quadruped",
            Self::Hexapod => "hexapod",
            Self::Winged => "winged",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diet {
    Plants,
    Meat,
    Both,
}

impl Diet {
    pub const ALL: [Self; 3] = [Self::Plants, Self::Meat, Self::Both];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plants => "plants",
            Self::Meat => "meat",
            Self::Both => "both",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behaviour {
    Grazer,
    Herd,
    PackHunter,
    Flier,
}

impl Behaviour {
    pub const ALL: [Self; 4] = [Self::Grazer, Self::Herd, Self::PackHunter, Self::Flier];

    pub fn name(self) -> &'static str {
        match self {
            Self::Grazer => "grazer",
            Self::Herd => "herd",
            Self::PackHunter => "pack-hunter",
            Self::Flier => "flier",
        }
    }
}

/// One species of a body. Its values are those of the fields of a `species` record.
#[derive(Clone, Debug, PartialEq)]
pub struct Species {
    /// The ID of the body plus the slot.
    pub id: PathId,
    pub body_plan: BodyPlan,
    /// The length of an animal, in metres.
    pub size: f64,
    pub diet: Diet,
    pub behaviour: Behaviour,
    /// The most that an animal moves, in metres per second.
    pub speed: f64,
    /// Animals per square kilometre of a biome that they live in.
    pub density: f64,
    /// The biomes that it lives in, each once, in the order of [`BiomeKind::ALL`].
    pub biomes: Vec<BiomeKind>,
    /// The girth, the length of the limbs and the size of the head, each as a share of `size`.
    pub proportions: [f64; 3],
    /// As `0xRRGGBB`.
    pub colour: u32,
}

/// What `species` makes of a body.
#[derive(Clone, Debug, PartialEq)]
pub struct Wildlife {
    /// One of each kind, in the order of [`BiomeKind::ALL`].
    pub biomes: [Biome; 6],
    pub species: Vec<Species>,
}

impl Wildlife {
    pub(super) fn write(&self, hasher: &mut ContentHasher) -> Result<(), NonFinite> {
        for biome in &self.biomes {
            hasher.str(biome.kind.name());
            hasher.f64(biome.temperature)?;
        }
        hasher.len(self.species.len());
        for species in &self.species {
            // Named one by one, so that a new field does not compile until it is hashed.
            let Species {
                id,
                body_plan,
                size,
                diet,
                behaviour,
                speed,
                density,
                biomes,
                proportions,
                colour,
            } = species;
            hasher.str(id.as_str());
            hasher.str(body_plan.name());
            hasher.str(diet.name());
            hasher.str(behaviour.name());
            floats(hasher, &[*size, *speed, *density])?;
            floats(hasher, proportions)?;
            hasher.len(biomes.len());
            for biome in biomes {
                hasher.str(biome.name());
            }
            hasher.u64((*colour).into());
        }
        Ok(())
    }
}

pub(super) struct SpeciesGenerator;

impl Generator for SpeciesGenerator {
    fn name(&self) -> &'static str {
        SPECIES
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
        let Params::Species {
            environment,
            params,
        } = params
        else {
            return Err(GenerateError::wrong_params(SPECIES, params));
        };
        if params.species > MOST_SPECIES {
            return Err(GenerateError(format!(
                "a body has at most {MOST_SPECIES} species slots, not {}",
                params.species
            )));
        }
        let biomes = BiomeKind::ALL.map(|kind| Biome::new(kind, environment));
        let livable: Vec<BiomeKind> = biomes
            .iter()
            .filter(|biome| {
                environment.pressure >= LEAST_PRESSURE && LIVABLE.contains(&biome.temperature)
            })
            .map(|biome| biome.kind)
            .collect();

        let mut species = Vec::new();
        for k in 1..=params.species {
            let slot = format!("species-{k}");
            let id = parent.child(&slot)?;
            // With nowhere to live, the slot is empty.
            let Some(&first) = pick(world_seed, &id, SPECIES, livable.iter()) else {
                continue;
            };
            let mut rng = slot_rng(world_seed, parent, SPECIES, &slot);
            species.push(one(&mut rng, id, first, &livable));
        }
        Ok(Content::Species(Wildlife { biomes, species }))
    }
}

/// The species of one slot. It lives in `first`, and each biome of `livable` can be one more.
/// Every draw is made whatever the body is like, so that a changed environment changes only the
/// biomes.
fn one(rng: &mut Rng, id: PathId, first: BiomeKind, livable: &[BiomeKind]) -> Species {
    let colour = rng.below(1 << 24) as u32;
    let behaviour = Behaviour::ALL[rng.below(4) as usize];
    let walker = [BodyPlan::Biped, BodyPlan::Quadruped, BodyPlan::Hexapod][rng.below(3) as usize];
    let any = Diet::ALL[rng.below(3) as usize];
    // The size in metres, the speed in metres per second and the animals per square kilometre.
    let (body_plan, diet, ranges) = match behaviour {
        Behaviour::Grazer => (walker, Diet::Plants, [[0.3, 4.0], [1.0, 8.0], [1.0, 20.0]]),
        Behaviour::Herd => (walker, Diet::Plants, [[0.5, 3.0], [2.0, 12.0], [5.0, 50.0]]),
        Behaviour::PackHunter => (walker, Diet::Meat, [[0.5, 2.5], [4.0, 15.0], [0.1, 2.0]]),
        Behaviour::Flier => (
            BodyPlan::Winged,
            any,
            [[0.1, 1.5], [5.0, 20.0], [1.0, 30.0]],
        ),
    };
    let mut between = |[low, high]: [f64; 2]| low + (high - low) * rng.unit();
    let [size, speed, density] = ranges.map(&mut between);
    let proportions = [[0.2, 1.0]; 3].map(&mut between);
    let spread = BiomeKind::ALL.map(|_| rng.unit() < SPREAD);
    let biomes = BiomeKind::ALL.into_iter().zip(spread);
    let biomes = biomes
        .filter(|&(kind, also)| kind == first || (also && livable.contains(&kind)))
        .map(|(kind, _)| kind)
        .collect();
    Species {
        id,
        body_plan,
        size,
        diet,
        behaviour,
        speed,
        density,
        biomes,
        proportions,
        colour,
    }
}
