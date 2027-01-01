//! The generator `system`: the star, the planets and the moons of one system, each with its
//! motion, its size, its gravity and its environment. The decisions behind it are in
//! `docs/adr/0019-generated-systems.md`.

use std::{
    f64::consts::{PI, TAU},
    num::NonZeroU32,
};

use super::{Content, GenerateError, Generator, Params, check_chances, floats, slot_rng};
use crate::{
    celestial::{Orbit, Rotation},
    determinism::{ContentHasher, NonFinite, Rng},
    environment::Environment,
    path_id::PathId,
};

pub(super) const SYSTEM: &str = "system";

/// The planet slots of a system: `planet-1` to `planet-8`.
const MOST_PLANETS: u32 = 8;
/// The moon slots of a planet: `planet-<k>-moon-1` to `planet-<k>-moon-4`.
const MOST_MOONS: u32 = 4;

/// The radius of a moon is from this, the smallest of a body that has regions, to
/// `LARGEST_MOON`. The loader tries the terrain at this and at [`LARGEST_RADIUS`].
pub(crate) const SMALLEST_RADIUS: f64 = 200_000.0;
const LARGEST_MOON: f64 = 2.0e6;
/// The radius of a planet is from this to [`LARGEST_RADIUS`].
const SMALLEST_PLANET: f64 = 2.5e6;
pub(crate) const LARGEST_RADIUS: f64 = 8.0e6;

#[derive(Clone, Debug, PartialEq)]
pub struct SystemParams {
    /// How likely it is that a planet slot is filled. From 0 to 1, both included.
    pub planet_chance: f64,
    /// How likely it is that a moon slot of a planet is filled, if its orbit is near enough to
    /// the planet. From 0 to 1, both included.
    pub moon_chance: f64,
}

impl Default for SystemParams {
    fn default() -> Self {
        Self {
            planet_chance: 0.6,
            moon_chance: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Star,
    Planet,
    Moon,
}

impl BodyKind {
    /// As the `kind` of a `body` record has it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Star => "star",
            Self::Planet => "planet",
            Self::Moon => "moon",
        }
    }

    /// The kind that has this [`BodyKind::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        let kinds = [Self::Star, Self::Planet, Self::Moon];
        kinds.into_iter().find(|kind| kind.name() == name)
    }
}

/// A generated body. Its values are those of the fields of a `body` record.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemBody {
    /// The ID of the system plus the slot.
    pub id: PathId,
    pub kind: BodyKind,
    /// The body that it goes round. The star has none: it is at the origin of the system.
    pub parent: Option<PathId>,
    /// In metres.
    pub radius: f64,
    /// The star has no regions.
    pub region_grid: Option<NonZeroU32>,
    /// In m^3/s^2.
    pub gm: f64,
    pub rotation: Rotation,
    /// Round `parent`.
    pub orbit: Option<Orbit>,
    pub environment: Environment,
}

impl SystemBody {
    pub(super) fn write(&self, hasher: &mut ContentHasher) -> Result<(), NonFinite> {
        // Named one by one, so that a new field does not compile until it is hashed.
        let Self {
            id,
            kind,
            parent,
            radius,
            region_grid,
            gm,
            rotation: Rotation { period, axial_tilt },
            orbit,
            environment:
                Environment {
                    pressure,
                    oxygen,
                    temperature,
                    radiation,
                    toxicity,
                },
        } = self;
        hasher.str(id.as_str());
        hasher.str(kind.name());
        hasher.len(parent.iter().len());
        if let Some(parent) = parent {
            hasher.str(parent.as_str());
        }
        hasher.u64(region_grid.map_or(0, |grid| grid.get().into()));
        floats(hasher, &[*radius, *gm, *period, *axial_tilt])?;
        hasher.len(orbit.iter().len());
        if let Some(Orbit {
            semi_major_axis,
            eccentricity,
            inclination,
            ascending_node,
            argument_of_periapsis,
            mean_anomaly_at_epoch,
        }) = orbit
        {
            floats(
                hasher,
                &[
                    *semi_major_axis,
                    *eccentricity,
                    *inclination,
                    *ascending_node,
                    *argument_of_periapsis,
                    *mean_anomaly_at_epoch,
                ],
            )?;
        }
        floats(
            hasher,
            &[*pressure, *oxygen, *temperature, *radiation, *toxicity],
        )
    }
}

