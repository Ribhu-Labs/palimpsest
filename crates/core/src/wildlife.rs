//! The wildlife of a body (`docs/adr/0022-life-wildlife-and-combat.md`, "Wildlife" and "Animals
//! near the player"): its species and biomes, the herds of its regions, the animals near a place
//! and how they act near the player. All of it is computed from the seed, the setting, the game
//! time and what the player killed, which alone of it is stored (C6), but for where the animals
//! that act are, which is live state and not stored (N1).

use std::{
    array,
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
    f64::consts::{FRAC_PI_2, TAU},
    num::NonZeroU32,
};

use crate::{
    clock::GameTime,
    combat::herd_of,
    command::Core,
    determinism::{Rng, child_seed},
    flight,
    generators::{Behaviour, Biome, BiomeKind, Content, Diet, GenerateError, Params, Species},
    live::SECONDS,
    lookup::{
        Entity, EntityKind, Ground, World, dot, length, plane_at, reach, regions_near, unit, way,
    },
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    schedule::Now,
};

/// Goes into the seeds of what is drawn here. No generator has this name.
const WILDLIFE: &str = "wildlife";
/// Over a season a herd has up to this share more and less than it has in the mean.
const SWING: f64 = 0.25;
const SEASON: GameTime = GameTime(360 * GameTime::DAY.0);
/// A region is looked at, for its biomes and its area, in this many tiles along each side.
const TILES: u32 = 8;
/// A tile is split into cells, so that a cell holds few animals of a herd: at most this many
/// times in two along each side.
const MOST_SPLITS: u32 = 24;
/// The most animals that a herd has: 4 in each cell of all tiles at the most splits.
pub(crate) const MOST_IN_A_HERD: u64 = (4 * TILES * TILES) as u64 * (1 << (2 * MOST_SPLITS));
const _: () = assert!(MOST_IN_A_HERD == 1 << 56);
/// A herd that was hunted regrows its mean count in this long (ADR 0022, C6).
const REGROWTH: GameTime = GameTime(360 * GameTime::DAY.0);
/// An animal keeps to a circle about its home whose radius is at most this, in metres.
const ROAM: f64 = 20.0;
/// It takes this long to go round, or up to twice as long.
const ROUND: GameTime = GameTime(60 * GameTime::SECOND.0);
/// It roams at no more than this share of the speed of its species.
const PACE: f64 = 0.25;
/// No direction in a region is farther from that of its middle than this divided by the regions
/// along a side of a face, as unit vectors: pi divided by the square root of 6
/// (`a_direction_is_near_the_middle_of_its_region` in `region.rs`).
const FARTHEST: f64 = 1.282_549_830_161_864;
/// An odd number, which deals the numbers below a power of 2 out over all of them, and the one
/// that undoes it.
const DEAL: u64 = 0x9e37_79b9_7f4a_7c15;
const UNDEAL: u64 = 0xf1de_83e1_9937_733d;
const _: () = assert!(DEAL.wrapping_mul(UNDEAL) == 1);

/// No animal that [`Core::nearby`] gives is farther from the player, in metres, in a straight
/// line. Where this distance covers more regions than a query reads, it gives no animal.
pub const ANIMAL_DISTANCE: f64 = 300.0;
/// The most animals that [`Core::nearby`] gives: of the animals of the body those whose
/// directions from its centre are nearest to the player's, and of equally near ones those whose
/// IDs come first. Then it cuts these by distance and radius.
pub const MOST_ANIMALS: usize = 64;

/// The numbers of the animals that act (ADR 0022, N2): seconds of its species' speed within which
/// one flees and notices the player, and metres.
const FLEES_WITHIN: f64 = 5.0;
const NOTICES_WITHIN: f64 = 10.0;
const HERD_WITHIN: f64 = 2.0 * FLEES_WITHIN;
const STOPS_SHORT: f64 = 0.5;
pub(crate) const BITES_WITHIN: f64 = 1.0;
const FLIES_AT: f64 = 2.0;

