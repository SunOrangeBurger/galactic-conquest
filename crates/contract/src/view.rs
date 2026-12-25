//! What an agent receives each tick.

use crate::{Milli, OrderError};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct StateView {
    pub api_version: &'static str,
    pub tick: u32,
    #[serde(rename = "match")]
    pub match_info: MatchView,
    pub you: CivView,
    pub planets: Vec<PlanetView>,
    pub systems: Vec<SystemView>,
    pub fleets: Vec<FleetView>,
    pub rival_fleets: Vec<RivalFleetView>,
    pub news: Vec<News>,
    pub last_orders: Vec<OrderStatus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchState {
    Waiting,
    Running,
    Paused,
    Finished,
}

#[derive(Clone, Debug, Serialize)]
pub struct MatchView {
    pub state: MatchState,
    pub ticks_total: u32,
    pub systems_total: usize,
    pub planets_total: usize,
    pub civs_alive: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CivStatus {
    Active,
    Strikeback,
    Fallen,
}

#[derive(Clone, Debug, Serialize)]
pub struct CivView {
    pub id: String,
    #[serde(rename = "type")]
    pub civ_type: String,
    pub status: CivStatus,
    pub homeworld: String,
    pub home_system: String,
    pub broadcast_used: bool,
    pub strikeback_ends_tick: Option<u32>,
    pub credits: Milli,
    pub income_per_tick: Milli,
    pub civ_score: Milli,
    pub stability: i64,
    pub planets_owned: usize,
    pub planets_supported: i64,
    pub invested: Invested,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Invested {
    pub military: i64,
    pub economy: i64,
    pub population: i64,
    pub tech: i64,
}

/// `owner` is a civ's id, "rebels", or null for a free planet. Fields the
/// agent doesn't know are left out.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum PlanetView {
    Surveyed {
        id: String,
        system: String,
        surveyed: bool,
        owner: Option<String>,
        #[serde(rename = "yield")]
        yields: i64,
        population: i64,
        /// Only for the agent's own planets.
        #[serde(skip_serializing_if = "Option::is_none")]
        population_limit: Option<i64>,
        garrison: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        fortress: Option<i64>,
        /// Only when the information is out of date.
        #[serde(skip_serializing_if = "Option::is_none")]
        seen_tick: Option<u32>,
    },
    Unsurveyed {
        id: String,
        system: String,
        surveyed: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemKnowledge {
    Live,
    Remembered,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemView {
    pub id: String,
    pub view: SystemKnowledge,
    pub charted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen_tick: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<LaneView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LaneView {
    pub to: String,
    /// Exact, once the far end is charted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<u32>,
    /// Shortest and longest it could take, until then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks_estimate: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nebula: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mission_success: Option<Milli>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FleetKind {
    War,
    Scout,
}

#[derive(Clone, Debug, Serialize)]
pub struct FleetView {
    pub id: String,
    pub kind: FleetKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<i64>,
    /// Null while the fleet is between systems.
    pub system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_transit: Option<InTransit>,
    /// The last stop of a longer move.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InTransit {
    pub to: String,
    /// The first tick the fleet can act there.
    pub arrives_tick: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct RivalFleetView {
    pub owner: String,
    pub kind: FleetKind,
    pub strength: i64,
    pub system: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen_tick: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewsType {
    HomeworldCaptured,
    HomeworldRetaken,
    CivFallen,
    CivilWar,
    RetaliationBroadcast,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct News {
    pub tick: u32,
    #[serde(rename = "type")]
    pub kind: NewsType,
    pub civ: String,
    /// Who captured the homeworld.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Only a retaliation broadcast gives a location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Accepted,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OrderStatus {
    pub index: usize,
    pub status: Verdict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<OrderError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HazardName {
    Void,
    Nebula,
}
