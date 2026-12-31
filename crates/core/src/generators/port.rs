//! The generator `port`: for each port slot of a body, the regions in which the port of that
//! slot is looked for. The decisions behind it are in
//! `docs/adr/0021-transport-network-and-fast-travel.md`.

use super::{Content, GenerateError, Generator, Params, slot_rng};
use crate::{
    determinism::{ContentHasher, Rng},
    lookup::MOST_REGIONS,
    path_id::PathId,
    region::Region,
};

pub(super) const PORT: &str = "port";

/// The most port slots that a body has.
pub const MOST_PORTS: u32 = 31;
/// How many regions a slot draws.
const CANDIDATES: u32 = 32;
// So the ports of a body are never looked for in more regions than one query reads.
const _: () = assert!((MOST_PORTS * CANDIDATES) as u64 <= MOST_REGIONS);

#[derive(Clone, Debug, PartialEq)]
pub struct PortParams {
    /// How many port slots a body has, `port-1` and up, at most [`MOST_PORTS`].
    pub ports: u32,
}

impl Default for PortParams {
    fn default() -> Self {
        Self { ports: 4 }
    }
}

/// What `port` makes of one slot.
#[derive(Clone, Debug, PartialEq)]
pub struct PortSlot {
    /// The ID of the body plus the slot.
    pub id: PathId,
    /// The candidate regions of the body, the first tried first. A region can be drawn twice.
    pub regions: Vec<Region>,
}

impl PortSlot {
    pub(super) fn write(&self, hasher: &mut ContentHasher) {
        hasher.str(self.id.as_str());
        hasher.len(self.regions.len());
        for region in &self.regions {
            hasher.str(&region.slot());
        }
    }
}

pub(super) struct PortGenerator;

impl Generator for PortGenerator {
    fn name(&self) -> &'static str {
        PORT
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
        let Params::Port { body, params } = params else {
            return Err(GenerateError::wrong_params(PORT, params));
        };
        if params.ports > MOST_PORTS {
            return Err(GenerateError(format!(
                "a body has at most {MOST_PORTS} port slots, not {}",
                params.ports
            )));
        }
        let grid = u64::from(body.region_grid.get());
        let region = |rng: &mut Rng| Region {
            face: rng.below(6) as u8,
            i: rng.below(grid) as u32,
            j: rng.below(grid) as u32,
        };
        let slot = |k| {
            let slot = format!("port-{k}");
            let mut rng = slot_rng(world_seed, parent, PORT, &slot);
            Ok(PortSlot {
                id: parent.child(&slot)?,
                regions: (0..CANDIDATES).map(|_| region(&mut rng)).collect(),
            })
        };
        let slots: Result<_, GenerateError> = (1..=params.ports).map(slot).collect();
        Ok(Content::Port(slots?))
    }
}