/// The animals that a rule has moved (ADR 0022, N1): each where it is now. It is part of the live
/// level alone.
pub(crate) type Acting = BTreeMap<PathId, Entity>;

/// An animal that attacks whoever is in its reach.
pub(crate) struct Hunter {
    pub id: PathId,
    /// Of its species.
    pub size: f64,
    /// The ground under it.
    pub ground: [f64; 3],
}

/// What a species does when the player is near (ADR 0022, N3).
#[derive(Clone, Copy, PartialEq)]
enum Manner {
    Hunts,
    Flees,
    Herds,
}

fn manner(species: &Species) -> Manner {
    match species.behaviour {
        Behaviour::PackHunter => Manner::Hunts,
        Behaviour::Flier if species.diet == Diet::Meat => Manner::Hunts,
        Behaviour::Herd => Manner::Herds,
        Behaviour::Grazer | Behaviour::Flier => Manner::Flees,
    }
}

fn less(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] - b[i])
}

/// The unit vector along the horizon, at the zenith `up`, toward `way`, if `way` leads that way
/// at all.
fn level(way: [f64; 3], up: [f64; 3]) -> Option<[f64; 3]> {
    let rise = dot(way, up);
    let along = [0, 1, 2].map(|i| way[i] - rise * up[i]);
    (length(along) > 0.0).then(|| unit(along))
}

/// Where one step brings an animal of `species`: at most `most` metres over the sphere toward
/// `way`, and no faster than its species. A flier spends its speed on its height first.
fn moved(ground: &Ground, species: &Species, one: &Entity, way: [f64; 3], most: f64) -> Entity {
    let up = unit(one.position.coordinates);
    let radius = ground.radius_at(up);
    let budget = species.speed * SECONDS;
    let (mut height, mut run) = (0.0, budget);
    if species.behaviour == Behaviour::Flier {
        height = length(one.position.coordinates) - radius;
        let missing = FLIES_AT - height;
        let rise = if missing < budget { missing } else { budget };
        height += rise;
        let left = budget * budget - rise * rise;
        run = if left > 0.0 { left.sqrt() } else { 0.0 };
    }
    let run = if most < run { most } else { run };
    let along = level(way, up);
    let next = match along {
        Some(along) => unit([0, 1, 2].map(|i| up[i] + along[i] * (run / radius))),
        None => up,
    };
    let above = ground.radius_at(next) + height;
    let mut position = one.position.clone();
    position.coordinates = next.map(|x| x * above);
    let ahead = along.and_then(|along| level(along, next));
    let direction = ahead.map(|ahead| facing(ahead, next));
    Entity {
        position,
        direction: direction.or(one.direction),
        ..one.clone()
    }
}

/// What a herd of this mean count has regrown to, `since` after a kill that left it with
/// `left`, if the season allows as many. A herd at zero stays there.
pub(crate) fn regrown(left: u64, since: GameTime, mean: u64) -> u64 {
    if left == 0 {
        return 0;
    }
    let more = u128::from(since.0) * u128::from(mean) / u128::from(REGROWTH.0);
    u64::try_from(u128::from(left) + more).unwrap_or(u64::MAX)
}

/// The animals of one species that live in one region. Computed when asked for; of a hunted herd
/// also from what its last kill left (ADR 0022, C6).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Herd {
    /// The ID of the region plus `herd-` and the slot of the species.
    pub id: PathId,
    pub species: PathId,
    /// How many animals it has at the game time, 1 or more. Their IDs are that of the herd plus
    /// each of the lowest numbers that have not been killed, as many as this.
    pub count: u64,
}

/// A herd, and what its animals are made from.
struct Grazing<'a> {
    id: PathId,
    species: &'a Species,
    region: Region,
    /// The tiles of the region that are in a biome of the species.
    tiles: Vec<u32>,
    /// Each tile has 2 to this power cells along each side.
    splits: u32,
    count: u64,
    /// The numbers below this that are not among `killed` are those of the living animals.
    below: u64,
    killed: Option<&'a BTreeSet<u64>>,
}

