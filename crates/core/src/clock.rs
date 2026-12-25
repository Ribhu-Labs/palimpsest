//! Game time. The core has no other clock (AGENTS.md, rule 4).

use serde::{Deserialize, Serialize};

/// A count of time units, from the start of the game or between two times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GameTime(pub u64);

impl GameTime {
    pub const SECOND: Self = Self(60);
    /// A game hour. A macro tick runs at every whole one.
    pub const HOUR: Self = Self(3_600 * Self::SECOND.0);
    /// A standard day, whatever the body.
    pub const DAY: Self = Self(86_400 * Self::SECOND.0);
}