/// The gravitational constant, in m^3/(kg s^2).
const G: f64 = 6.6743e-11;
/// Of the Sun: the unit of the mass of a star, of its size and of distances from it.
const SUN_GM: f64 = 1.327_124_4e20;
const SUN_RADIUS: f64 = 6.957e8;
const SUN_TEMPERATURE: f64 = 5_772.0;
const AU: f64 = 1.495_978_707e11;
/// At 1 AU from a star as bright as the Sun, without air: kelvin, and sieverts per hour.
const TEMPERATURE: f64 = 278.6;
const DOSE: f64 = 6.0e-5;
/// The pressure of air that halves the dose at the ground, in pascals.
const SHIELD: f64 = 1_000.0;
/// The mass of a star is from this to one Sun more.
const LEAST_MASS: f64 = 0.5;

/// The semi-major axis of the first planet slot, in metres, before its jitter.
const FIRST_PLANET: f64 = 0.3 * AU;
/// That of the first moon slot, in radii of its planet, before its jitter.
const FIRST_MOON: f64 = 15.0;
/// Each slot is this many times as far out as the one before, before the jitter.
const SPACING: f64 = 1.7;
/// A semi-major axis is this part more or less, at most.
const JITTER: f64 = 0.05;
/// The part of the radius of a planet's Hill sphere that no moon goes out of.
const HILL_PART: f64 = 1.0 / 3.0;
/// In metres: what `region_grid` makes the regions of a body about as wide as.
const REGION: f64 = 3_000.0;
/// How likely it is that a planet has no air.
const AIRLESS: f64 = 0.3;

pub(super) struct SystemGenerator;

impl Generator for SystemGenerator {
    fn name(&self) -> &'static str {
        SYSTEM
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
        let Params::System { params } = params else {
            return Err(GenerateError::wrong_params(SYSTEM, params));
        };
        check_chances(&[params.planet_chance, params.moon_chance])?;
        let rng = |slot: &str| slot_rng(world_seed, parent, SYSTEM, slot);
        let (star, luminosity) = star(&mut rng("star"), parent.child("star")?);
        let (star_id, star_gm) = (star.id.clone(), star.gm);

        let mut bodies = vec![star];
        for k in 1..=MOST_PLANETS {
            let slot = format!("planet-{k}");
            let mut draw = rng(&slot);
            if draw.unit() >= params.planet_chance {
                continue;
            }
            let radius = between(&mut draw, SMALLEST_PLANET, LARGEST_RADIUS);
            let gm = gm(radius, between(&mut draw, 3_500.0, 6_000.0));
            let orbit = orbit(&mut draw, FIRST_PLANET, k, 0.08, 0.05);
            let rotation = Rotation {
                period: between(&mut draw, 4.0e4, 2.0e5),
                axial_tilt: between(&mut draw, 0.0, 0.5),
            };
            let distance = orbit.semi_major_axis;
            let environment = environment(Some(&mut draw), luminosity, distance);
            let id = parent.child(&slot)?;
            // The room that the planet has for moons, round it.
            let hill = orbit.semi_major_axis
                * (1.0 - orbit.eccentricity)
                * libm::cbrt(gm / (3.0 * star_gm));
            bodies.push(SystemBody {
                id: id.clone(),
                kind: BodyKind::Planet,
                parent: Some(star_id.clone()),
                radius,
                region_grid: Some(region_grid(radius)),
                gm,
                rotation,
                orbit: Some(orbit),
                environment,
            });

            for m in 1..=MOST_MOONS {
                let slot = format!("{}-moon-{m}", id.slot());
                let mut draw = rng(&slot);
                if draw.unit() >= params.moon_chance {
                    continue;
                }
                let orbit = self::orbit(&mut draw, FIRST_MOON * radius, m, 0.05, 0.1);
                if orbit.semi_major_axis * (1.0 + orbit.eccentricity) > hill * HILL_PART {
                    continue;
                }
                let radius = between(&mut draw, SMALLEST_RADIUS, LARGEST_MOON);
                bodies.push(SystemBody {
                    id: parent.child(&slot)?,
                    kind: BodyKind::Moon,
                    parent: Some(id.clone()),
                    radius,
                    region_grid: Some(region_grid(radius)),
                    gm: self::gm(radius, between(&mut draw, 1_500.0, 4_000.0)),
                    rotation: Rotation {
                        period: between(&mut draw, 1.0e5, 6.0e5),
                        axial_tilt: between(&mut draw, 0.0, 0.1),
                    },
                    orbit: Some(orbit),
                    // As far from the star as its planet, and too small to hold air.
                    environment: self::environment(None, luminosity, distance),
                });
            }
        }
        Ok(Content::System(bodies))
    }
}

