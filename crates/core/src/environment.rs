//! The environment of a body: what life systems are driven by
//! (`docs/adr/0022-life-wildlife-and-combat.md`).

/// What a body is like at its surface, for life. A pack gives it in the `environment` table of
/// a `body` record, or the generator `system` to a body that it makes, and
/// [`Core::environment`](crate::command::Core::environment) gives it back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    /// In pascals.
    pub pressure: f64,
    /// The share of the gas at the surface that is oxygen, by volume, from 0 to 1.
    pub oxygen: f64,
    /// The mean at the surface, in kelvin.
    pub temperature: f64,
    /// The dose rate at the surface, in sieverts per hour.
    pub radiation: f64,
    /// From 0, not toxic, to 1, the most. It has no unit.
    pub toxicity: f64,
}
