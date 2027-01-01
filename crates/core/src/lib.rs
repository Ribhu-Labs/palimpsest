//! The core: all game truth and every simulation, with no game engine in it.
//!
//! The entry point for a game is [`command::Core`]: load a setting with
//! [`Setting::load`](setting::Setting::load), start the game with
//! [`Core::new_game`](command::Core::new_game) and drive it with
//! [`Core::command`](command::Core::command) and [`Core::step`](command::Core::step).
//! [`Core::save`](command::Core::save) gives its save, and
//! [`Core::load`](command::Core::load) the game of a save.

pub mod celestial;
pub mod clock;
mod combat;
pub mod command;
pub mod determinism;
pub mod environment;
pub mod fact;
pub mod flight;
pub mod frame;
pub mod galaxy_map;
pub mod generators;
pub mod jump;
mod kinds;
pub mod life;
mod live;
pub mod lookup;
pub mod market;
pub mod narrator;
mod noise;
pub mod pack;
pub mod path_id;
pub mod record;
pub mod region;
pub mod save;
mod schedule;
pub mod setting;
pub mod ship;
pub mod sky;
pub mod system;
pub mod transport;
pub mod trip;
pub mod wildlife;
