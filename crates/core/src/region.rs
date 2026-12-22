//! The regions of a body. Its surface is a cube-sphere: six faces, each a grid of
//! `region_grid` by `region_grid` regions
//! (`docs/adr/0003-path-ids-generators-and-world-scale.md`).

use std::{f64::consts::FRAC_PI_2, num::NonZeroU32};

/// One region: a cell of a face's grid. Faces 0 to 5 look along +x, -x, +y, -y,
/// +z and -z; `i` and `j` count along the next axis and the one after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Region {
    pub face: u8,
    pub i: u32,
    pub j: u32,
}

impl Region {
    /// The region that `direction`, body-fixed and of any length, points at.
    pub fn at(direction: [f64; 3], region_grid: NonZeroU32) -> Self {
        let [x, y, z] = direction.map(f64::abs);
        let axis = if x >= y && x >= z {
            0
        } else if y >= z {
            1
        } else {
            2
        };
        let n = region_grid.get();
        let cell = |side: usize| {
            let across = direction[(axis + side) % 3] / direction[axis].abs();
            let part = 0.5 + libm::atan(across) / FRAC_PI_2;
            // The far edge of a face belongs to its last region.
            ((part * f64::from(n)) as u32).min(n - 1)
        };
        Self {
            face: 2 * axis as u8 + u8::from(direction[axis] < 0.0),
            i: cell(1),
            j: cell(2),
        }
    }

    /// The body-fixed unit vector to a point of this region. `part` is how far
    /// across it the point is, from 0 to 1, along `i` and along `j`.
    pub fn direction(self, region_grid: NonZeroU32, part: [f64; 2]) -> [f64; 3] {
        // Equal steps of angle, not of length: regions then differ little in size.
        let across = |cell: u32, part: f64| {
            let part = (f64::from(cell) + part) / f64::from(region_grid.get());
            libm::tan((part - 0.5) * FRAC_PI_2)
        };
        let (a, b) = (across(self.i, part[0]), across(self.j, part[1]));
        let length = (1.0 + a * a + b * b).sqrt();
        let axis = usize::from(self.face / 2);
        let mut direction = [0.0; 3];
        direction[axis] = if self.face.is_multiple_of(2) {
            1.0
        } else {
            -1.0
        } / length;
        direction[(axis + 1) % 3] = a / length;
        direction[(axis + 2) % 3] = b / length;
        direction
    }

    /// The region's slot in its body: `r<face>-<i>-<j>`.
    pub fn slot(self) -> String {
        format!("r{}-{}-{}", self.face, self.i, self.j)
    }