impl World<'_> {
    /// [`Core::species`].
    fn species(&self, body: &PathId) -> Result<Vec<Species>, GenerateError> {
        let Some(environment) = self.bodies().habitat(body)? else {
            return Ok(Vec::new());
        };
        let params = Params::Species {
            environment,
            params: self.setting.generator_params().species.clone(),
        };
        let Content::Species(wildlife) = self.generators.generate(self.seed, body, &params)? else {
            unreachable!("the species generator makes wildlife");
        };
        let mut species = wildlife.species;
        for authored in self.setting.authored_species(body) {
            species.retain(|generated| generated.id.path() != authored.id.path());
            species.push(authored);
        }
        species.sort_by(|a, b| a.id.path().cmp(b.id.path()));
        Ok(species)
    }

    /// The herds of these species in a region of the body of `ground`, in the order of the
    /// species, each with a count of 1 or more.
    fn grazing<'a>(
        &self,
        ground: &Ground,
        region: Region,
        species: &'a [Species],
        now: Now<'a>,
    ) -> Result<Vec<Grazing<'a>>, GenerateError> {
        let time = now.time;
        let parent = ground.body.child(&region.slot())?;
        let side = ground.radius * FRAC_PI_2 / f64::from(ground.region_grid.get());
        let mut land = None;
        let mut found = Vec::new();
        for one in species {
            // A slot of an ID has a most of bytes, which `herd-` and a long name can pass.
            let Ok(id) = parent.child(&format!("herd-{}", one.id.slot())) else {
                continue;
            };
            // A pack's site at the path of a herd takes its place (ADR 0003, D2).
            let site = format!("auth:/{}", id.path());
            if self.setting.record(RecordType::Site, &site).is_some() {
                continue;
            }
            let seed = |parent: &str, slot| child_seed(self.seed, parent, WILDLIFE, slot);
            let mut rng = Rng::from_seed(seed(id.as_str(), "herd"));
            // Rounded down or up by chance, so that a species with less than one animal to a
            // region still has some.
            let dither = rng.unit();
            let in_the_mean = |area: f64| (one.density * area / 1.0e6 + dither).floor();
            // No region is larger than one at the middle of a face, so most herds that have
            // nothing are known without looking at the ground.
            if in_the_mean(side * side) == 0.0 {
                continue;
            }
            let land = land.get_or_insert_with(|| tiles(ground, region));
            let lives = |tile: &u32| {
                land[*tile as usize]
                    .0
                    .is_some_and(|biome| one.biomes.contains(&biome))
            };
            let mut tiles: Vec<u32> = (0..TILES * TILES).filter(lives).collect();
            let area = tiles.iter().fold(0.0, |sum, &t| sum + land[t as usize].1);
            let mean = in_the_mean(area);
            // Each tile is split while that leaves no more cells than the herd can have animals
            // in a season, so that a cell holds 4 of them at most.
            let cells = |splits: u32| (tiles.len() as u64) << (2 * splits);
            let mut splits = 0;
            while splits < MOST_SPLITS && cells(splits + 1) as f64 <= mean * (1.0 + SWING) {
                splits += 1;
            }
            let start = Rng::from_seed(seed(one.id.as_str(), "season")).unit();
            let year = (time.0 % SEASON.0) as f64 / SEASON.0 as f64;
            let wave = 1.0 + SWING * libm::sin(TAU * (start + year));
            // A mean of 1 or more stays 1 or more. A number too large for a count, or none, is
            // cut to what the cells hold, or gives 0.
            let mut count = ((mean * wave).round() as u64).min(4 * cells(splits));
            if let Some(hunted) = now.kills.herds.get(&id) {
                let since = GameTime(time.0.saturating_sub(hunted.time.0));
                let mean = (mean as u64).min(MOST_IN_A_HERD);
                count = count.min(regrown(hunted.count, since, mean));
            }
            if count == 0 {
                continue;
            }
            let killed = now.kills.numbers.get(&id);
            // Each killed number that is in the way moves the end on by one.
            let mut below = count;
            for &k in killed.into_iter().flatten() {
                if k < below {
                    below += 1;
                }
            }
            // The order in which the animals are dealt to the tiles.
            for last in (1..tiles.len()).rev() {
                tiles.swap(last, rng.below(last as u64 + 1) as usize);
            }
            found.push(Grazing {
                id,
                species: one,
                region,
                tiles,
                splits,
                count,
                below,
                killed,
            });
        }
        Ok(found)
    }
}

