//! Runs a match over HTTP: tick timing, the agent API, logs and the
//! dashboard's feed. The rules of the game live in `sim`.

mod api;
mod clock;
mod log;

pub use api::router;
pub use clock::{Match, Options};
pub use log::{replay, team_log, Log};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Who may connect. Every token is secret.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Access {
    pub admin_token: String,
    pub spectator_token: String,
    /// Team id to token.
    pub teams: BTreeMap<String, String>,
    /// Team id to the name on the big screen. Ids are shown where it's missing.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
}

impl Access {
    /// Predictable tokens, for trying things out on one machine.
    pub fn for_practice(teams: usize) -> Access {
        let team = |i| (format!("team_{i:02}"), format!("practice-{i:02}"));
        Access {
            admin_token: "practice-admin".into(),
            spectator_token: "practice-spectator".into(),
            teams: (1..=teams).map(team).collect(),
            names: BTreeMap::new(),
        }
    }
}
