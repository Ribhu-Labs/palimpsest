//! The nested frames: a body in its system, and a region's surface on its body
//! (`docs/adr/0007-frames-and-celestial-motion.md`).

use crate::{celestial::Rotation, clock::GameTime};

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
    /// turning with it. `centre` is where the body is at `time`.
    pub fn body(centre: [f64; 3], rotation: Rotation, time: GameTime) -> Option<Self> {
        let axes = rotation.axes(time)?;
        Some(Self {
            origin: centre,
            axes,
        })
    }

    /// The position in the parent of a position in this frame.
    pub fn to_parent(self, position: [f64; 3]) -> [f64; 3] {
        let [a, b, c] = self.axes;
        [0, 1, 2].map(|k| {
            let turned = position[0] * a[k] + position[1] * b[k] + position[2] * c[k];
            self.origin[k] + turned
        })
    }

    /// The position in this frame of a position in the parent.
    pub fn to_child(self, position: [f64; 3]) -> [f64; 3] {
        let [x, y, z] = [0, 1, 2].map(|k| position[k] - self.origin[k]);
        self.axes
            .map(|axis| x * axis[0] + y * axis[1] + z * axis[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    use proptest::{array::uniform3, prop_assert, proptest};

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
    }
}
