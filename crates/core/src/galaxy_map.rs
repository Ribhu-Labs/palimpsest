//! The map of a realm: what a system and its bodies are called, and which systems are in reach
//! (`docs/adr/0019-generated-systems.md`, D6, D18 and D19).

use std::{fmt, num::NonZeroU32};

use crate::{
    command::Core,
    generators::{Cell, GenerateError},
    lookup::World,
    path_id::{Layer, PathId},
    record::RecordType,
    system::system_of,
};

/// The catalogue designation of a generated system or body, from its ID alone: `gen:/prime/s3-4`
/// is `PRIME 3-4`, and a body of it adds its slot.
pub(crate) fn designation(id: &PathId) -> String {
    // One allocation: a designation is shorter than its ID, and a view of a system asks for each.
    let mut name = String::with_capacity(id.as_str().len());
    for (at, step) in id.path().split('/').enumerate() {
        // The second step is a cell, `s<i>-<j>`.
        let step = match step.strip_prefix('s') {
            Some(cell) if at == 1 => cell,
            _ => step,
        };
        name.push_str(step);
        if at == 0 {
            name.make_ascii_uppercase();
        }
        name.push(' ');
    }
    name.pop();
    name
}

/// The metres in a light year.
pub const LIGHT_YEAR: f64 = 9_460_730_472_580_800.0;

/// A length in light years, as a refusal of a jump gives it. Equal by its bits, so that the
/// refusal can be [`Eq`].
#[derive(Clone, Copy, Debug)]
pub struct LightYears(pub f64);

impl PartialEq for LightYears {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for LightYears {}

/// The most cells of a system grid that one query reads.
pub const MOST_CELLS: u64 = 10_000;

/// A system in reach.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NearSystem {
    pub id: PathId,
    /// That of its record, or the catalogue designation of a generated one.
    pub name: String,
    /// In metres, in the frame of its realm.
    pub position: [f64; 3],
    /// In a straight line from the player's system, in light years.
    pub distance: f64,
}

/// Why the map has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MapError {
    /// The system that is measured from, that of the player or for a jump that of the ship, has
    /// no place in its realm.
    NotOnMap,
    /// The range reaches more than [`MOST_CELLS`] cells.
    TooWide,
    Generate(GenerateError),
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotOnMap => f.write_str("the system that you are in is not on the map"),
            Self::TooWide => write!(f, "the range reaches more than {MOST_CELLS} cells"),
            Self::Generate(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for MapError {}

impl From<GenerateError> for MapError {
    fn from(error: GenerateError) -> Self {
        Self::Generate(error)
    }
}

impl Core {
    /// The systems of the player's realm at most `range` light years from the player's system:
    /// the generated ones and those of the packs that are on the map, the player's own among
    /// them, in the order of their distances and then of their IDs. Empty for a range that is
    /// negative or NaN. It writes nothing (ADR 0019, D19).
    pub fn systems_near(&self, range: f64) -> Result<Vec<NearSystem>, MapError> {
        let system = system_of(&self.player().position.body).ok_or(MapError::NotOnMap)?;
        self.systems_from(&system, range)
    }

    /// [`Core::systems_near`], measured from `system`.
    pub(crate) fn systems_from(
        &self,
        system: &PathId,
        range: f64,
    ) -> Result<Vec<NearSystem>, MapError> {
        let world = self.world();
        let here = place(&world, system)?.ok_or(MapError::NotOnMap)?;
        // Nothing is within NaN, and the cells that the range reaches could not be told.
        if range.is_nan() {
            return Ok(Vec::new());
        }
        // A system with a place is directly under its realm.
        let realm = system.path().split('/').next().unwrap_or_default();
        let distance = |there: [f64; 3]| {
            let distance = light_years(here, there);
            (distance <= range).then_some(distance)
        };
        let mut found = Vec::new();

        let prefix = format!("auth:/{realm}/");
        for (id, record) in world.setting.records(RecordType::System) {
            if !id.starts_with(&prefix) {
                continue;
            }
            let id: PathId = id.parse().expect("checked when the setting loaded");
            let Some(position) = place(&world, &id)? else {
                continue;
            };
            let Some(distance) = distance(position) else {
                continue;
            };
            let name = record.get("name").and_then(|name| name.as_str());
            found.push(NearSystem {
                id,
                name: name.expect("checked when the setting loaded").to_owned(),
                position,
                distance,
            });
        }

        for cell in cells(&world, realm, here, range * LIGHT_YEAR)? {
            let id = PathId::new(Layer::Gen, &format!("{realm}/{}", cell.slot()))
                .expect("a realm and a cell are a path");
            // None where a pack has a system at the path: it is among those above.
            let Some(position) = world.bodies().position(&id)? else {
                continue;
            };
            if let Some(distance) = distance(position) {
                found.push(NearSystem {
                    name: designation(&id),
                    id,
                    position,
                    distance,
                });
            }
        }
        found.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(found)
    }
}

/// The straight line between two places of one realm, in light years.
pub(crate) fn light_years(from: [f64; 3], to: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|axis| to[axis] - from[axis]);
    (x * x + y * y + z * z).sqrt() / LIGHT_YEAR
}

/// The place of the system with this ID in the frame of its realm, if it is on the map.
pub(crate) fn place(world: &World, system: &PathId) -> Result<Option<[f64; 3]>, GenerateError> {
    match world.setting.record(RecordType::System, system.as_str()) {
        Some(record) => match record.floats("position") {
            Some(position) => Ok(Some(position)),
            // At a cell of the grid it has the place of the cell.
            None => world.bodies().cell_position(system.path()),
        },
        None => world.bodies().position(system),
    }
}

/// The cells of the realm that can hold a system at most `range` metres from `here`: those of a
/// square around it. It relies on a generated system being inside its cell.
fn cells(
    world: &World,
    realm: &str,
    here: [f64; 3],
    range: f64,
) -> Result<impl Iterator<Item = Cell>, MapError> {
    let grid = world.setting.system_grid(&format!("auth:/{realm}"));
    let size = world.setting.generator_params().galaxy.cell_size;
    let [i, j] = [here[0], here[1]].map(|at| {
        let indices = grid.and_then(|grid| along(grid, (at - range) / size, (at + range) / size));
        indices.unwrap_or((1, 0))
    });
    let count = |(first, last): (u32, u32)| (u64::from(last) + 1).saturating_sub(u64::from(first));
    if count(i).saturating_mul(count(j)) > MOST_CELLS {
        return Err(MapError::TooWide);
    }
    Ok((i.0..=i.1).flat_map(move |i| (j.0..=j.1).map(move |j| Cell { i, j })))
}

/// The first and the last index along an axis of a cell between these two places, in cells.
fn along(grid: NonZeroU32, low: f64, high: f64) -> Option<(u32, u32)> {
    let top = f64::from(grid.get() - 1);
    let [low, high] = [low.floor(), high.floor()];
    // Both are whole, and in the range of the grid once they are cut to it.
    let low = if low > 0.0 { low } else { 0.0 };
    let high = if high < top { high } else { top };
    (low <= high).then_some((low as u32, high as u32))
}
