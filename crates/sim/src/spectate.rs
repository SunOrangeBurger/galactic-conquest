//! The whole galaxy without fog, for the audience.

use crate::game::{BattleSide, Ending, Event, Game, Owner};
use crate::map::HazardKind;
use crate::math::{mul_div, MILLI};
use contract::*;
use serde_json::{json, Value};

impl Game {
    pub fn spectate_map(&self) -> SpectateMap {
        let map = &self.map;
        SpectateMap {
            api_version: API_VERSION,
            total_ticks: self.rules.clock.ticks,
            tick_seconds: Milli(self.rules.clock.tick_ms as i64),
            delay_ticks: self.rules.clock.audience_delay_ticks,
            core_radius: map.core_radius,
            systems: map
                .systems
                .iter()
                .enumerate()
                .map(|(i, s)| SpectateSystem { id: system_id(i), x: s.position.x, y: s.position.y })
                .collect(),
            lanes: map
                .lanes
                .iter()
                .map(|l| SpectateLane {
                    a: system_id(l.a),
                    b: system_id(l.b),
                    ticks: l.ticks,
                    nebula: l.nebula,
                })
                .collect(),
            hazards: map
                .hazards
                .iter()
                .map(|h| SpectateHazard {
                    kind: match h.kind {
                        HazardKind::Void => HazardName::Void,
                        HazardKind::Nebula => HazardName::Nebula,
                    },
                    x: h.center.x,
                    y: h.center.y,
                    radius: h.radius,
                })
                .collect(),
            planets: map
                .planets
                .iter()
                .enumerate()
                .map(|(i, p)| SpectatePlanetSite {
                    id: planet_id(i),
                    system: system_id(p.system),
                    yields: p.yields,
                    homeworld_of: map.homes.iter().position(|&h| h == i).map(|c| self.name(c)),
                })
                .collect(),
            civs: self
                .civs
                .iter()
                .map(|c| SpectateCivInfo {
                    id: c.name.clone(),
                    civ_type: self.rules.civ_types[c.civ_type].name.clone(),
                })
                .collect(),
        }
    }

    /// How things stand after the last tick, whose events are given.
    pub fn spectate_tick(&self, events: &[Event]) -> SpectateTick {
        let tick = self.tick - 1;
        let all: i64 = self.map.planets.iter().map(|p| p.yields).sum();
        let standings = self.standings();
        SpectateTick {
            tick,
            state: if self.ended.is_some() { MatchState::Finished } else { MatchState::Running },
            result: self.ended.map(|ending| SpectateResult {
                winner: Some(&standings[0]).filter(|s| s.fallen.is_none()).map(|s| s.name.clone()),
                reason: match ending {
                    Ending::FullControl => "full_control",
                    Ending::LastStanding => "last_standing",
                    Ending::Clock => "clock",
                },
            }),
            civs: standings
                .iter()
                .map(|s| {
                    let civ = &self.civs[s.civ];
                    SpectateCiv {
                        id: civ.name.clone(),
                        rank: s.rank,
                        civ_score: Milli(s.score),
                        galaxy_share: Milli(mul_div(100 * MILLI, s.territory, all)),
                        planets_owned: s.planets,
                        credits: Milli(civ.credits),
                        income_per_tick: Milli(self.income(s.civ)),
                        stability: civ.stability,
                        status: self.status(s.civ),
                        strikeback_ends_tick: civ.strikeback_ends,
                        homeworld_owner: self.owner_name(self.planets[civ.home].owner),
                        fallen_tick: civ.fallen,
                    }
                })
                .collect(),
            planets: (0..self.planets.len())
                .map(|p| SpectatePlanet {
                    id: planet_id(p),
                    owner: self.owner_name(self.planets[p].owner),
                    population: self.planets[p].population / MILLI,
                    garrison: self.garrison(p) / MILLI,
                })
                .collect(),
            fleets: self.spectate_fleets(tick),
            events: events.iter().filter_map(|e| self.spectate_event(tick, e)).collect(),
        }
    }

    /// The report a civ can ask for on the tick that was just worked out.
    pub fn report(&self, civ: usize, events: &[Event]) -> Value {
        let mine = events.iter().filter_map(|e| self.report_event(civ, e));
        json!({
            "tick": self.tick - 1,
            "orders": self.civs[civ].last_orders,
            "events": mine.collect::<Vec<_>>(),
        })
    }

