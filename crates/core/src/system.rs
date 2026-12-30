//! Every body of a game through one view, whoever made it, and the queries about the bodies
//! (`docs/adr/0005-core-api-facts-and-state.md`, D12).

use std::num::NonZeroU32;

use toml::Value;

use crate::{
    celestial::{Orbit, Rotation},
    command::Core,
    generators,
    lookup::World,
    path_id::{InvalidPathId, Layer, PathId},
    record::RecordType,
    setting::{Record, Setting},
    sky::{self, InSky, SkyError},
};

/// What the core needs of a body. A field is `None` if the body has no value of use for it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Body {
    pub id: PathId,
    /// The reference radius.
    pub radius: Option<f64>,
    /// Each of the six faces has this many regions along each side.
    pub region_grid: Option<NonZeroU32>,
    /// The gravitational parameter, in m^3/s^2.
    pub gm: Option<f64>,
    pub rotation: Option<Rotation>,
    /// The orbit around the parent, and the `gm` of that.
    pub orbit: Option<(Orbit, f64)>,
    /// The body that this one goes round.
    pub parent: Option<PathId>,
}

/// The parent and the orbit of a body, as [`Body`] has them.
pub(crate) type Course = (Option<PathId>, Option<(Orbit, f64)>);

/// The bodies of one game. Today only packs make one.
#[derive(Clone, Copy)]
pub(crate) struct Bodies<'a>(pub &'a Setting);

impl<'a> Bodies<'a> {
    pub fn get(self, id: &PathId) -> Option<Body> {
        let record = self.0.record(RecordType::Body, id.as_str())?;
        Some(self.authored(id.clone(), record))
    }

    /// What the generators need of a body, if it has regions. This and [`Bodies::gm`] read
    /// no more than that: a live step asks for them several times.
    pub fn shape(self, id: &PathId) -> Option<generators::Body> {
        self.0.body(id.as_str())
    }

    pub fn gm(self, id: &PathId) -> Option<f64> {
        self.0.record(RecordType::Body, id.as_str())?.float("gm")
    }

    /// The rotation of a body, which it may not have. `None` if there is no such body. This,
    /// [`Bodies::orbit`] and [`Bodies::members`] are all that [`sky`] asks for besides the
    /// shape: the client asks for the sky in every frame.
    pub fn rotation(self, id: &PathId) -> Option<Option<Rotation>> {
        let record = self.0.record(RecordType::Body, id.as_str())?;
        Some(self.0.rotation(record))
    }

    /// `None` if there is no such body.
    pub fn orbit(self, id: &PathId) -> Option<Course> {
        let record = self.0.record(RecordType::Body, id.as_str())?;
        Some((parent(record), self.0.orbit(record)))
    }

    /// The bodies directly under the system with this ID, in the order of their IDs.
    pub fn of_system(self, system: &PathId) -> Vec<Body> {
        let own = self.records_of(system);
        own.map(|(id, record)| self.authored(id, record)).collect()
    }

    /// Of each body of [`Bodies::of_system`]: its ID, whether it has a parent, and its radius.
    pub fn members(self, system: &PathId) -> Vec<(PathId, bool, Option<f64>)> {
        let own = self.records_of(system);
        let member = |(id, record): (PathId, &Record)| {
            (id, parent(record).is_some(), record.float("radius"))
        };
        own.map(member).collect()
    }

    fn records_of(self, system: &PathId) -> impl Iterator<Item = (PathId, &'a Record)> {
        let records = self.0.records(RecordType::Body);
        let ids = records.filter_map(|(id, record)| Some((id.parse::<PathId>().ok()?, record)));
        ids.filter(move |(id, _)| system_of(id).as_ref() == Some(system))
    }

    /// The ID of the body at this path, which is one of a pack.
    pub fn id_at(self, path: &str) -> Result<PathId, InvalidPathId> {
        PathId::new(Layer::Auth, path)
    }

    fn authored(self, id: PathId, record: &Record) -> Body {
        Body {
            id,
            radius: record.float("radius"),
            region_grid: record.integer("region_grid").and_then(NonZeroU32::new),
            gm: record.float("gm"),
            rotation: self.0.rotation(record),
            orbit: self.0.orbit(record),
            parent: parent(record),
        }
    }
}

/// The body that this one goes round.
fn parent(record: &Record) -> Option<PathId> {
    record.get("parent").and_then(Value::as_str)?.parse().ok()
}

/// The ID of the system that the body with this ID is in.
pub(crate) fn system_of(body: &PathId) -> Option<PathId> {
    body.as_str().rsplit_once('/')?.0.parse().ok()
}

impl World<'_> {
    pub(crate) fn bodies(&self) -> Bodies<'_> {
        Bodies(self.setting)
    }
}

impl Core {
    /// Every other body of the system as the player sees it now, as [`sky::sky`] gives it.
    pub fn sky(&self) -> Result<Vec<InSky>, SkyError> {
        sky::sky_of(self.world().bodies(), &self.player().position, self.time())
    }

    /// The body with this ID, if the game has it.
    pub fn body(&self, id: &PathId) -> Option<Body> {
        self.world().bodies().get(id)
    }

    /// The bodies of the system with this ID, in the order of their IDs. Empty if the game has
    /// no body there.
    pub fn system(&self, id: &PathId) -> Vec<Body> {
        self.world().bodies().of_system(id)
    }
}