/// The star, and how bright it is in Suns.
fn star(rng: &mut Rng, id: PathId) -> (SystemBody, f64) {
    let mass = between(rng, LEAST_MASS, LEAST_MASS + 1.0);
    // In Suns: a radius of mass^0.75 and a brightness of mass^3.5.
    let radius = SUN_RADIUS * libm::sqrt(mass * libm::sqrt(mass));
    let luminosity = mass * mass * mass * libm::sqrt(mass);
    let body = SystemBody {
        id,
        kind: BodyKind::Star,
        parent: None,
        radius,
        region_grid: None,
        gm: mass * SUN_GM,
        rotation: Rotation {
            period: between(rng, 1.0e6, 3.0e6),
            axial_tilt: between(rng, 0.0, 0.2),
        },
        orbit: None,
        environment: Environment {
            pressure: 0.0,
            oxygen: 0.0,
            temperature: SUN_TEMPERATURE * libm::sqrt(mass),
            radiation: dose(luminosity, radius),
            toxicity: 0.0,
        },
    };
    (body, luminosity)
}

/// A number from `low` to `high`, each as likely as another.
fn between(rng: &mut Rng, low: f64, high: f64) -> f64 {
    low + (high - low) * rng.unit()
}

/// The `gm` of a ball of this radius and of this density in kg/m^3.
fn gm(radius: f64, density: f64) -> f64 {
    G * 4.0 / 3.0 * PI * radius * radius * radius * density
}

/// The orbit of slot `k`, counted from 1, when that of slot 1 has about `first` as its
/// semi-major axis.
fn orbit(rng: &mut Rng, first: f64, k: u32, eccentricity: f64, inclination: f64) -> Orbit {
    let step = (1..k).fold(first, |axis, _| axis * SPACING);
    Orbit {
        semi_major_axis: step * between(rng, 1.0 - JITTER, 1.0 + JITTER),
        eccentricity: between(rng, 0.0, eccentricity),
        inclination: between(rng, 0.0, inclination),
        ascending_node: between(rng, 0.0, TAU),
        argument_of_periapsis: between(rng, 0.0, TAU),
        mean_anomaly_at_epoch: between(rng, 0.0, TAU),
    }
}

/// A face of the cube covers a quarter of the way round the body.
fn region_grid(radius: f64) -> NonZeroU32 {
    let regions = (PI / 2.0 * radius / REGION + 0.5).floor() as u32;
    NonZeroU32::new(regions).unwrap_or(NonZeroU32::MIN)
}

/// The radiation at this distance in metres from a star, without air.
fn dose(luminosity: f64, distance: f64) -> f64 {
    let au = distance / AU;
    DOSE * luminosity / (au * au)
}

