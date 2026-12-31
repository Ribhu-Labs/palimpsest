//! The nested frames: a body in its system, and a region's surface on its body
//! (`docs/adr/0007-frames-and-celestial-motion.md`).

use crate::{
    celestial::Rotation,
    clock::GameTime,
    generators::Body,
    lookup::{has_direction, unit},
    region::Region,
};

/// Whether a frame can start this far from the centre of its body.
fn is_radius(radius: f64) -> bool {
    (f64::MIN_POSITIVE..f64::INFINITY).contains(&radius)
}

/// Where a frame is in its parent, at one game time. Both are in metres, along three axes at
/// right angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// In the parent.
    origin: [f64; 3],
    /// The axes of this frame, as unit vectors of the parent.
    axes: [[f64; 3]; 3],
}

impl Frame {
    /// The frame of a body in the frame of its system: from the centre of the body, and
    /// turning with it. `centre` is where the body is at `time`. `None` if that is not
    /// finite, or if the body has no axes.
    pub fn body(centre: [f64; 3], rotation: Rotation, time: GameTime) -> Option<Self> {
        let axes = rotation.axes(time)?;
        let finite = centre.iter().all(|x| x.is_finite());
        finite.then_some(Self {
            origin: centre,
            axes,
        })
    }

    /// The frame of a region in the frame of its body: from the centre of the region on the
    /// reference sphere, with the axes east, north and up. At a pole, where nothing is east,
    /// the second axis of the body stands in for it. `None` if the grid of the body does not
    /// have the region, or if its radius is not a normal number above 0.
    pub fn surface(region: Region, body: Body) -> Option<Self> {
        let Region { face, i, j } = region;
        let n = body.region_grid.get();
        if face >= 6 || i >= n || j >= n || !is_radius(body.radius) {
            return None;
        }
        let up = region.direction(body.region_grid, [0.5, 0.5]);
        Some(Self {
            origin: up.map(|x| x * body.radius),
            ..Self::level(up)
        })
    }

    /// The frame over a place of a body without regions, such as a star: from where the line
    /// to the place meets the reference sphere, with east, north and up there as
    /// [`Frame::surface`] has them. `None` if the place is the centre of the body or not
    /// finite, or if `radius` is not a normal number above 0.
    pub fn over(place: [f64; 3], radius: f64) -> Option<Self> {
        if !has_direction(place) || !is_radius(radius) {
            return None;
        }
        let up = unit(place);
        Some(Self {
            origin: up.map(|x| x * radius),
            ..Self::level(up)
        })
    }

    /// East, north and up where `up`, a unit vector, leads, as [`Frame::surface`] has them. It
    /// starts where the parent does.
    pub(crate) fn level(up: [f64; 3]) -> Self {
        let [x, y, z] = up;
        let from_axis = libm::sqrt(x * x + y * y);
        let (cos, sin) = if from_axis > 0.0 {
            (x / from_axis, y / from_axis)
        } else {
            (1.0, 0.0)
        };
        Self {
            origin: [0.0; 3],
            axes: [[-sin, cos, 0.0], [-z * cos, -z * sin, from_axis], up],
        }
    }

    /// The position in the parent of a position in this frame.
    pub fn to_parent(self, position: [f64; 3]) -> [f64; 3] {
        let turned = self.out_of_axes(position);
        [0, 1, 2].map(|k| self.origin[k] + turned[k])
    }

    /// The position in this frame of a position in the parent.
    pub fn to_child(self, position: [f64; 3]) -> [f64; 3] {
        self.along_axes([0, 1, 2].map(|k| position[k] - self.origin[k]))
    }

    /// The way between two places of the parent, along the axes of this frame. Where the frame
    /// starts does not count.
    pub(crate) fn along_axes(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        self.axes
            .map(|axis| x * axis[0] + y * axis[1] + z * axis[2])
    }

