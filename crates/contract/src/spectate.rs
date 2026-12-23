//! The dashboard's feed. It shows the whole galaxy, so agents must never
//! get it. Ids match the ones agents see.

use crate::{FleetKind, HazardName, MatchState, Milli};
use serde::Serialize;

/// Sent once: everything that never changes during a match.
#[derive(Clone, Debug, Serialize)]
pub struct SpectateMap {
    pub api_version: &'static str,
    pub total_ticks: u32,
    pub tick_seconds: Milli,
    pub delay_ticks: u32,
    pub core_radius: u32,
    pub systems: Vec<SpectateSystem>,
    pub lanes: Vec<SpectateLane>,
    pub hazards: Vec<SpectateHazard>,
    pub planets: Vec<SpectatePlanetSite>,
    pub civs: Vec<SpectateCivInfo>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateSystem {
    pub id: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateLane {
    pub a: String,
    pub b: String,
    pub ticks: u32,
    pub nebula: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateHazard {
    pub kind: HazardName,
    pub x: i32,
    pub y: i32,
    pub radius: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectatePlanetSite {
    pub id: String,
    pub system: String,
    #[serde(rename = "yield")]
    pub yields: i64,
    pub homeworld_of: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateCivInfo {
    pub id: String,
    #[serde(rename = "type")]
    pub civ_type: String,
}

/// Sent every tick: how things stand after `tick` was worked out. Tick 0 is
/// the starting position.
#[derive(Clone, Debug, Serialize)]
pub struct SpectateTick {
    pub tick: u32,
    pub state: MatchState,
    pub result: Option<SpectateResult>,
    /// In rank order.
    pub civs: Vec<SpectateCiv>,
    pub planets: Vec<SpectatePlanet>,
    pub fleets: Vec<SpectateFleet>,
    pub events: Vec<SpectateEvent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateResult {
    pub winner: Option<String>,
    /// "full_control", "last_standing" or "clock".
    pub reason: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateCiv {
    pub id: String,
    pub rank: usize,
    pub civ_score: Milli,
    /// Percent of the galaxy's total yield.
    pub galaxy_share: Milli,
    pub planets_owned: usize,
    pub credits: Milli,
    pub income_per_tick: Milli,
    pub stability: i64,
    /// "active", "strikeback" or "fallen".
    pub status: crate::CivStatus,
    pub strikeback_ends_tick: Option<u32>,
    /// Who holds this civ's homeworld: a civ's id, or null if it is free.
    pub homeworld_owner: Option<String>,
    pub fallen_tick: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectatePlanet {
    pub id: String,
    /// A civ's id, "rebels", or null.
    pub owner: Option<String>,
    pub population: i64,
    pub garrison: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateFleet {
    /// Only unique within one civ.
    pub id: String,
    pub owner: String,
    pub kind: FleetKind,
    pub strength: i64,
    /// Null while travelling, when the four fields below are set instead.
    pub system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// It was still in `from` at the end of this tick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub departed_tick: Option<u32>,
    /// It is in `to` at the end of this tick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrives_tick: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateEvent {
    pub tick: u32,
    pub system: String,
    #[serde(flatten)]
    pub what: SpectateEventKind,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpectateEventKind {
    /// `captured` is true if the planet changed hands.
    Battle {
        planet: String,
        sides: Vec<SpectateSide>,
        winner: Option<String>,
        captured: bool,
    },
    HomeworldCaptured {
        civ: String,
        by: Option<String>,
    },
    HomeworldRetaken {
        civ: String,
    },
    CivFallen {
        civ: String,
    },
    CivilWar {
        civ: String,
        planets: Vec<String>,
    },
    RetaliationBroadcast {
        civ: String,
        planet: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct SpectateSide {
    /// A civ's id, "rebels", or null.
    pub owner: Option<String>,
    pub before: i64,
    pub after: i64,
}