    /// The region with this slot, if the grid has it.
    pub fn from_slot(slot: &str, region_grid: NonZeroU32) -> Option<Self> {
        let mut numbers = slot.strip_prefix('r')?.split('-');
        let region = Self {
            face: numbers.next()?.parse().ok()?,
            i: numbers.next()?.parse().ok()?,
            j: numbers.next()?.parse().ok()?,
        };
        let n = region_grid.get();
        let exists = region.face < 6 && region.i < n && region.j < n && region.slot() == slot;
        exists.then_some(region)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    use proptest::{array::uniform3, prop_assert, prop_assert_eq, prop_assume, proptest};

    fn grid(n: u32) -> NonZeroU32 {
        NonZeroU32::new(n).unwrap()
    }

    fn length([x, y, z]: [f64; 3]) -> f64 {
        (x * x + y * y + z * z).sqrt()
    }

    /// How far `direction` is from the middle of its region, on a sphere of radius 1.
    fn from_middle(direction: [f64; 3], n: u32) -> f64 {
        let middle = Region::at(direction, grid(n)).direction(grid(n), [0.5, 0.5]);
        let unit = direction.map(|x| x / length(direction));
        length([0, 1, 2].map(|axis| unit[axis] - middle[axis]))
    }

    /// The farthest that can be: half the longer diagonal of a region at a corner of
    /// the cube, where regions are skewed the most. Half a region is a quarter turn
    /// over 2n wide, and that diagonal is the square root of 8/3 times as long.
    fn farthest(n: u32) -> f64 {
        PI / 6f64.sqrt() / f64::from(n) + 1e-15
    }

    #[test]
    fn a_direction_at_a_corner_of_the_cube_is_near_the_middle_of_its_region() {
        for (direction, n) in [
            // Found by a run without a fixed seed.
            (
                [-0.892911688990171, 0.9136424626297641, 0.7487773741168682],
                2_876,
            ),
            ([1.0, 1.0, 1.0], 4_999),
            ([-1.0, 1.0, -1.0], 4_999),
        ] {
            let far = from_middle(direction, n);
            assert!(far <= farthest(n), "{direction:?} {n}: {far}");
        }
    }

    #[test]
    fn each_axis_points_at_the_middle_of_its_face() {
        for (face, direction) in [
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ]
        .into_iter()
        .enumerate()
        {
            let region = Region {
                face: face as u8,
                i: 2,
                j: 2,
            };
            assert_eq!(Region::at(direction, grid(5)), region);
            assert_eq!(region.direction(grid(5), [0.5, 0.5]), direction);
        }
    }

    #[test]
    fn the_corners_of_the_cube_are_in_the_grid() {
        for corner in 0..8 {
            let direction = [1, 2, 4].map(|bit| if corner & bit == 0 { 1.0 } else { -1.0 });
            let region = Region::at(direction, grid(7));
            assert!(region.i < 7 && region.j < 7, "{region:?}");
        }
    }

    #[test]
    fn regions_differ_little_in_size() {
        // Of the 32 by 32 regions of a face, the widest against the narrowest.
        let width = |i, j| {
            let region = Region { face: 0, i, j };
            let [a, b] = [[0.0, 0.5], [1.0, 0.5]].map(|part| region.direction(grid(32), part));
            length([0, 1, 2].map(|axis| a[axis] - b[axis]))
        };
        let widths = (0..32).flat_map(|i| (0..32).map(move |j| width(i, j)));
        let (least, most) = widths.fold((f64::MAX, 0.0), |(a, b), w| (w.min(a), w.max(b)));
        assert!(most / least < 1.5, "{least} {most}");
    }

    #[test]
    fn only_a_slot_of_the_grid_is_a_region() {
        let region = Region {
            face: 5,
            i: 0,
            j: 9,
        };
        assert_eq!(Region::from_slot("r5-0-9", grid(10)), Some(region));
        for slot in [
            "", "r", "r5", "r5-0", "5-0-9", "r5-0-9-1", "r6-0-9", "r5-0-10", "r5-10-0", "r5-00-9",
            "r05-0-9", "r5-+0-9", "r5--0-9", "R5-0-9", "r5-0-", "site-0",
        ] {
            assert_eq!(Region::from_slot(slot, grid(10)), None, "{slot:?}");
        }
    }

    proptest! {
        #[test]
        fn a_region_round_trips(
            face in 0u8..6,
            n in 1u32..1 << 24,
            cell: [u32; 2],
            part in [0.001..0.999, 0.001..0.999],
        ) {
            let region = Region { face, i: cell[0] % n, j: cell[1] % n };
            let direction = region.direction(grid(n), part);
            prop_assert!((length(direction) - 1.0).abs() < 1e-14);
            prop_assert_eq!(Region::at(direction, grid(n)), region);
            prop_assert_eq!(Region::from_slot(&region.slot(), grid(n)), Some(region));
        }

        #[test]
        fn a_direction_is_near_the_middle_of_its_region(
            direction in uniform3(-1.0..1.0),
            n in 1u32..5_000,
        ) {
            prop_assume!(length(direction) > 1e-3);
            let far = from_middle(direction, n);
            prop_assert!(far <= farthest(n), "{far}");
        }
    }
}