    /// The other way round: the way in the parent that `way` is along the axes of this frame.
    pub(crate) fn out_of_axes(self, way: [f64; 3]) -> [f64; 3] {
        let [a, b, c] = self.axes;
        [0, 1, 2].map(|k| way[0] * a[k] + way[1] * b[k] + way[2] * c[k])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{f64::consts::FRAC_PI_2, num::NonZeroU32};

    use proptest::{array::uniform3, prelude::*};

    const HOUR: GameTime = GameTime(3_600 * GameTime::SECOND.0);

    /// A body that turns once in four hours.
    fn spin(axial_tilt: f64) -> Rotation {
        Rotation {
            period: 14_400.0,
            axial_tilt,
        }
    }

    fn off(a: [f64; 3], b: [f64; 3]) -> f64 {
        let [x, y, z] = [0, 1, 2].map(|k| a[k] - b[k]);
        (x * x + y * y + z * z).sqrt()
    }

    #[test]
    fn a_body_frame_goes_along_and_turns_with_its_body() {
        let centre = [1_000.0, 2_000.0, 3_000.0];
        for (tilt, hours, inside, outside) in [
            (0.0, 0, [10.0, 0.0, 5.0], [1_010.0, 2_000.0, 3_005.0]),
            (0.0, 1, [10.0, 0.0, 5.0], [1_000.0, 2_010.0, 3_005.0]),
            (0.0, 6, [10.0, 0.0, 5.0], [990.0, 2_000.0, 3_005.0]),
            // The pole leans from the third axis of the system away from the second.
            (FRAC_PI_2, 1, [0.0, 0.0, 5.0], [1_000.0, 1_995.0, 3_000.0]),
            (FRAC_PI_2, 1, [10.0, 0.0, 0.0], [1_000.0, 2_000.0, 3_010.0]),
        ] {
            let time = GameTime(hours * HOUR.0);
            let frame = Frame::body(centre, spin(tilt), time).unwrap();
            let found = frame.to_parent(inside);
            assert!(off(found, outside) < 1e-9, "{found:?} {outside:?}");
            let found = frame.to_child(outside);
            assert!(off(found, inside) < 1e-9, "{found:?} {inside:?}");
        }
    }

    #[test]
    fn a_body_that_is_nowhere_or_does_not_turn_has_no_frame() {
        let at = |centre, period, axial_tilt| {
            let rotation = Rotation { period, axial_tilt };
            Frame::body(centre, rotation, HOUR)
        };
        assert!(at([1e300; 3], f64::MIN_POSITIVE, -1e300).is_some());
        assert!(at([0.0; 3], f64::MAX, 0.0).is_some());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(at([bad, 0.0, 0.0], 1.0, 0.0), None, "{bad}");
            assert_eq!(at([0.0, bad, 0.0], 1.0, 0.0), None, "{bad}");
            assert_eq!(at([0.0, 0.0, bad], 1.0, 0.0), None, "{bad}");
            assert_eq!(at([0.0; 3], bad, 0.0), None, "{bad}");
            assert_eq!(at([0.0; 3], 1.0, bad), None, "{bad}");
        }
        for period in [0.0, -0.0, -1.0] {
            assert_eq!(at([0.0; 3], period, 0.0), None, "{period}");
        }
    }

    /// The body has one region on each face, so the centre of each is on an axis.
    #[test]
    fn the_axes_of_a_surface_frame_are_east_north_and_up() {
        const R: f64 = 4_000_000.0;
        let body = Body {
            radius: R,
            region_grid: NonZeroU32::MIN,
        };
        let point = [10.0, 20.0, 30.0];
        let up = R + 30.0;
        for (face, expected) in [
            [up, 10.0, 20.0],
            [-up, -10.0, 20.0],
            [-10.0, up, 20.0],
            [10.0, -up, 20.0],
            // At a pole nothing is east. The second axis of the body stands in for it.
            [-20.0, 10.0, up],
            [20.0, 10.0, -up],
        ]
        .into_iter()
        .enumerate()
        {
            let region = Region {
                face: face as u8,
                i: 0,
                j: 0,
            };
            let frame = Frame::surface(region, body).unwrap();
            assert!(off(frame.to_parent(point), expected) < 1e-8, "{face}");
            assert!(off(frame.to_child(expected), point) < 1e-8, "{face}");
        }
    }