impl Grazing<'_> {
    /// Whether animal `k` of the herd is there.
    fn lives(&self, k: u64) -> bool {
        k < self.below && !self.killed.is_some_and(|killed| killed.contains(&k))
    }

    /// Each tile has this many cells.
    fn cells_of_a_tile(&self) -> u64 {
        1 << (2 * self.splits)
    }

    /// The cells of all its tiles. Animal `k` is at home in the cell `k` modulo this, so that
    /// no animal moves house when the count changes.
    fn cells(&self) -> u64 {
        self.tiles.len() as u64 * self.cells_of_a_tile()
    }

    /// The middle of a square of 2^`level` by 2^`level` cells of a tile, and how far from it a
    /// direction in the square can be. `tile` is the tile's place in the herd's order, and `x`
    /// and `y` count such squares.
    fn square(&self, grid: NonZeroU32, tile: usize, level: u32, x: u64, y: u64) -> ([f64; 3], f64) {
        // How many such squares there are along a side of the tile.
        let side = f64::from(1u32 << (self.splits - level));
        let tile = self.tiles[tile];
        let part = [(tile % TILES, x), (tile / TILES, y)]
            .map(|(tile, k)| (f64::from(tile) + (k as f64 + 0.5) / side) / f64::from(TILES));
        let middle = self.region.direction(grid, part);
        // As of a region of a grid that is this fine.
        let size = FARTHEST / (f64::from(grid.get()) * f64::from(TILES) * side);
        (middle, size)
    }
}

/// Where an animal is at a time, on the sphere of its body: its direction from the centre, and
/// the way that it faces, level there.
struct Roaming {
    direction: [f64; 3],
    ahead: [f64; 3],
}

