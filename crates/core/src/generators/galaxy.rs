//! The generator `galaxy`: the place of the system in one cell of a realm. The decisions
//! behind it are in `docs/adr/0019-generated-systems.md`.

use std::num::NonZeroU32;

use super::{Content, GenerateError, Generator, Params, slot_rng};
use crate::path_id::PathId;

pub(super) const GALAXY: &str = "galaxy";

/// The most metres that a cell has along each side.
pub const MOST_CELL: f64 = 1.0e18;

#[derive(Clone, Debug, PartialEq)]
pub struct GalaxyParams {
    /// How many metres a cell has along each side: above 0 and at most [`MOST_CELL`].
    pub cell_size: f64,
}

impl Default for GalaxyParams {
    fn default() -> Self {
        Self { cell_size: 5.0e16 }
    }
}

/// One cell of the flat lattice of a realm. `i` and `j` count along the first and the second
/// axis of the realm's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell {
    pub i: u32,
    pub j: u32,
}

impl Cell {
    /// The slot of the cell's system in its realm: `s<i>-<j>`.
    pub fn slot(self) -> String {
        format!("s{}-{}", self.i, self.j)
    }

    /// The cell with this slot, if a grid of this many cells along each side has it.
    pub fn from_slot(slot: &str, grid: NonZeroU32) -> Option<Self> {
        let (i, j) = slot.strip_prefix('s')?.split_once('-')?;
        let cell = Self {
            i: i.parse().ok()?,
            j: j.parse().ok()?,
        };
        let exists = cell.i < grid.get() && cell.j < grid.get() && cell.slot() == slot;
        exists.then_some(cell)
    }

    /// The least and the most that each coordinate of this cell's system can be, in metres, in a
    /// lattice of cells of this size.
    pub(crate) fn bounds(self, size: f64) -> [[f64; 2]; 3] {
        let [x, y] = [self.i, self.j].map(|index| [0.0, 1.0].map(|part| across(index, part, size)));
        [x, y, [0.0, 1.0].map(|part| height(part, size))]
    }
}

/// A coordinate along an axis of the lattice of the system of a cell with this index: from 0.2 to
/// 0.8 across the cell, as `part` goes from 0 to 1.
fn across(index: u32, part: f64, size: f64) -> f64 {
    (f64::from(index) + 0.2 + 0.6 * part) * size
}

/// The third coordinate: at most a tenth of a cell above or below the plane of the lattice.
fn height(part: f64, size: f64) -> f64 {
    (part - 0.5) * 0.2 * size
}

/// A generated star system.
#[derive(Clone, Debug, PartialEq)]
pub struct System {
    pub id: PathId,
    /// In metres, in the frame of its realm.
    pub position: [f64; 3],
}

pub(super) struct GalaxyGenerator;

impl Generator for GalaxyGenerator {
    fn name(&self) -> &'static str {
        GALAXY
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
        let Params::Galaxy { grid, cell, params } = params else {
            return Err(GenerateError::wrong_params(GALAXY, params));
        };
        let size = params.cell_size;
        // No NaN passes.
        let valid = size > 0.0 && size <= MOST_CELL;
        if !valid {
            return Err(GenerateError(format!(
                "a cell of a realm is above 0 and at most {MOST_CELL:?} m across, not {size:?}"
            )));
        }
        let slot = cell.slot();
        if cell.i.max(cell.j) >= grid.get() {
            return Err(GenerateError(format!(
                "a realm with {grid} cells along each side has no cell {slot}"
            )));
        }
        let mut rng = slot_rng(world_seed, parent, GALAXY, &slot);
        let [x, y] = [cell.i, cell.j].map(|index| across(index, rng.unit(), size));
        let z = height(rng.unit(), size);
        Ok(Content::Galaxy(System {
            id: parent.child(&slot)?,
            position: [x, y, z],
        }))
    }
}

#[cfg(test)]
mod tests {
    use proptest::{collection::vec, prop_assert, prop_assert_eq, proptest};

    use super::*;
    use crate::generators::GeneratorSet;

    fn params(grid: u32, cell: Cell, cell_size: f64) -> Params {
        Params::Galaxy {
            grid: NonZeroU32::new(grid).unwrap(),
            cell,
            params: GalaxyParams { cell_size },
        }
    }

    fn system(set: &GeneratorSet, seed: u64, params: &Params) -> System {
        let realm = "auth:/prime".parse().unwrap();
        match set.generate(seed, &realm, params) {
            Ok(Content::Galaxy(system)) => system,
            other => panic!("{other:?}"),
        }
    }

    fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
        let squares = [0, 1, 2].map(|axis| (a[axis] - b[axis]) * (a[axis] - b[axis]));
        squares.iter().sum::<f64>().sqrt()
    }

    /// The largest index of a cell that has a neighbour after it in the largest grid.
    const LAST: u32 = u32::MAX - 2;

    proptest! {
        /// A2 of #276.
        #[test]
        fn the_system_of_a_cell_depends_on_no_other_cell(
            seed: u64,
            (i, j) in (0u32..100, 0u32..100),
            others in vec((0u32..100, 0u32..100), 1..8),
            grid in 100u32..,
        ) {
            let cell = Cell { i, j };
            let alone = system(&GeneratorSet::standard(), seed, &params(100, cell, 5.0e16));
            let set = GeneratorSet::standard();
            for (i, j) in others {
                system(&set, seed, &params(100, Cell { i, j }, 5.0e16));
            }
            // After other cells, and in a realm that has more of them.
            prop_assert_eq!(&system(&set, seed, &params(100, cell, 5.0e16)), &alone);
            prop_assert_eq!(&system(&set, seed, &params(grid, cell, 5.0e16)), &alone);
        }

        #[test]
        fn a_system_is_in_the_middle_of_its_cell_and_near_the_plane(
            seed: u64, i in 0..=LAST, j in 0..=LAST, cell_size in 1.0..=MOST_CELL,
        ) {
            let cell = Cell { i, j };
            let made = system(&GeneratorSet::standard(), seed, &params(u32::MAX, cell, cell_size));
            prop_assert_eq!(made.id.as_str(), format!("gen:/prime/s{i}-{j}"));
            // The 1e-5 is for rounding, which grows with the index.
            for (at, index) in [(made.position[0], i), (made.position[1], j)] {
                let across = at / cell_size - f64::from(index);
                prop_assert!((0.2 - 1e-5..=0.8 + 1e-5).contains(&across), "{across}");
            }
            let height = made.position[2] / cell_size;
            prop_assert!(height.abs() <= 0.1 + 1e-12, "{height}");
        }

        /// A3 of #276: the bound is that of ADR 0019, for the eight cells around one.
        #[test]
        fn systems_in_neighbouring_cells_are_never_far_apart(
            seed: u64, i in 0..=LAST, j in 0..=LAST, cell_size in 1.0..=MOST_CELL,
        ) {
            let set = GeneratorSet::standard();
            let at = |i, j| system(&set, seed, &params(u32::MAX, Cell { i, j }, cell_size)).position;
            let middle = at(i, j);
            for i2 in i.saturating_sub(1)..=i + 1 {
                for j2 in j.saturating_sub(1)..=j + 1 {
                    let cells = apart(middle, at(i2, j2)) / cell_size;
                    prop_assert!(cells <= 2.28, "{i2} {j2}: {cells}");
                }
            }
        }

        /// A8 of #297: the loader takes every place that the generator gives a cell.
        #[test]
        fn a_cell_can_have_every_place_that_the_generator_gives_it(
            seed: u64, i in 0..=LAST, j in 0..=LAST, cell_size in 1.0..=MOST_CELL,
        ) {
            let cell = Cell { i, j };
            let made = system(&GeneratorSet::standard(), seed, &params(u32::MAX, cell, cell_size));
            let bounds = cell.bounds(cell_size);
            for (x, [least, most]) in made.position.into_iter().zip(bounds) {
                prop_assert!((least..=most).contains(&x), "{x} is not from {least} to {most}");
            }
        }

        #[test]
        fn a_slot_gives_its_cell_back(i in 0..u32::MAX, j in 0..u32::MAX) {
            let cell = Cell { i, j };
            prop_assert_eq!(Cell::from_slot(&cell.slot(), NonZeroU32::MAX), Some(cell));
        }
    }

    #[test]
    fn systems_fill_the_part_of_their_cells_that_they_may() {
        let set = GeneratorSet::standard();
        let mut low = [f64::MAX; 3];
        let mut high = [f64::MIN; 3];
        for i in 0..1_000 {
            let made = system(&set, 7, &params(1_000, Cell { i, j: 5 }, 1.0));
            let across = [
                made.position[0] - f64::from(i),
                made.position[1] - 5.0,
                made.position[2],
            ];
            for axis in 0..3 {
                low[axis] = low[axis].min(across[axis]);
                high[axis] = high[axis].max(across[axis]);
            }
        }
        for (axis, [least, most]) in [[0.2, 0.8], [0.2, 0.8], [-0.1, 0.1]]
            .into_iter()
            .enumerate()
        {
            assert!((least..least + 0.01).contains(&low[axis]), "{low:?}");
            assert!((most - 0.01..most).contains(&high[axis]), "{high:?}");
        }
    }

    #[test]
    fn a_cell_outside_the_grid_or_of_a_size_outside_its_range_is_refused() {
        let realm = "auth:/prime".parse().unwrap();
        let made = |params: &Params| GeneratorSet::standard().generate(7, &realm, params);
        let last = Cell { i: 2, j: 2 };
        for cell_size in [0.0_f64.next_up(), MOST_CELL] {
            let params = params(3, last, cell_size);
            assert!(made(&params).is_ok(), "refused: {params:?}");
        }
        for cell_size in [
            0.0,
            -0.0,
            -1.0,
            MOST_CELL.next_up(),
            f64::INFINITY,
            f64::NAN,
        ] {
            let error = made(&params(3, last, cell_size)).unwrap_err().to_string();
            assert!(error.contains("a cell of a realm"), "{cell_size}: {error}");
        }
        for cell in [Cell { i: 3, j: 0 }, Cell { i: 0, j: 3 }] {
            let error = made(&params(3, cell, 1.0)).unwrap_err().to_string();
            assert!(error.contains(&cell.slot()), "{error}");
        }
    }

    #[test]
    fn what_is_no_slot_of_the_grid_is_no_cell() {
        let grid = NonZeroU32::new(8).unwrap();
        assert_eq!(Cell::from_slot("s3-7", grid), Some(Cell { i: 3, j: 7 }));
        for slot in [
            "", "s", "s3", "s8-0", "s0-8", "s03-7", "s+3-7", "s3-7-1", "r3-7", "3-7", "s3-", "s-7",
        ] {
            assert_eq!(Cell::from_slot(slot, grid), None, "{slot:?}");
        }
    }
}