    /// What a civ is told about something that happened, or None if it wasn't
    /// involved. News is in the state already.
    pub fn report_event(&self, civ: usize, event: &Event) -> Option<Value> {
        if !event.involves(civ) {
            return None;
        }
        let planets = |p: &[usize]| p.iter().map(|&p| planet_id(p)).collect::<Vec<_>>();
        Some(match event {
            Event::Battle { planet, sides, winner, captured } => json!({
                "type": "battle",
                "planet": planet_id(*planet),
                "sides": self.sides(sides),
                "winner": winner.and_then(|w| self.owner_name(w)),
                "captured": captured,
            }),
            Event::Colonized { planet, .. } => {
                json!({"type": "colonized", "planet": planet_id(*planet)})
            }
            Event::Surveyed { planet, .. } => {
                json!({"type": "surveyed", "planet": planet_id(*planet)})
            }
            Event::MissionSucceeded { fleet, system, .. } => json!({
                "type": "mission_succeeded",
                "fleet": fleet_id(*fleet),
                "system": system_id(*system),
            }),
            Event::MissionFailed { fleet, system, .. } => json!({
                "type": "mission_failed",
                "fleet": fleet_id(*fleet),
                "system": system_id(*system),
            }),
            Event::Rebelled { planets: lost, .. } => {
                json!({"type": "civil_war", "planets": planets(lost)})
            }
            Event::News { .. } => return None,
        })
    }

    fn sides(&self, sides: &[BattleSide]) -> Vec<SpectateSide> {
        let side = |s: &BattleSide| SpectateSide {
            owner: self.owner_name(s.owner),
            before: s.before / MILLI,
            after: s.after / MILLI,
        };
        sides.iter().map(side).collect()
    }

    fn name(&self, civ: usize) -> String {
        self.civs[civ].name.clone()
    }

    fn spectate_fleets(&self, tick: u32) -> Vec<SpectateFleet> {
        let mut fleets = vec![];
        for civ in &self.civs {
            for (&id, fleet) in &civ.fleets {
                let transit = fleet.transit.as_ref();
                fleets.push(SpectateFleet {
                    id: fleet_id(id),
                    owner: civ.name.clone(),
                    kind: fleet.kind,
                    strength: fleet.strength / MILLI,
                    system: transit.is_none().then(|| system_id(fleet.system)),
                    from: transit.map(|_| system_id(fleet.system)),
                    to: transit.map(|t| system_id(t.to)),
                    departed_tick: transit.map(|t| t.departed - 1),
                    arrives_tick: transit.map(|t| tick + t.ticks_left),
                });
            }
        }
        // The ones on the move first, since those are what the map animates.
        fleets.sort_by_key(|f| f.system.is_some());
        fleets
    }

    fn spectate_event(&self, tick: u32, event: &Event) -> Option<SpectateEvent> {
        let (planet, what) = match event {
            Event::Battle { planet, sides, winner, captured } => (
                *planet,
                SpectateEventKind::Battle {
                    planet: planet_id(*planet),
                    sides: self.sides(sides),
                    winner: winner.and_then(|w| self.owner_name(w)),
                    captured: *captured,
                },
            ),
            Event::Rebelled { civ, planets } => (
                self.civs[*civ].home,
                SpectateEventKind::CivilWar {
                    civ: self.name(*civ),
                    planets: planets.iter().map(|&p| planet_id(p)).collect(),
                },
            ),
            Event::News { kind, civ } => {
                let home = self.civs[*civ].home;
                let civ = self.name(*civ);
                let what = match kind {
                    NewsType::HomeworldCaptured => SpectateEventKind::HomeworldCaptured {
                        civ,
                        by: Some(self.planets[home].owner)
                            .filter(|&o| o != Owner::Free)
                            .and_then(|o| self.owner_name(o)),
                    },
                    NewsType::HomeworldRetaken => SpectateEventKind::HomeworldRetaken { civ },
                    NewsType::CivFallen => SpectateEventKind::CivFallen { civ },
                    NewsType::RetaliationBroadcast => {
                        SpectateEventKind::RetaliationBroadcast { civ, planet: planet_id(home) }
                    }
                    // Told by `Rebelled`, which lists the planets.
                    NewsType::CivilWar => return None,
                };
                (home, what)
            }
            _ => return None,
        };
        let system = system_id(self.map.planets[planet].system);
        Some(SpectateEvent { tick, system, what })
    }
}
