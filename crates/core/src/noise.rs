//! Gradient noise in three dimensions: Perlin's fade curve and gradients of 2002,
//! with a hash of the seed and the lattice point in place of his table.

use crate::determinism::SplitMix64;

/// Smooth noise between about -1 and 1, which is 0 at every whole-number point.
/// `at` must stay within 2^53 of zero. `seed` must come from a hash, as a child seed
/// does: seeds that differ in few bits give the same gradients in other places.
pub(crate) fn noise(seed: u64, at: [f64; 3]) -> f64 {
    let low = at.map(f64::floor);
    let [x, y, z] = [0, 1, 2].map(|axis| at[axis] - low[axis]);
    let corner = |i: u8, j: u8, k: u8| {
        let [i, j, k] = [i, j, k].map(f64::from);
        let point = [low[0] + i, low[1] + j, low[2] + k];
        let hash = point.iter().fold(seed, |hash, &whole| {
            SplitMix64::new(hash ^ whole as i64 as u64).next_u64()
        });
        gradient(hash, x - i, y - j, z - k)
    };
    let [u, v, w] = [x, y, z].map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let mix = |t: f64, a: f64, b: f64| a + t * (b - a);
    let edge = |j, k| mix(u, corner(0, j, k), corner(1, j, k));
    let side = |k| mix(v, edge(0, k), edge(1, k));
    mix(w, side(0), side(1))
}

/// The product of (x, y, z) and one of the 12 vectors from a cube's centre to the
/// middle of its edges. `hash` picks one of 16: four vectors come up twice.
fn gradient(hash: u64, x: f64, y: f64, z: f64) -> f64 {
    let pick = hash & 15;
    let u = if pick < 8 { x } else { y };
    let v = match pick {
        0..4 => y,
        12 | 14 => x,
        _ => z,
    };
    (if pick & 1 == 0 { u } else { -u }) + (if pick & 2 == 0 { v } else { -v })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{array::uniform3, prop_assert, prop_assert_eq, proptest};

    /// The slope along each axis, from both sides of `at`.
    fn slope(seed: u64, at: [f64; 3], step: f64) -> [f64; 3] {
        [0, 1, 2].map(|axis| {
            let mut next = at;
            next[axis] += step;
            (noise(seed, next) - noise(seed, at)) / step
        })
    }

    #[test]
    fn every_gradient_is_an_edge_of_the_cube_and_all_occur() {
        let mut gradients: Vec<[i64; 3]> = (0..200)
            .map(|x| slope(7, [f64::from(x), 3.0, -5.0], 1e-6).map(|s| s.round() as i64))
            .collect();
        gradients.sort();
        gradients.dedup();
        assert_eq!(gradients.len(), 12);
        for gradient in gradients {
            assert_eq!(
                gradient.map(i64::abs).iter().sum::<i64>(),
                2,
                "{gradient:?}"
            );
            assert_eq!(gradient.map(i64::abs).iter().max(), Some(&1));
        }
    }

    proptest! {
        #[test]
        fn a_lattice_point_is_zero(seed: u64, at in uniform3(-1_000_000i32..1_000_000)) {
            prop_assert_eq!(noise(seed, at.map(f64::from)), 0.0);
        }

        #[test]
        fn noise_is_bounded(seed: u64, at in uniform3(-1e6..1e6)) {
            prop_assert!(noise(seed, at).abs() <= 1.04);
        }

        #[test]
        fn noise_has_no_step_or_kink_between_cells(
            seed: u64,
            at in uniform3(-1_000i32..1_000),
            inside in uniform3(0.01..0.99),
            axis in 0usize..3,
        ) {
            // A point on a face between two cells.
            let mut at: [f64; 3] = [0, 1, 2].map(|k| f64::from(at[k]) + inside[k]);
            at[axis] = at[axis].floor();
            let (before, after) = (slope(seed, at, -1e-6), slope(seed, at, 1e-6));
            for k in 0..3 {
                prop_assert!((before[k] - after[k]).abs() < 1e-3, "{before:?} {after:?}");
            }
        }

        #[test]
        fn seeds_give_different_noise(seed: u64, at in uniform3(-1_000i32..1_000)) {
            let near = |seed, x: f64| noise(seed, at.map(|k| f64::from(k) + x));
            // In several cells: one cell can have the same gradients by chance.
            let differs = (1..8).any(|k| {
                let x = 1.13 * f64::from(k);
                near(seed, x) != near(seed ^ 1, x)
            });
            prop_assert!(differs);
        }
    }
}
