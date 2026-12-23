//! Everything that crosses the agent API: orders, error codes and the state
//! an agent receives.

mod milli;
mod order;
mod spectate;
mod view;

pub use milli::Milli;
pub use order::*;
pub use spectate::*;
pub use view::*;

pub const API_VERSION: &str = "1.0";