impl World<'_> {
    /// Animal `k` of a herd at a time: it goes round its home, which is in the cell that `k`
    /// is dealt to, at a place drawn from the seed of its ID.
    fn roaming(&self, ground: &Ground, herd: &Grazing, k: u64, time: GameTime) -> Roaming {
        let tiles = herd.tiles.len() as u64;
        let cell = k % herd.cells();
        let tile = herd.tiles[(cell % tiles) as usize];
        let sub = (cell / tiles).wrapping_mul(DEAL) & (herd.cells_of_a_tile() - 1);
        let side = 1u64 << herd.splits;
        let seed = child_seed(self.seed, herd.id.as_str(), WILDLIFE, &k.to_string());
        let mut rng = Rng::from_seed(seed);
        let part = [(tile % TILES, sub % side), (tile / TILES, sub / side)].map(|(tile, x)| {
            (f64::from(tile) + (x as f64 + rng.unit()) / side as f64) / f64::from(TILES)
        });
        let home = herd.region.direction(ground.region_grid, part);
        let phase = rng.unit();
        let round = ROUND.0 + rng.below(ROUND.0);
        let seconds = round as f64 / GameTime::SECOND.0 as f64;
        let most = herd.species.speed * PACE * seconds / TAU;
        let radius = if most < ROAM { most } else { ROAM };
        // One that stands still does not turn either.
        let gone = if radius > 0.0 {
            (time.0 % round) as f64 / round as f64
        } else {
            0.0
        };
        let (sin, cos) = libm::sincos(TAU * (phase + gone));
        let [first, second] = plane_at(home);
        let out = [0, 1, 2].map(|i| first[i] * cos + second[i] * sin);
        let direction = unit([0, 1, 2].map(|i| home[i] + out[i] * radius / ground.radius));
        let along = [0, 1, 2].map(|i| second[i] * cos - first[i] * sin);
        let climbs = dot(along, direction);
        let ahead = unit([0, 1, 2].map(|i| along[i] - direction[i] * climbs));
        Roaming { direction, ahead }
    }

    fn animal(
        &self,
        ground: &Ground,
        herd: &Grazing,
        k: u64,
        time: GameTime,
    ) -> Result<Entity, GenerateError> {
        let Roaming { direction, ahead } = self.roaming(ground, herd, k, time);
        Ok(Entity {
            id: herd.id.child(&k.to_string())?,
            kind: EntityKind::Animal,
            parent: herd.id.clone(),
            position: ground.at(direction),
            direction: Some(facing(ahead, direction)),
        })
    }

    /// The animal with this ID, if the game has it at this time.
    pub(crate) fn animal_with_id(
        &self,
        id: &PathId,
        now: Now,
    ) -> Result<Option<Entity>, GenerateError> {
        let k = id.slot().parse::<u64>().ok();
        let way = way(id).filter(|_| id.layer() == Layer::Gen);
        let (Some(k), Some((body, region, Some(herd)))) = (k, way) else {
            return Ok(None);
        };
        let Some(slot) = herd.strip_prefix("herd-") else {
            return Ok(None);
        };
        let body = self.bodies().id_at(body)?;
        let mut species = self.species(&body)?;
        species.retain(|one| one.id.slot() == slot);
        if species.is_empty() {
            return Ok(None);
        }
        let Some(ground) = self.ground(&body)? else {
            return Ok(None);
        };
        let Some(region) = Region::from_slot(region, ground.region_grid) else {
            return Ok(None);
        };
        let herds = self.grazing(&ground, region, &species, now)?;
        let Some(herd) = herds.first().filter(|herd| herd.lives(k)) else {
            return Ok(None);
        };
        if let Some(one) = now.acting.get(id) {
            return Ok(Some(one.clone()));
        }
        // `00` is no number of an animal, and there is nothing under one.
        Ok(Some(self.animal(&ground, herd, k, now.time)?).filter(|animal| animal.id == *id))
    }

    /// The [`MOST_ANIMALS`] of the body that are nearest under `from`, of those that can be
    /// within `radius` of it, each where it acts or else where it roams. None where
    /// [`ANIMAL_DISTANCE`] reaches more regions than a query reads. `nearby` does not pass its
    /// own radius: what it gives for one has to be what it gives for a wider one, cut.
    pub(crate) fn animals_near(
        &self,
        ground: &Ground,
        from: [f64; 3],
        radius: f64,
        now: Now,
    ) -> Result<Vec<Entity>, GenerateError> {
        let time = now.time;
        let species = self.species(&ground.body)?;
        if species.is_empty() {
            return Ok(Vec::new());
        }
        let widest = regions_near(ground, from, ANIMAL_DISTANCE);
        let (Ok(_), Ok(regions)) = (widest, regions_near(ground, from, radius)) else {
            return Ok(Vec::new());
        };
        let acting = || {
            let all = now.acting.values();
            all.filter(|one| one.position.body == ground.body)
        };
        // Those of the animals that act too, which can be far from their homes.
        let mut regions: BTreeSet<Region> = regions.into_iter().collect();
        regions.extend(acting().filter_map(|one| {
            let (_, region, _) = way(&one.parent)?;
            Region::from_slot(region, ground.region_grid)
        }));
        // shortcut: every call reads up to 64 heights of each region in reach, of at most as
        // many regions as a query reads. Keep or thin them out if a setting has regions far
        // smaller than the distance.
        let mut herds = Vec::new();
        for region in regions {
            herds.extend(self.grazing(ground, region, &species, now)?);
        }

        let here = unit(from);
        let apart = |direction: [f64; 3]| length([0, 1, 2].map(|i| direction[i] - here[i]));
        let limit = reach(radius, length(from));
        // Squares of cells, the one that can hold the nearest animal first. A herd can have
        // more animals than can be looked at, so only the cells near the place are.
        let mut open = BinaryHeap::new();
        let square = |h: usize, tile: usize, level: u32, x: u64, y: u64| {
            let herd: &Grazing = &herds[h];
            let (middle, size) = herd.square(ground.region_grid, tile, level, x, y);
            let least = apart(middle) - size - ROAM / ground.radius;
            let least = if least > 0.0 { least } else { 0.0 };
            // The bits of numbers that are not below 0 are in their order.
            Reverse((least.to_bits(), h, tile, level, x, y))
        };
        for (h, herd) in herds.iter().enumerate() {
            open.extend((0..herd.tiles.len()).map(|tile| square(h, tile, herd.splits, 0, 0)));
        }
        // The nearest so far, the farthest of them on top.
        let mut found: BinaryHeap<(u64, PathId, usize, u64)> = BinaryHeap::new();
        while let Some(Reverse((least, h, tile, level, x, y))) = open.pop() {
            let full = found.len() == MOST_ANIMALS;
            let farthest = found.peek().map_or(0, |&(far, ..)| far);
            if f64::from_bits(least) > limit || full && least > farthest {
                break;
            }
            if level > 0 {
                let quarters = [(0, 0), (1, 0), (0, 1), (1, 1)];
                open.extend(
                    quarters.map(|(a, b)| square(h, tile, level - 1, 2 * x + a, 2 * y + b)),
                );
                continue;
            }
            let herd = &herds[h];
            let sub = y * (1 << herd.splits) + x;
            let dealt = sub.wrapping_mul(UNDEAL) & (herd.cells_of_a_tile() - 1);
            let cell = dealt * herd.tiles.len() as u64 + tile as u64;
            // At most 4, and those whose numbers stand in for killed ones.
            for k in (cell..herd.below).step_by(herd.cells() as usize) {
                if !herd.lives(k) {
                    continue;
                }
                let id = herd.id.child(&k.to_string())?;
                if now.acting.contains_key(&id) {
                    continue;
                }
                let at = self.roaming(ground, herd, k, time);
                found.push((apart(at.direction).to_bits(), id, h, k));
                if found.len() > MOST_ANIMALS {
                    found.pop();
                }
            }
        }
        let mut all = Vec::new();
        for (away, id, h, k) in found {
            all.push((away, id, self.animal(ground, &herds[h], k, time)?));
        }
        for one in acting() {
            // The season or a kill can have taken it from its herd.
            let lives = herd_of(&one.id).is_some_and(|(herd, k)| {
                let found = herds.iter().find(|found| found.id == herd);
                found.is_some_and(|found| found.lives(k))
            });
            if lives {
                let away = apart(unit(one.position.coordinates)).to_bits();
                all.push((away, one.id.clone(), one.clone()));
            }
        }
        all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        all.truncate(MOST_ANIMALS);
        Ok(all.into_iter().map(|(_, _, one)| one).collect())
    }

    /// What one step makes of the animals near a player at `from`, at the time of `now`
    /// (ADR 0022, N3): those that act after it, and those that can attack.
    pub(crate) fn act(
        &self,
        ground: &Ground,
        from: [f64; 3],
        now: Now,
    ) -> Result<(Acting, Vec<Hunter>), GenerateError> {
        let species = self.species(&ground.body)?;
        let of = |herd: &PathId| {
            let slot = herd.slot().strip_prefix("herd-")?;
            species.iter().find(|one| one.id.slot() == slot)
        };
        // As far as something can happen to an animal.
        let far = species.iter().map(|one| match manner(one) {
            Manner::Hunts => {
                let notices = NOTICES_WITHIN * one.speed;
                let bites = one.size / 2.0 + BITES_WITHIN;
                if notices > bites { notices } else { bites }
            }
            Manner::Flees => FLEES_WITHIN * one.speed,
            Manner::Herds => HERD_WITHIN * one.speed,
        });
        let acting = now.acting.values();
        let acting = acting.map(|one| length(less(one.position.coordinates, from)));
        let mut radius = 0.0;
        for far in far.chain(acting) {
            if far > radius {
                radius = far;
            }
        }
        let radius = if radius < ANIMAL_DISTANCE {
            radius
        } else {
            ANIMAL_DISTANCE
        };
        let (mut next, mut hunters) = (Acting::new(), Vec::new());
        if radius == 0.0 {
            return Ok((next, hunters));
        }
        let mut near = self.animals_near(ground, from, radius, now)?;
        // The search gives some that are farther than `nearby` does.
        near.retain(|one| length(less(one.position.coordinates, from)) <= ANIMAL_DISTANCE);
        near.sort_by(|a, b| a.id.cmp(&b.id));
        let under = |one: &Entity| ground.at(unit(one.position.coordinates)).coordinates;
        let away = |one: &Entity| length(less(under(one), from));
        // Of each herd: the way from the player to those that go together, added up, and
        // whether one of them is near enough to flee.
        let mut herds: BTreeMap<&PathId, ([f64; 3], bool)> = BTreeMap::new();
        for one in &near {
            let Some(species) = of(&one.parent).filter(|one| manner(one) == Manner::Herds) else {
                continue;
            };
            let far = away(one);
            if far <= HERD_WITHIN * species.speed {
                let (sum, flees) = herds.entry(&one.parent).or_default();
                let way = less(under(one), from);
                *sum = [0, 1, 2].map(|i| sum[i] + way[i]);
                *flees |= far <= FLEES_WITHIN * species.speed;
            }
        }
        for one in &near {
            let Some(species) = of(&one.parent) else {
                continue;
            };
            let far = away(one);
            let speed = species.speed;
            let manner = manner(species);
            if manner == Manner::Hunts {
                hunters.push(Hunter {
                    id: one.id.clone(),
                    size: species.size,
                    ground: under(one),
                });
            }
            let acted = now.acting.contains_key(&one.id);
            // The way that it goes, and how far at most.
            let step = match manner {
                Manner::Hunts if acted || far <= NOTICES_WITHIN * speed => {
                    let up = unit(one.position.coordinates);
                    let over = ground.radius_at(up) * length(less(unit(from), up));
                    let stop = species.size / 2.0 + STOPS_SHORT;
                    // As near over the ground as it comes and still out of reach, as under a player
                    // high above it: it goes on until it is under them.
                    let most = if over > stop {
                        over - stop
                    } else if far <= species.size / 2.0 + BITES_WITHIN {
                        0.0
                    } else {
                        over
                    };
                    Some((less(from, under(one)), most))
                }
                Manner::Flees if far <= FLEES_WITHIN * speed => {
                    Some((less(under(one), from), f64::INFINITY))
                }
                Manner::Herds
                    if far <= HERD_WITHIN * speed
                        && herds.get(&one.parent).is_some_and(|(_, flees)| *flees) =>
                {
                    Some((herds[&one.parent].0, f64::INFINITY))
                }
                _ => None,
            };
            let now_at = match step {
                Some((way, most)) => moved(ground, species, one, way, most),
                // It stands where it is.
                None if acted => one.clone(),
                None => continue,
            };
            if let Some(hunter) = hunters.last_mut().filter(|hunter| hunter.id == one.id) {
                hunter.ground = under(&now_at);
            }
            next.insert(one.id.clone(), now_at);
        }
        Ok((next, hunters))
    }
}

