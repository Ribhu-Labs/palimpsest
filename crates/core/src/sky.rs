//! Where the bodies of a game are at a game time, how they are turned, and the sky that
//! follows for the player (`docs/adr/0007-frames-and-celestial-motion.md`).

use std::{f64::consts::PI, fmt};

use crate::{
    celestial::Rotation,
    clock::GameTime,
    fact::Position,
    frame::Frame,
    lookup::unit,
    path_id::PathId,
    region::Region,
    setting::Setting,
    system::{Bodies, system_of},
};

/// The farthest that a coordinate of the player may be from the centre of the body, in
/// metres. Past it a square may not be finite.
const FARTHEST: f64 = 1.0e18;

/// Where a body is in the frame of its system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InSystem {
    /// In metres from the one body of the system without a parent.
    pub position: [f64; 3],
    /// How many steps the solver of Kepler's equation took, for the body and for each one
    /// that it goes round with. No time takes more than another.
    pub iterations: u32,
}

/// A body as the player sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct InSky {
    pub body: PathId,
    /// The unit vector to its centre, along east, north and up in the player's region, or, on a
    /// body without regions, where the player is.
    pub direction: [f64; 3],
    /// Half the angle that it covers, in radians.
    pub angular_radius: f64,
}

/// Why a query has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SkyError {
    /// There is no body with this ID: none of a pack, and for a query of a game none that is
    /// generated.
    NoSuchBody(PathId),
    /// The answer needs this field of the body, and the body has no value of use for it: no pack
    /// gives it one, or it is a body without regions and nobody is there in a ship.
    Lacks { body: PathId, field: &'static str },
    /// This system has more than one body without a parent, so it has no origin.
    NoOrigin(PathId),
    /// The position is the centre of its body, or too far from it.
    NoSuchPlace,
}

impl fmt::Display for SkyError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoSuchBody(id) => write!(f, "no body has the ID {id}"),
            Self::Lacks { body, field } => write!(f, "{body} has no {field} of use"),
            Self::NoOrigin(system) => {
                write!(f, "more than one body of {system} has no parent")
            }
            Self::NoSuchPlace => write!(
                f,
                "a position has three coordinates from -{FARTHEST:e} to {FARTHEST:e} that are not all zero"
            ),
        }
    }
}

impl std::error::Error for SkyError {}

/// Where a body of a pack is at `time`. This and the other functions here know no generated
/// body. A game has [`Core::sky`](crate::command::Core::sky) for the sky with them, and no
/// query for the position or the axes of one.
pub fn position(setting: &Setting, body: &PathId, time: GameTime) -> Result<InSystem, SkyError> {
    position_of(Bodies::authored(setting), body, time)
}

/// [`position`] of a body of a game.
pub(crate) fn position_of(
    bodies: Bodies,
    body: &PathId,
    time: GameTime,
) -> Result<InSystem, SkyError> {
    found(bodies, body)?;
    neighbours(bodies, body)?;
    place(bodies, body, time)
}

/// The axes of the frame of a body at `time`, as unit vectors of its system. The last one is
/// its north pole. Of the bodies of packs alone, as [`position`].
pub fn orientation(
    setting: &Setting,
    body: &PathId,
    time: GameTime,
) -> Result<[[f64; 3]; 3], SkyError> {
    orientation_of(Bodies::authored(setting), body, time)
}

/// [`orientation`] of a body of a game.
pub(crate) fn orientation_of(
    bodies: Bodies,
    body: &PathId,
    time: GameTime,
) -> Result<[[f64; 3]; 3], SkyError> {
    let rotation = found(bodies, body)?;
    let axes = rotation.and_then(|rotation| rotation.axes(time));
    axes.ok_or_else(|| lacks(body, "rotation_period"))
}

/// Every other body of the system as seen from `here`, in the order of their IDs. The ground
/// hides nothing: a body below the horizon of the centre of the player's region has a negative
/// third coordinate.
///
/// A body that the player is inside of has an angular radius of pi, and one at whose very
/// centre the player is has a direction of zeros.
///
/// It knows the bodies of packs alone, as [`position`]: a game has
/// [`Core::sky`](crate::command::Core::sky) for its generated ones too. It knows no ship either,
/// so a body without regions has no sky here, while `Core::sky` can have one for a player aboard.
pub fn sky(setting: &Setting, here: &Position, time: GameTime) -> Result<Vec<InSky>, SkyError> {
    sky_of(Bodies::authored(setting), here, time, false)
}

