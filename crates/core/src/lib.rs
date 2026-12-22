//! The core: all game truth and every simulation, with no game engine in it.

// `golden.rs` is also part of two test targets, where the core has this name.
#[cfg(test)]
extern crate self as palimpsest_core;

pub mod determinism;
pub mod generators;
#[cfg(test)]
mod golden;
mod noise;
pub mod path_id;
pub mod region;
