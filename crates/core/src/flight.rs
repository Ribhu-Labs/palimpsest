//! The flight of a ship: one step of its motion (`docs/adr/0020-ships-flight-and-the-drive.md`).

use crate::lookup::{dot, unit};

/// With assistance on, in metres per second.
const TOP_SPEED: f64 = 1_000.0;

/// In radians per second.
const TURN_RATE: f64 = 1.0;

/// How far above the ground the floor is, in radii of the body.
const CLEARANCE: f64 = 0.02;

/// In radii of the body, unless the arrival radius is larger.
const CEILING: f64 = 10.0;

/// The gravity at the arrival radius, in metres per second squared, unless that would be nearer
/// to the centre than [`NEAREST_ARRIVAL`].
const ARRIVAL_GRAVITY: f64 = 5.0;

/// In radii of the body.
const NEAREST_ARRIVAL: f64 = 1.1;

/// Where a ship is, how it moves and how it is turned, along the axes of its body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// In metres from the centre of the body.
    pub place: [f64; 3],
    /// In metres per second.
    pub velocity: [f64; 3],
    /// The unit quaternion `[x, y, z, w]` that turns the ship's own axes, right, forward and up,
    /// onto those of the body.
    pub attitude: [f64; 4],
}

/// What a ship is to its motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ship {
    /// In kilograms.
    pub mass: f64,
    /// Forwards, in newtons. Every other way the ship has half of it.
    pub thrust: f64,
}

/// The body that a ship flies at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attractor {
    /// In m^3/s^2.
    pub gm: f64,
    /// In metres.
    pub radius: f64,
    /// How far from the centre the ground is, in metres, under the place where the step starts.
    /// The radius where a body has no terrain.
    pub ground: f64,
}

/// What the pilot asks for. Each triple is along or about the ship's axes right, forward and up.
/// One longer than 1 counts as 1 long, and one with a number that is not finite as none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    /// With assistance the part of the top speed to fly at, and without it that of the thrust of
    /// each axis.
    pub thrust: [f64; 3],
    /// The part of the turn rate, by the right-hand rule: the first number lifts the nose, the
    /// second rolls the top to the right, and the third turns the nose to the left.
    pub turn: [f64; 3],
    /// Whether the flight computer brings the ship to the velocity asked for, and carries its
    /// weight.
    pub assistance: bool,
}

/// How far from the centre of a body a ship arrives, in metres.
pub fn arrival_radius(gm: f64, radius: f64) -> f64 {
    let (by_gravity, nearest) = ((gm / ARRIVAL_GRAVITY).sqrt(), radius * NEAREST_ARRIVAL);
    if by_gravity > nearest {
        by_gravity
    } else {
        nearest
    }
}

/// What a ship has upwards, and every way but forwards, of what it has forwards (ADR 0020, D5).
pub(crate) fn off_the_nose(forwards: f64) -> f64 {
    forwards / 2.0
}

/// The attitude of a ship that is level where the unit vector `up` points away from the body: its
/// top is along `up`, by the shortest turn from the axes of the body, or for `up` below the plane
/// of the first two axes by half a turn about the first one and then the shortest.
pub(crate) fn level(up: [f64; 3]) -> [f64; 4] {
    level_as(up, up[2] < 0.0)
}

/// As [`level`], but by the rule for an up below the plane of the first two axes if `below`, and by
/// that for one above it if not. Either serves for an up near the plane.
pub(crate) fn level_as([x, y, z]: [f64; 3], below: bool) -> [f64; 4] {
    // Where the rule fits the up, or nearly, each has a length of nearly 1 or more before it is
    // made 1.
    let turned = if !below {
        [-y, x, 0.0, 1.0 + z]
    } else {
        [1.0 - z, 0.0, x, -y]
    };
    let length = turned.iter().fold(0.0, |sum, x| sum + x * x).sqrt();
    turned.map(|x| x / length)
}

/// How far from the centre of a body the floor of a flown ship is, where the ground is `ground`
/// from it (ADR 0020, D7).
pub(crate) fn floor(ground: f64, radius: f64) -> f64 {
    ground + radius * CLEARANCE
}

