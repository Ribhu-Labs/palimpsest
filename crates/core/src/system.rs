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

/// The bodies of one game. Today only packs make one.
#[derive(Clone, Copy)]
pub(crate) struct Bodies<'a>(pub &'a Setting);

impl Bodies<'_> {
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

    /// The bodies directly under the system with this ID, in the order of their IDs.
    pub fn of_system(self, system: &PathId) -> Vec<Body> {
        let records = self.0.records(RecordType::Body);
        let ids = records.filter_map(|(id, record)| Some((id.parse::<PathId>().ok()?, record)));
        let own = ids.filter(|(id, _)| system_of(id).as_ref() == Some(system));
        own.map(|(id, record)| self.authored(id, record)).collect()
    }

    /// The ID of the body at this path, which is one of a pack.
    pub fn id_at(self, path: &str) -> Result<PathId, InvalidPathId> {
        PathId::new(Layer::Auth, path)
    }

    fn authored(self, id: PathId, record: &Record) -> Body {
        let parent = record.get("parent").and_then(Value::as_str);
        Body {
            id,
            radius: record.float("radius"),
            region_grid: record.integer("region_grid").and_then(NonZeroU32::new),
            gm: record.float("gm"),
            rotation: self.0.rotation(record),
            orbit: self.0.orbit(record),
            parent: parent.and_then(|parent| parent.parse().ok()),
        }
    }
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