/// The attitude of an animal or a vehicle that is level where the unit vector `up` points away from
/// the body, and faces along `ahead`, which is a unit vector at a right angle to it: that of a level
/// ship there, turned about `up`.
pub(crate) fn facing(ahead: [f64; 3], up: [f64; 3]) -> [f64; 4] {
    let [x, y, z, w] = flight::level(up);
    let right = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + w * z),
        2.0 * (x * z - w * y),
    ];
    let forward = [
        2.0 * (x * y - w * z),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + w * x),
    ];
    let (cos, sin) = (dot(ahead, forward), -dot(ahead, right));
    let half = |twice: f64| {
        if twice > 0.0 {
            (twice / 2.0).sqrt()
        } else {
            0.0
        }
    };
    let (s, c) = (half(1.0 - cos).copysign(sin), half(1.0 + cos));
    [c * x + s * y, c * y - s * x, c * z + s * w, c * w - s * z]
}

/// Of each tile of a region: the biome at its middle, and its area in square metres.
fn tiles(ground: &Ground, region: Region) -> [(Option<BiomeKind>, f64); (TILES * TILES) as usize] {
    let grid = ground.region_grid;
    let step = ground.radius * FRAC_PI_2 / f64::from(grid.get()) / f64::from(TILES);
    array::from_fn(|tile| {
        let tile = tile as u32;
        let part = [tile % TILES, tile / TILES].map(|k| (f64::from(k) + 0.5) / f64::from(TILES));
        let direction = region.direction(grid, part);
        let height = ground.radius_at(direction) - ground.radius;
        // How much a step of angle along the face covers there.
        let axis = usize::from(region.face / 2);
        let [a, b] = [1, 2].map(|k| {
            let across = direction[(axis + k) % 3] / direction[axis];
            across * across
        });
        let weight = (1.0 + a) * (1.0 + b) / ((1.0 + a + b) * (1.0 + a + b).sqrt());
        (BiomeKind::at(direction, height), step * step * weight)
    })
}