/// What a body at this distance from its star is like. With `air`, it can hold some, and the
/// numbers are drawn from it.
fn environment(air: Option<&mut Rng>, luminosity: f64, distance: f64) -> Environment {
    let mut gases = [0.0; 3];
    if let Some(rng) = air
        && rng.unit() >= AIRLESS
    {
        gases = [2.0e5, 0.3, 1.0].map(|most| most * rng.unit());
    }
    let [pressure, oxygen, toxicity] = gases;
    Environment {
        pressure,
        oxygen,
        temperature: TEMPERATURE * libm::sqrt(libm::sqrt(luminosity) / (distance / AU)),
        radiation: dose(luminosity, distance) / (1.0 + pressure / SHIELD),
        toxicity,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use proptest::{prop_assert, prop_assert_eq, proptest};

    use super::*;
    use crate::generators::GeneratorSet;

    // The units, written out again: a test that took them from the code would follow a wrong one.
    const G: f64 = 6.6743e-11;
    const SUN_GM: f64 = 1.327_124_4e20;
    const SUN_RADIUS: f64 = 6.957e8;
    const AU: f64 = 1.495_978_707e11;

    fn params(planet_chance: f64, moon_chance: f64) -> Params {
        Params::System {
            params: SystemParams {
                planet_chance,
                moon_chance,
            },
        }
    }

    fn bodies(seed: u64, planet_chance: f64, moon_chance: f64) -> Vec<SystemBody> {
        let system = "gen:/prime/s3-4".parse().unwrap();
        let params = params(planet_chance, moon_chance);
        match GeneratorSet::standard().generate(seed, &system, &params) {
            Ok(Content::System(bodies)) => bodies,
            other => panic!("{other:?}"),
        }
    }

    /// Every slot that can be filled, of many seeds.
    fn full() -> impl Iterator<Item = Vec<SystemBody>> {
        (0..200).map(|seed| bodies(seed, 1.0, 1.0))
    }

    fn of_kind(bodies: &[SystemBody], kind: BodyKind) -> impl Iterator<Item = &SystemBody> {
        bodies.iter().filter(move |body| body.kind == kind)
    }

    fn parent<'a>(bodies: &'a [SystemBody], body: &SystemBody) -> &'a SystemBody {
        let id = body.parent.as_ref().unwrap();
        bodies.iter().find(|other| other.id == *id).unwrap()
    }

    /// The number of a slot, such as 3 of `planet-3` and 2 of `planet-3-moon-2`.
    fn number(body: &SystemBody) -> u32 {
        body.id.slot().rsplit_once('-').unwrap().1.parse().unwrap()
    }

    /// The least and the largest of `values`.
    fn ends(values: impl Iterator<Item = f64>) -> [f64; 2] {
        values.fold([f64::MAX, f64::MIN], |[low, high], x| {
            [
                if x < low { x } else { low },
                if x > high { x } else { high },
            ]
        })
    }

    #[test]
    fn every_body_is_in_its_slot_directly_under_the_system() {
        let mut slots = BTreeSet::new();
        for system in full() {
            assert_eq!(system[0].id.as_str(), "gen:/prime/s3-4/star");
            assert_eq!(system[0].kind, BodyKind::Star);
            assert_eq!((&system[0].parent, system[0].orbit), (&None, None));
            let planets: Vec<_> = of_kind(&system, BodyKind::Planet).map(number).collect();
            assert_eq!(planets, (1..=8).collect::<Vec<_>>());
            // Each slot has draws of its own.
            let periods: BTreeSet<_> = system.iter().map(|b| b.rotation.period.to_bits()).collect();
            assert_eq!(periods.len(), system.len());
            let mut last_planet = None;
            for body in &system[1..] {
                let slot = body.id.slot().to_owned();
                assert_eq!(body.id.as_str(), format!("gen:/prime/s3-4/{slot}"));
                let parent = parent(&system, body);
                match body.kind {
                    BodyKind::Planet => {
                        last_planet = Some(&body.id);
                        assert_eq!(slot, format!("planet-{}", number(body)));
                        assert_eq!(parent.kind, BodyKind::Star);
                    }
                    BodyKind::Moon => {
                        // Each planet has its moons after it.
                        assert_eq!(body.parent.as_ref(), last_planet, "{slot}");
                        assert_eq!(parent.kind, BodyKind::Planet);
                        assert!((1..=4).contains(&number(body)), "{slot}");
                        let of = parent.id.slot();
                        assert_eq!(slot, format!("{of}-moon-{}", number(body)));
                    }
                    BodyKind::Star => panic!("a second star: {body:?}"),
                }
                slots.insert(slot);
            }
        }
        // The last planet has room for all four moon slots.
        assert!(slots.contains("planet-8-moon-4"), "{slots:?}");
        // Another system of the same world has its own bodies.
        let other = "gen:/prime/s4-3".parse().unwrap();
        let other = GeneratorSet::standard().generate(7, &other, &params(1.0, 1.0));
        let Ok(Content::System(other)) = other else {
            panic!("{other:?}");
        };
        assert_ne!(other[0].gm, bodies(7, 1.0, 1.0)[0].gm);
    }

    #[test]
    fn a_chance_is_that_of_each_slot() {
        let mut found = [0, 0];
        for seed in 0..1_000 {
            let system = bodies(seed, 0.25, 0.0);
            found[0] += of_kind(&system, BodyKind::Planet).count();
            assert_eq!(of_kind(&system, BodyKind::Moon).count(), 0);
            // The outer planets have room for all four moon slots.
            let system = bodies(seed, 1.0, 0.25);
            let outer =
                of_kind(&system, BodyKind::Moon).filter(|moon| number(parent(&system, moon)) > 4);
            found[1] += outer.count();
        }
        let share = [found[0] as f64 / 8_000.0, found[1] as f64 / 16_000.0];
        assert!(share.iter().all(|x| (x - 0.25).abs() < 0.02), "{share:?}");
    }

    proptest! {
        /// A3 of #282.
        #[test]
        fn a_slot_does_not_depend_on_its_siblings(
            seed: u64, planets in 0.0..=1.0, moons in 0.0..=1.0,
        ) {
            let all = bodies(seed, 1.0, 1.0);
            let some = bodies(seed, planets, moons);
            for body in &some {
                let same = all.iter().find(|other| other.id == body.id);
                prop_assert_eq!(same, Some(body));
            }
            prop_assert_eq!(&bodies(seed, 0.0, moons), &all[..1]);
        }

        #[test]
        fn planet_orbits_are_spaced_by_a_fixed_ratio_and_none_cross(seed: u64) {
            let system = bodies(seed, 1.0, 1.0);
            let orbits: Vec<_> = of_kind(&system, BodyKind::Planet).map(|p| p.orbit.unwrap()).collect();
            // Its slot: 0.3 AU, then 1.7 times as far each, 5 % either way.
            let mut slot = 0.3 * AU;
            for orbit in &orbits {
                let off = orbit.semi_major_axis / slot;
                prop_assert!((0.95..1.05).contains(&off), "{}", off);
                slot *= 1.7;
            }
            for pair in orbits.windows(2) {
                let ratio = pair[1].semi_major_axis / pair[0].semi_major_axis;
                prop_assert!((1.7 * 0.95 / 1.05..=1.7 * 1.05 / 0.95).contains(&ratio), "{}", ratio);
            }
            let mut around: BTreeMap<_, Vec<Orbit>> = BTreeMap::new();
            for body in &system[1..] {
                around.entry(body.parent.clone()).or_default().push(body.orbit.unwrap());
            }
            for orbits in around.values() {
                for pair in orbits.windows(2) {
                    let [inner, outer] = [pair[0], pair[1]];
                    prop_assert!(
                        inner.semi_major_axis * (1.0 + inner.eccentricity)
                            < outer.semi_major_axis * (1.0 - outer.eccentricity)
                    );
                }
            }
        }

        #[test]
        fn a_moon_is_outside_ten_radii_of_its_planet_and_well_inside_its_hill_radius(seed: u64) {
            let system = bodies(seed, 1.0, 1.0);
            for moon in of_kind(&system, BodyKind::Moon) {
                let planet = parent(&system, moon);
                let [orbit, round] = [moon.orbit.unwrap(), planet.orbit.unwrap()];
                let near = orbit.semi_major_axis * (1.0 - orbit.eccentricity);
                let far = orbit.semi_major_axis * (1.0 + orbit.eccentricity);
                // The whole of the moon is outside the shell.
                prop_assert!(near - moon.radius > 10.0 * planet.radius, "{:?}", moon);
                let hill = round.semi_major_axis
                    * (1.0 - round.eccentricity)
                    * libm::cbrt(planet.gm / (3.0 * system[0].gm));
                prop_assert!(far <= hill / 3.0, "{} {}", far, hill);
                // Its slot: 15 radii of its planet, then 1.7 times as far each, 5 % either way.
                let slot = (1..number(moon)).fold(15.0 * planet.radius, |a, _| a * 1.7);
                let off = orbit.semi_major_axis / slot;
                prop_assert!((0.95..1.05).contains(&off), "{:?}", moon);
            }
        }
    }

    /// The moons that the test above allows are there: none is left out without cause.
    #[test]
    fn a_planet_has_every_moon_that_fits_and_an_inner_one_has_fewer() {
        let mut counts = BTreeSet::new();
        for system in full() {
            for planet in of_kind(&system, BodyKind::Planet) {
                let moons: Vec<_> = of_kind(&system, BodyKind::Moon)
                    .filter(|moon| moon.parent.as_ref() == Some(&planet.id))
                    .map(number)
                    .collect();
                let count = moons.len() as u32;
                assert_eq!(moons, (1..=count).collect::<Vec<_>>());
                let round = planet.orbit.unwrap();
                let hill = round.semi_major_axis
                    * (1.0 - round.eccentricity)
                    * libm::cbrt(planet.gm / (3.0 * system[0].gm));
                // The widest that the next slot can be: 15 radii, times 1.7 for each step,
                // with the largest jitter and eccentricity.
                let next = (0..count).fold(15.0 * planet.radius, |a, _| a * 1.7) * 1.05 * 1.05;
                assert!(count == 4 || next > hill / 3.0, "{planet:?}: {count}");
                counts.insert(count);
            }
        }
        assert!(counts.contains(&4) && counts.len() > 2, "{counts:?}");
    }

    #[test]
    fn size_and_gravity_are_in_their_ranges() {
        let systems: Vec<_> = full().collect();
        for (kind, radii, densities) in [
            (BodyKind::Planet, [2.5e6, 8.0e6], [3_500.0, 6_000.0]),
            (BodyKind::Moon, [2.0e5, 2.0e6], [1_500.0, 4_000.0]),
        ] {
            let all = || systems.iter().flat_map(|system| of_kind(system, kind));
            let radius = ends(all().map(|b| b.radius));
            // `gm` is that of a ball of this radius and density.
            let density = ends(all().map(|b| {
                let volume = 4.0 / 3.0 * PI * b.radius * b.radius * b.radius;
                b.gm / (G * volume)
            }));
            for ([low, high], [least, most]) in [(radius, radii), (density, densities)] {
                let near = (most - least) * 0.02;
                assert!(
                    low >= least * 0.999_999 && low < least + near,
                    "{kind:?}: {low}"
                );
                assert!(
                    high <= most * 1.000_001 && high > most - near,
                    "{kind:?}: {high}"
                );
            }
        }
        // The loader tries the terrain at these two, so they are the ends of what is made.
        let all = || systems.iter().flatten().filter(|b| b.region_grid.is_some());
        let [low, high] = ends(all().map(|b| b.radius));
        assert!(
            low >= SMALLEST_RADIUS && high <= LARGEST_RADIUS,
            "{low} {high}"
        );
        assert_eq!((SMALLEST_RADIUS, LARGEST_RADIUS), (2.0e5, 8.0e6));
    }

    #[test]
    fn a_body_turns_and_goes_round_within_its_ranges() {
        let systems: Vec<_> = full().collect();
        let used = |kind, value: fn(&SystemBody) -> f64, [least, most]: [f64; 2]| {
            let all = systems.iter().flat_map(|system| of_kind(system, kind));
            let [low, high] = ends(all.map(value));
            let near = (most - least) * 0.05;
            assert!(low >= least && low < least + near, "{kind:?}: {low}");
            assert!(high <= most && high > most - near, "{kind:?}: {high}");
        };
        let period = |b: &SystemBody| b.rotation.period;
        let tilt = |b: &SystemBody| b.rotation.axial_tilt;
        let eccentricity = |b: &SystemBody| b.orbit.unwrap().eccentricity;
        let inclination = |b: &SystemBody| b.orbit.unwrap().inclination;
        used(BodyKind::Star, period, [1.0e6, 3.0e6]);
        used(BodyKind::Star, tilt, [0.0, 0.2]);
        used(BodyKind::Planet, period, [4.0e4, 2.0e5]);
        used(BodyKind::Planet, tilt, [0.0, 0.5]);
        used(BodyKind::Planet, eccentricity, [0.0, 0.08]);
        used(BodyKind::Planet, inclination, [0.0, 0.05]);
        used(BodyKind::Moon, period, [1.0e5, 6.0e5]);
        used(BodyKind::Moon, tilt, [0.0, 0.1]);
        used(BodyKind::Moon, eccentricity, [0.0, 0.05]);
        used(BodyKind::Moon, inclination, [0.0, 0.1]);
        // A node, a periapsis and an anomaly can be anywhere round the circle.
        for angle in [
            (|b: &SystemBody| b.orbit.unwrap().ascending_node) as fn(&SystemBody) -> f64,
            |b| b.orbit.unwrap().argument_of_periapsis,
            |b| b.orbit.unwrap().mean_anomaly_at_epoch,
        ] {
            used(BodyKind::Planet, angle, [0.0, TAU]);
            used(BodyKind::Moon, angle, [0.0, TAU]);
        }
    }

    #[test]
    fn a_region_is_about_three_kilometres_across() {
        for system in full() {
            assert_eq!(system[0].region_grid, None);
            for body in &system[1..] {
                // A face of the cube covers a quarter of the way round.
                let grid = body.region_grid.expect("regions").get();
                let across = PI / 2.0 * body.radius / f64::from(grid);
                assert!((across - 3_000.0).abs() < 20.0, "{across}");
            }
        }
    }

    #[test]
    fn a_star_has_the_size_gravity_and_heat_of_its_mass() {
        let stars: Vec<_> = full().map(|system| system[0].clone()).collect();
        let [least, most] = ends(stars.iter().map(|star| star.gm / SUN_GM));
        assert!((0.5..0.52).contains(&least), "{least}");
        assert!(most > 1.48 && most < 1.5, "{most}");
        for star in stars {
            let mass = star.gm / SUN_GM;
            let radius = star.radius / SUN_RADIUS;
            assert!((radius - libm::pow(mass, 0.75)).abs() < 1e-9, "{radius}");
            let found = star.environment.temperature;
            assert!((found / libm::sqrt(mass) - 5_772.0).abs() < 1e-6, "{found}");
            // The dose of a planet, at the distance of the star's own surface.
            let distance = star.radius / AU;
            let dose = 6.0e-5 * libm::pow(mass, 3.5) / (distance * distance);
            assert!((star.environment.radiation / dose - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn heat_and_radiation_follow_the_star_and_the_orbit() {
        for system in full() {
            let luminosity = libm::pow(system[0].gm / SUN_GM, 3.5);
            for planet in of_kind(&system, BodyKind::Planet) {
                let distance = planet.orbit.unwrap().semi_major_axis / AU;
                let air = planet.environment;
                let heat = air.temperature * libm::sqrt(distance) / libm::pow(luminosity, 0.25);
                assert!((heat - 278.6).abs() < 1e-9, "{heat}");
                // The air takes some of the dose.
                let shield = 1.0 + air.pressure / 1_000.0;
                let dose = air.radiation * shield * distance * distance / luminosity;
                assert!((dose / 6.0e-5 - 1.0).abs() < 1e-9, "{dose}");
                // A moon is as far from the star as its planet.
                for moon in of_kind(&system, BodyKind::Moon) {
                    if moon.parent.as_ref() == Some(&planet.id) {
                        assert_eq!(moon.environment.temperature, air.temperature);
                        let bare = moon.environment.radiation;
                        assert!((bare / (air.radiation * shield) - 1.0).abs() < 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    fn only_a_planet_can_have_air() {
        let (mut airless, mut air) = (0, 0);
        let (mut pressure, mut oxygen, mut toxicity) = (vec![], vec![], vec![]);
        for system in full() {
            for body in &system {
                let found = body.environment;
                let gases = [found.pressure, found.oxygen, found.toxicity];
                if body.kind != BodyKind::Planet || found.pressure == 0.0 {
                    assert_eq!(gases, [0.0; 3], "{body:?}");
                }
                if body.kind == BodyKind::Planet {
                    if found.pressure == 0.0 {
                        airless += 1;
                    } else {
                        air += 1;
                        pressure.push(found.pressure);
                        oxygen.push(found.oxygen);
                        toxicity.push(found.toxicity);
                    }
                }
            }
        }
        let share = f64::from(airless) / f64::from(airless + air);
        assert!((share - 0.3).abs() < 0.05, "{share}");
        for (values, most) in [(pressure, 2.0e5), (oxygen, 0.3), (toxicity, 1.0)] {
            let [low, high] = ends(values.into_iter());
            assert!(low >= 0.0 && low < 0.02 * most, "{low}");
            assert!(high <= most && high > 0.98 * most, "{high}");
        }
    }

    #[test]
    fn a_chance_outside_0_to_1_is_refused() {
        let system = "gen:/prime/s3-4".parse().unwrap();
        for wrong in [-f64::MIN_POSITIVE, 1.0_f64.next_up(), f64::NAN] {
            for params in [params(wrong, 0.5), params(0.5, wrong)] {
                let made = GeneratorSet::standard().generate(7, &system, &params);
                let error = made.unwrap_err().to_string();
                assert!(error.contains("a chance is from 0 to 1"), "{error}");
            }
        }
    }

    #[test]
    fn every_value_of_a_body_is_in_the_hash() {
        let all = bodies(7, 1.0, 1.0);
        // A moon, which has every value there is.
        let moon = of_kind(&all, BodyKind::Moon).next().unwrap().clone();
        let hash = |body: SystemBody| Content::System(vec![body]).hash().unwrap();
        let changes: [fn(&mut SystemBody); 22] = [
            |b| b.id = "gen:/other".parse().unwrap(),
            |b| b.kind = BodyKind::Planet,
            |b| b.parent = None,
            |b| b.parent = Some("gen:/other".parse().unwrap()),
            |b| b.radius += 1.0,
            |b| b.region_grid = None,
            |b| b.region_grid = b.region_grid.and_then(|grid| grid.checked_add(1)),
            |b| b.gm += 1.0e9,
            |b| b.rotation.period += 1.0,
            |b| b.rotation.axial_tilt += 0.5,
            |b| b.orbit = None,
            |b| b.orbit.as_mut().unwrap().semi_major_axis += 1.0,
            |b| b.orbit.as_mut().unwrap().eccentricity += 0.5,
            |b| b.orbit.as_mut().unwrap().inclination += 0.5,
            |b| b.orbit.as_mut().unwrap().ascending_node += 0.5,
            |b| b.orbit.as_mut().unwrap().argument_of_periapsis += 0.5,
            |b| b.orbit.as_mut().unwrap().mean_anomaly_at_epoch += 0.5,
            |b| b.environment.pressure += 1.0,
            |b| b.environment.oxygen += 0.5,
            |b| b.environment.temperature += 1.0,
            |b| b.environment.radiation += 1.0,
            |b| b.environment.toxicity += 0.5,
        ];
        let mut hashes = BTreeSet::from([hash(moon.clone())]);
        for (k, change) in changes.iter().enumerate() {
            let mut changed = moon.clone();
            change(&mut changed);
            assert!(hashes.insert(hash(changed)), "change {k}");
        }
    }
}