/// [`sky()`] in a game.
pub(crate) fn sky_of(
    bodies: Bodies,
    here: &Position,
    time: GameTime,
    aboard: bool,
) -> Result<Vec<InSky>, SkyError> {
    let rotation = found(bodies, &here.body)?;
    let id = &here.body;
    let near = |x: &f64| (-FARTHEST..=FARTHEST).contains(x);
    if !here.coordinates.iter().all(near) || here.coordinates == [0.0; 3] {
        return Err(SkyError::NoSuchPlace);
    }
    let neighbours = neighbours(bodies, id)?;
    let surface = match bodies.shape(id) {
        Some(shape) => {
            let region = Region::at(here.coordinates, shape.region_grid);
            Frame::surface(region, shape).ok_or_else(|| lacks(id, "radius"))?
        }
        // A ship can be at a body without regions, and the axes there are those at its place.
        None if aboard => Frame::level(unit(here.coordinates)),
        None => return Err(lacks(id, "region_grid")),
    };
    let rotation = rotation.ok_or_else(|| lacks(id, "rotation_period"))?;
    let centre = place(bodies, id, time)?.position;
    let turning = Frame::body(centre, rotation, time);
    let turning = turning.ok_or_else(|| lacks(id, "rotation_period"))?;

    let others = neighbours.into_iter().filter(|(other, ..)| other != id);
    let seen = others.map(|(other, _, radius)| {
        let at = place(bodies, &other, time)?.position;
        let at = turning.to_child(at);
        // Not from the surface: a pack can give a body a radius that the way there is lost in.
        let way = [0, 1, 2].map(|k| at[k] - here.coordinates[k]);
        let [x, y, z] = surface.along_axes(way);
        let distance = libm::sqrt(x * x + y * y + z * z);
        let radius = radius.ok_or_else(|| lacks(&other, "radius"))?;
        Ok(InSky {
            body: other,
            direction: if distance > 0.0 {
                [x, y, z].map(|x| x / distance)
            } else {
                [0.0; 3]
            },
            angular_radius: if distance < radius {
                PI
            } else {
                libm::asin(radius / distance)
            },
        })
    });
    seen.collect()
}

/// Where a body is, along the bodies that it goes round with. The setting has loaded, so they
/// are few and end at one without a parent.
fn place(bodies: Bodies, body: &PathId, time: GameTime) -> Result<InSystem, SkyError> {
    let mut sum = InSystem {
        position: [0.0; 3],
        iterations: 0,
    };
    let mut id = body.clone();
    loop {
        let body = bodies.orbit(&id);
        let (parent, orbit) = body.ok_or_else(|| SkyError::NoSuchBody(id.clone()))?;
        let Some(parent) = parent else {
            return Ok(sum);
        };
        let (orbit, gm) = orbit.ok_or_else(|| lacks(&id, "orbit"))?;
        let on = orbit.position(gm, time);
        let on = on.ok_or_else(|| lacks(&id, "orbit.semi_major_axis"))?;
        sum.position = [0, 1, 2].map(|k| sum.position[k] + on.position[k]);
        sum.iterations += on.iterations;
        id = parent;
    }
}

/// The bodies of the system of this one, itself among them, if the system has an origin.
fn neighbours(bodies: Bodies, body: &PathId) -> Result<Vec<(PathId, bool, Option<f64>)>, SkyError> {
    let own = system_of(body).ok_or_else(|| SkyError::NoSuchBody(body.clone()))?;
    let there = bodies.members(&own);
    let roots = there.iter().filter(|(_, has_parent, _)| !has_parent);
    if roots.count() > 1 {
        return Err(SkyError::NoOrigin(own));
    }
    Ok(there)
}

/// The rotation of a body that the game has, which the body may not have.
fn found(bodies: Bodies, body: &PathId) -> Result<Option<Rotation>, SkyError> {
    let found = bodies.rotation(body);
    found.ok_or_else(|| SkyError::NoSuchBody(body.clone()))
}

fn lacks(body: &PathId, field: &'static str) -> SkyError {
    SkyError::Lacks {
        body: body.clone(),
        field,
    }
}