impl Core {
    /// The herds in the region with this ID at [`Core::time`], in the order of their species.
    /// Empty for an ID that is no region of the game, and where nothing lives.
    pub fn herds(&self, region: &PathId) -> Result<Vec<Herd>, GenerateError> {
        self.herds_at(region, self.now())
    }

    /// [`Core::herds`] at the time of `now`.
    pub(crate) fn herds_at(&self, region: &PathId, now: Now) -> Result<Vec<Herd>, GenerateError> {
        let world = self.world();
        let Some((body, slot, None)) = way(region).filter(|_| region.layer() == Layer::Gen) else {
            return Ok(Vec::new());
        };
        let body = world.bodies().id_at(body)?;
        let species = world.species(&body)?;
        if species.is_empty() {
            return Ok(Vec::new());
        }
        let Some(ground) = world.ground(&body)? else {
            return Ok(Vec::new());
        };
        let Some(region) = Region::from_slot(slot, ground.region_grid) else {
            return Ok(Vec::new());
        };
        let herds = world.grazing(&ground, region, &species, now)?;
        let herd = |herd: Grazing| Herd {
            id: herd.id,
            species: herd.species.id.clone(),
            count: herd.count,
        };
        Ok(herds.into_iter().map(herd).collect())
    }

    /// How many animals of the species with this ID live in the region with this ID at
    /// [`Core::time`]: the count of its herd there, or 0.
    pub fn population(&self, region: &PathId, species: &PathId) -> Result<u64, GenerateError> {
        let herd = self.herds(region)?.into_iter();
        let herd = herd
            .filter(|herd| herd.species == *species)
            .map(|h| h.count);
        Ok(herd.sum())
    }

    /// The species of the body with this ID, in the order of their paths: the generated ones
    /// and the authored ones, an authored one in place of the generated one at its path. Empty
    /// for an ID that is no body of the game, and for a body without an environment or without
    /// regions.
    pub fn species(&self, body: &PathId) -> Result<Vec<Species>, GenerateError> {
        self.world().species(body)
    }

    /// The biome of the body where the body-fixed `direction`, of any length, meets its ground.
    /// `None` for what is no body of the game with an environment and regions, and for a
    /// direction that is zero or not finite.
    pub fn biome(
        &self,
        body: &PathId,
        direction: [f64; 3],
    ) -> Result<Option<Biome>, GenerateError> {
        let world = self.world();
        let Some(environment) = world.bodies().habitat(body)? else {
            return Ok(None);
        };
        let (Some(shape), Some(ground)) = (world.bodies().shape(body), world.ground(body)?) else {
            return Ok(None);
        };
        let direction = unit(direction);
        let height = ground.radius_at(direction) - shape.radius;
        let kind = BiomeKind::at(direction, height);
        Ok(kind.map(|kind| Biome::new(kind, &environment)))
    }
}