/// The motion of a ship `seconds` later, by semi-implicit Euler: the velocity changes first, and
/// the new one moves the ship.
///
/// The two triples of `input` can be any numbers. All others are finite, and the mass, the
/// thrust, the `gm`, the radius and `seconds` are above 0; the attitude is as long as a step
/// leaves it; the floor is below the ceiling; and the ship is not at the centre of the body.
/// Otherwise, and where the step ends at the centre or a number gets too large for an `f64`, the
/// motion can be one that is not finite: the caller looks.
pub fn step(from: Motion, ship: Ship, body: Attractor, input: Input, seconds: f64) -> Motion {
    let turn = at_most_1(input.turn).map(|x| x * TURN_RATE * seconds / 2.0);
    let attitude = turned(from.attitude, turn);

    let up = unit(from.place);
    let height = dot(from.place, up);
    // Not by the square of the height, which can be no number.
    let gravity = up.map(|x| -x * (body.gm / height / height));

    let axes = axes(attitude);
    let thrust = at_most_1(input.thrust);
    let most = ship.thrust / ship.mass;
    // Along the ship's axes, each held to its own limit.
    let push = [0, 1, 2].map(|k| {
        let limit = |sign: f64| {
            if k == 1 && sign > 0.0 {
                most
            } else {
                off_the_nose(most)
            }
        };
        if !input.assistance {
            return thrust[k] * limit(thrust[k]);
        }
        let missing = thrust[k] * TOP_SPEED - dot(from.velocity, axes[k]);
        let wanted = missing / seconds - dot(gravity, axes[k]);
        let limit = limit(wanted);
        if wanted.abs() > limit {
            limit.copysign(wanted)
        } else {
            wanted
        }
    });
    let velocity = [0, 1, 2].map(|k| {
        let push = push[0] * axes[0][k] + push[1] * axes[1][k] + push[2] * axes[2][k];
        from.velocity[k] + (push + gravity[k]) * seconds
    });
    let place = [0, 1, 2].map(|k| from.place[k] + velocity[k] * seconds);
    let (place, velocity) = between_the_bounds(place, velocity, body);
    Motion {
        place,
        velocity,
        attitude,
    }
}

/// A place below the floor or above the ceiling is moved onto it, straight up or down, and loses
/// the speed that goes through it.
fn between_the_bounds(
    place: [f64; 3],
    velocity: [f64; 3],
    body: Attractor,
) -> ([f64; 3], [f64; 3]) {
    let floor = floor(body.ground, body.radius);
    let (far, arrival) = (body.radius * CEILING, arrival_radius(body.gm, body.radius));
    let ceiling = if arrival > far { arrival } else { far };

    let up = unit(place);
    let height = dot(place, up);
    let climb = dot(velocity, up);
    let (bound, through) = if height < floor {
        (floor, climb < 0.0)
    } else if height > ceiling {
        (ceiling, climb > 0.0)
    } else {
        return (place, velocity);
    };
    let lost = if through { climb } else { 0.0 };
    (
        up.map(|x| x * bound),
        [0, 1, 2].map(|k| velocity[k] - lost * up[k]),
    )
}

fn at_most_1(triple: [f64; 3]) -> [f64; 3] {
    if !triple.iter().all(|x| x.is_finite()) {
        [0.0; 3]
    } else if dot(triple, triple) > 1.0 {
        unit(triple)
    } else {
        triple
    }
}

/// The attitude after a turn about the ship's axes, given as half its angle along its axis. For
/// a small angle that and 1 are nearly the sine and the cosine, and the length is made 1 again.
fn turned([x, y, z, w]: [f64; 4], [a, b, c]: [f64; 3]) -> [f64; 4] {
    let new = [
        x + w * a + y * c - z * b,
        y + w * b + z * a - x * c,
        z + w * c + x * b - y * a,
        w - x * a - y * b - z * c,
    ];
    let length = new.iter().fold(0.0, |sum, x| sum + x * x).sqrt();
    new.map(|x| x / length)
}

/// The ship's axes right, forward and up, along those of the body.
fn axes([x, y, z, w]: [f64; 4]) -> [[f64; 3]; 3] {
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + w * x),
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}