    #[test]
    fn a_region_that_the_body_does_not_have_has_no_frame() {
        let at = |face, i, j, radius| {
            let region_grid = NonZeroU32::new(5).unwrap();
            Frame::surface(
                Region { face, i, j },
                Body {
                    radius,
                    region_grid,
                },
            )
        };
        assert!(at(5, 4, 4, 1.0).is_some());
        for (face, i, j) in [(6, 0, 0), (255, 0, 0), (0, 5, 0), (0, 0, 5)] {
            assert_eq!(at(face, i, j, 1.0), None, "{face} {i} {j}");
        }
        for radius in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(at(0, 0, 0, radius), None, "{radius}");
        }
    }

    #[test]
    fn no_frame_is_over_what_is_no_place_or_on_a_body_without_a_radius() {
        for place in [
            [0.0; 3],
            [1.0, f64::NAN, 0.0],
            [f64::INFINITY, 0.0, 0.0],
            [0.0, 0.0, f64::NEG_INFINITY],
        ] {
            assert_eq!(Frame::over(place, 1.0), None, "{place:?}");
        }
        for radius in [0.0, -1.0, 1.0e-320, f64::NAN, f64::INFINITY] {
            assert_eq!(Frame::over([1.0, 0.0, 0.0], radius), None, "{radius}");
        }
    }

    /// A direction from the centre of a body: any one, and often a pole, the equator or an edge
    /// of a face.
    fn way() -> impl Strategy<Value = [f64; 3]> {
        prop_oneof![
            uniform3(-1.0..1.0).prop_filter("the centre", |way| *way != [0.0; 3]),
            proptest::sample::select(vec![
                [0.0, 0.0, 1.0],
                [0.0, 0.0, -1.0],
                [1.0, 0.0, 0.0],
                [-1.0, 1.0, 0.0],
                [1.0, 1.0, 1.0],
                [1.0, -1.0, 0.5],
            ]),
        ]
    }

    proptest! {
        #[test]
        fn a_frame_over_a_place_starts_at_the_radius_under_it_with_east_north_and_up_there(
            way in way(),
            magnitude in -3.0..12.0,
            radius in 1e3..1e9,
        ) {
            let place = way.map(|x: f64| x * 10f64.powf(magnitude));
            let frame = Frame::over(place, radius).unwrap();
            let origin = frame.to_parent([0.0; 3]);
            prop_assert!((off(origin, [0.0; 3]) / radius - 1.0).abs() < 1e-14);
            let [east, north, up] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
                .map(|axis| frame.to_parent(axis.map(|x| x * radius)))
                .map(|end| [0, 1, 2].map(|k| (end[k] - origin[k]) / radius));
            // Up leads to the place, north towards the pole and east along the ground.
            let to_place = place.map(|x| x / off(place, [0.0; 3]));
            prop_assert!(off(up, to_place) < 1e-14);
            prop_assert!(off(origin.map(|x| x / radius), to_place) < 1e-14);
            prop_assert!(east[2].abs() < 1e-14 && north[2] > -1e-14);
            prop_assert!((off(east, [0.0; 3]) - 1.0).abs() < 1e-14);
            let to_the_left = [
                up[1] * east[2] - up[2] * east[1],
                up[2] * east[0] - up[0] * east[2],
                up[0] * east[1] - up[1] * east[0],
            ];
            prop_assert!(off(north, to_the_left) < 1e-14);
        }

        /// So a view that stands over a ship and one that stands in a region turn alike.
        #[test]
        fn a_frame_over_the_middle_of_a_region_is_the_surface_frame_of_the_region(
            face in 0u8..6,
            grid in 1u32..1_000,
            cell: [u32; 2],
            radius in 1e3..1e9,
            point in uniform3(-1e6..1e6),
        ) {
            let region = Region { face, i: cell[0] % grid, j: cell[1] % grid };
            let region_grid = NonZeroU32::new(grid).unwrap();
            let surface = Frame::surface(region, Body { radius, region_grid }).unwrap();
            let over = Frame::over(surface.to_parent([0.0; 3]), radius).unwrap();
            let apart = off(over.to_parent(point), surface.to_parent(point));
            prop_assert!(apart <= rounding(radius), "{apart}");
        }
    }

    /// Neighbouring numbers are more than 1e-6 apart from about 8.6e9 on, so in metres no
    /// `f64` keeps a position to that where a planet is. There it keeps the last bit.
    fn rounding(distance: f64) -> f64 {
        (distance * f64::EPSILON).max(1e-6)
    }

    proptest! {
        #[test]
        fn a_position_goes_from_a_body_to_its_system_and_back(
            magnitude in 0.0..13.0,
            direction in uniform3(-1.0..1.0),
            position in uniform3(-1e7..1e7),
            period in 1e3..1e8,
            axial_tilt in -4.0..4.0,
            time: u64,
        ) {
            let centre = direction.map(|x: f64| x * 10f64.powf(magnitude));
            let rotation = Rotation { period, axial_tilt };
            let frame = Frame::body(centre, rotation, GameTime(time)).unwrap();
            let within = rounding(off(centre, [0.0; 3]) + off(position, [0.0; 3]));
            let there = off(frame.to_child(frame.to_parent(position)), position);
            prop_assert!(there <= within, "{there} {within}");
            let system = [0, 1, 2].map(|k| centre[k] + position[k]);
            let there = off(frame.to_parent(frame.to_child(system)), system);
            prop_assert!(there <= within, "{there} {within}");
        }

        #[test]
        fn a_position_goes_from_a_region_to_its_body_and_back(
            face in 0u8..6,
            grid in 1u32..,
            cell: [u32; 2],
            radius in 1e3..1e9,
            position in uniform3(-1e6..1e6),
        ) {
            let region = Region { face, i: cell[0] % grid, j: cell[1] % grid };
            let region_grid = NonZeroU32::new(grid).unwrap();
            let frame = Frame::surface(region, Body { radius, region_grid }).unwrap();
            let there = off(frame.to_child(frame.to_parent(position)), position);
            prop_assert!(there <= 1e-6, "{there}");
            let there = off(frame.to_parent(frame.to_child(position)), position);
            prop_assert!(there <= 1e-6, "{there}");

            // On the reference sphere, with up away from the centre, north towards the pole
            // and east along the ground.
            let origin = frame.to_parent([0.0; 3]);
            prop_assert_eq!(Region::at(origin, region_grid), region);
            let [east, north, up] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
                .map(|axis| frame.to_parent(axis.map(|x| x * radius)))
                .map(|end| [0, 1, 2].map(|k| (end[k] - origin[k]) / radius));
            prop_assert!(off(up, origin.map(|x| x / radius)) < 1e-14);
            prop_assert!(east[2].abs() < 1e-14 && north[2] > -1e-14);
            let to_the_left = [
                up[1] * east[2] - up[2] * east[1],
                up[2] * east[0] - up[0] * east[2],
                up[0] * east[1] - up[1] * east[0],
            ];
            prop_assert!(off(north, to_the_left) < 1e-14);
        }
    }
}
