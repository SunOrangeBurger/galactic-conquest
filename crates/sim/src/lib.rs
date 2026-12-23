//! The game itself. Knows nothing about clocks, networks or floating point:
//! the same rules, seed and orders give the same match on every machine.

pub mod combat;
pub mod game;
mod geometry;
pub mod integer;
mod knowledge;
pub mod map;
pub mod math;
mod orders;
pub mod rules;
mod spectate;
mod tick;
