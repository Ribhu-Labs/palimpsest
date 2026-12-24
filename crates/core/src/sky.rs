//! Where the bodies of a setting are at a game time, how they are turned, and the sky that
//! follows for the player (`docs/adr/0007-frames-and-celestial-motion.md`).

use std::{f64::consts::PI, fmt};

use crate::{
    clock::GameTime,
    fact::Position,
    frame::Frame,
    path_id::PathId,
    record::RecordType,
    region::Region,
    setting::{Record, Setting},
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
    /// The unit vector to its centre, along east, north and up in the player's region.
    pub direction: [f64; 3],
    /// Half the angle that it covers, in radians.
    pub angular_radius: f64,
}

/// Why a query has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SkyError {
    /// No pack of the setting has a body with this ID.
    NoSuchBody(PathId),
    /// The answer needs this field of the body, and no pack gives it a value of use.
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

/// Where a body is at `time`.
pub fn position(setting: &Setting, body: &PathId, time: GameTime) -> Result<InSystem, SkyError> {
    record(setting, body)?;
    neighbours(setting, body)?;
    place(setting, body, time)
}

/// The axes of the frame of a body at `time`, as unit vectors of its system. The last one is
/// its north pole.
pub fn orientation(
    setting: &Setting,
    body: &PathId,
    time: GameTime,
) -> Result<[[f64; 3]; 3], SkyError> {
    let rotation = setting.rotation(record(setting, body)?);
    let axes = rotation.and_then(|rotation| rotation.axes(time));
    axes.ok_or_else(|| lacks(body, "rotation_period"))
}

/// Every other body of the system as seen from `here`, in the order of their IDs. The ground
/// hides nothing: a body below the horizon of the centre of the player's region has a negative
/// third coordinate.
///
/// A body that the player is inside of has an angular radius of pi, and one at whose very
/// centre the player is has a direction of zeros.
pub fn sky(setting: &Setting, here: &Position, time: GameTime) -> Result<Vec<InSky>, SkyError> {
    let own = record(setting, &here.body)?;
    let id = &here.body;
    let near = |x: &f64| (-FARTHEST..=FARTHEST).contains(x);
    if !here.coordinates.iter().all(near) || here.coordinates == [0.0; 3] {
        return Err(SkyError::NoSuchPlace);
    }
    let neighbours = neighbours(setting, id)?;
    let shape = setting
        .body(id.as_str())
        .ok_or_else(|| lacks(id, "region_grid"))?;
    let region = Region::at(here.coordinates, shape.region_grid);
    let surface = Frame::surface(region, shape).ok_or_else(|| lacks(id, "radius"))?;
    let rotation = setting.rotation(own);
    let rotation = rotation.ok_or_else(|| lacks(id, "rotation_period"))?;
    let centre = place(setting, id, time)?.position;
    let turning = Frame::body(centre, rotation, time);
    let turning = turning.ok_or_else(|| lacks(id, "rotation_period"))?;

    let others = neighbours.into_iter().filter(|(other, _)| other != id);
    let seen = others.map(|(other, body)| {
        let at = place(setting, &other, time)?.position;
        let at = turning.to_child(at);
        // Not from the surface: a pack can give a body a radius that the way there is lost in.
        let way = [0, 1, 2].map(|k| at[k] - here.coordinates[k]);
        let [x, y, z] = surface.along_axes(way);
        let distance = libm::sqrt(x * x + y * y + z * z);
        let radius = body
            .float("radius")
            .ok_or_else(|| lacks(&other, "radius"))?;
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
fn place(setting: &Setting, body: &PathId, time: GameTime) -> Result<InSystem, SkyError> {
    let mut found = InSystem {
        position: [0.0; 3],
        iterations: 0,
    };
    let mut id = body.clone();
    loop {
        let body = record(setting, &id)?;
        let Some(parent) = parent(body) else {
            return Ok(found);
        };
        let (orbit, gm) = setting.orbit(body).ok_or_else(|| lacks(&id, "orbit"))?;
        let on = orbit.position(gm, time);
        let on = on.ok_or_else(|| lacks(&id, "orbit.semi_major_axis"))?;
        found.position = [0, 1, 2].map(|k| found.position[k] + on.position[k]);
        found.iterations += on.iterations;
        id = parent;
    }
}

/// The bodies of the system of this one, itself among them, if the system has an origin.
fn neighbours<'a>(
    setting: &'a Setting,
    body: &PathId,
) -> Result<Vec<(PathId, &'a Record)>, SkyError> {
    let system = |id: &PathId| id.as_str().rsplit_once('/')?.0.parse::<PathId>().ok();
    let own = system(body).ok_or_else(|| SkyError::NoSuchBody(body.clone()))?;
    let bodies = setting.records(RecordType::Body);
    let bodies = bodies.filter_map(|(id, body)| Some((id.parse().ok()?, body)));
    let bodies: Vec<_> = bodies
        .filter(|(id, _)| system(id).as_ref() == Some(&own))
        .collect();
    let roots = bodies.iter().filter(|(_, body)| parent(body).is_none());
    if roots.count() > 1 {
        return Err(SkyError::NoOrigin(own));
    }
    Ok(bodies)
}

/// The body that this one goes round.
fn parent(body: &Record) -> Option<PathId> {
    body.get("parent")?.as_str()?.parse().ok()
}

fn record<'a>(setting: &'a Setting, body: &PathId) -> Result<&'a Record, SkyError> {
    let found = setting.record(RecordType::Body, body.as_str());
    found.ok_or_else(|| SkyError::NoSuchBody(body.clone()))
}

fn lacks(body: &PathId, field: &'static str) -> SkyError {
    SkyError::Lacks {
        body: body.clone(),
        field,
    }
}
