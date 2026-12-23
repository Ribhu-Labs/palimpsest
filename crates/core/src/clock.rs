//! Game time. The core has no other clock (AGENTS.md, rule 4).

/// A count of time units, from the start of the game or between two times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct GameTime(pub u64);

impl GameTime {
    pub const SECOND: Self = Self(60);
    /// A standard day, whatever the body.
    pub const DAY: Self = Self(86_400 * Self::SECOND.0);
}
