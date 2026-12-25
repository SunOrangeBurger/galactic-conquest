//! Fog of war: what each civ knows, and the view its agent receives.

use crate::game::{Civ, Game, Owner, Sighting};
use crate::math::MILLI;
use contract::*;
use std::collections::BTreeSet;

impl Game {
    /// Systems the civ sees right now.
    fn live_systems(&self, civ: usize) -> BTreeSet<usize> {
        let me = &self.civs[civ];
        let invest = &self.rules.invest;
        let range = [invest.scout_range_1, invest.scout_range_2]
            .iter()
            .filter(|&&cost| me.invested.tech >= cost)
            .count();
        let mut live: BTreeSet<usize> =
            self.owned(civ).map(|p| self.map.planets[p].system).collect();
        for fleet in me.fleets.values().filter(|f| f.transit.is_none()) {
            if fleet.kind == FleetKind::Scout {
                let mut seen = BTreeSet::from([fleet.system]);
                for _ in 0..range {
                    let next: Vec<usize> =
                        seen.iter().flat_map(|&s| self.map.neighbours(s)).map(|n| n.0).collect();
                    seen.extend(next);
                }
                live.extend(seen);
            } else if self.rules.sight.war_fleets_see {
                live.insert(fleet.system);
            }
        }
        live
    }

    /// Every system the civ knows to exist.
    pub(crate) fn known_systems(&self, civ: usize) -> BTreeSet<usize> {
        let me = &self.civs[civ];
        let mut known: BTreeSet<usize> = me.reached.union(&me.charted).copied().collect();
        known.extend(me.reached.iter().flat_map(|&s| self.map.neighbours(s)).map(|n| n.0));
        known.extend(me.fleet_sightings.keys());
        known
    }

    pub(crate) fn sight_planet(&mut self, civ: usize, planet: usize) {
        let sighting = Sighting {
            tick: self.tick,
            owner: self.planets[planet].owner,
            population: self.planets[planet].population,
            garrison: self.garrison(planet),
            fortress: self.fortress(planet),
        };
        self.civs[civ].sightings.insert(planet, sighting);
    }

    /// Updates what a civ remembers with everything it sees now. Planets in
    /// its home system stay unknown until surveyed or owned.
    pub(crate) fn look(&mut self, civ: usize) {
        let home = self.home_system(civ);
        for system in self.live_systems(civ) {
            for planet in self.map.systems[system].planets.clone() {
                let known = self.civs[civ].sightings.contains_key(&planet)
                    || self.planets[planet].owner == Owner::Civ(civ);
                if known || system != home {
                    self.sight_planet(civ, planet);
                }
            }
            let mut rivals = vec![];
            for (owner, rival) in self.civs.iter().enumerate().filter(|(o, _)| *o != civ) {
                for fleet in rival.fleets.values() {
                    if fleet.system == system && fleet.transit.is_none() {
                        rivals.push((owner, fleet.kind, fleet.strength));
                    }
                }
            }
            self.civs[civ].fleet_sightings.insert(system, (self.tick, rivals));
        }
        // Losing a planet is never a secret, even with nobody left to see it.
        let mine = Owner::Civ(civ);
        let lost = |(&p, s): (&usize, &Sighting)| {
            (s.owner == mine && self.planets[p].owner != mine).then_some(p)
        };
        for planet in self.civs[civ].sightings.iter().filter_map(lost).collect::<Vec<_>>() {
            self.sight_planet(civ, planet);
        }
    }

    pub(crate) fn owner_name(&self, owner: Owner) -> Option<String> {
        match owner {
            Owner::Free => None,
            Owner::Rebels => Some("rebels".into()),
            Owner::Civ(c) => Some(self.civs[c].name.clone()),
        }
    }

    /// Everything one agent is told about the open tick.
    pub fn view(&self, civ: usize) -> StateView {
        let me = &self.civs[civ];
        let old = |tick: u32| Some(tick).filter(|&t| t != self.tick);
        StateView {
            api_version: API_VERSION,
            tick: self.tick,
            match_info: MatchView {
                state: match self.ended {
                    None => MatchState::Running,
                    Some(_) => MatchState::Finished,
                },
                ticks_total: self.rules.clock.ticks,
                systems_total: self.map.systems.len(),
                planets_total: self.map.planets.len(),
                civs_alive: self.alive().count(),
            },
            you: self.civ_view(civ),
            planets: self.planet_views(civ),
            systems: self.system_views(civ),
            fleets: me.fleets.iter().map(|(&id, _)| self.fleet_view(me, id)).collect(),
            rival_fleets: me
                .fleet_sightings
                .iter()
                .flat_map(|(&s, (tick, fleets))| fleets.iter().map(move |f| (s, *tick, f)))
                .map(|(system, tick, &(owner, kind, strength))| RivalFleetView {
                    owner: self.civs[owner].name.clone(),
                    kind,
                    strength: strength / MILLI,
                    system: system_id(system),
                    seen_tick: old(tick),
                })
                .collect(),
            news: self.recent_news(),
            last_orders: me.last_orders.clone(),
        }
    }

    fn civ_view(&self, civ: usize) -> CivView {
        let me = &self.civs[civ];
        CivView {
            id: me.name.clone(),
            civ_type: self.rules.civ_types[me.civ_type].name.clone(),
            status: self.status(civ),
            homeworld: planet_id(me.home),
            home_system: system_id(self.home_system(civ)),
            broadcast_used: me.broadcast_used,
            strikeback_ends_tick: me.strikeback_ends,
            credits: Milli(me.credits),
            income_per_tick: Milli(self.income(civ)),
            civ_score: Milli(me.score),
            stability: me.stability,
            planets_owned: self.owned(civ).count(),
            planets_supported: self.planets_supported(civ),
            invested: Invested {
                military: me.invested.military,
                economy: me.invested.economy,
                population: me.invested.population,
                tech: me.invested.tech,
            },
        }
    }

    fn planet_views(&self, civ: usize) -> Vec<PlanetView> {
        let sightings = &self.civs[civ].sightings;
        let home = &self.map.systems[self.home_system(civ)].planets;
        let known: BTreeSet<usize> = sightings.keys().chain(home).copied().collect();
        known
            .into_iter()
            .map(|p| {
                let site = &self.map.planets[p];
                let (id, system) = (planet_id(p), system_id(site.system));
                match sightings.get(&p) {
                    None => PlanetView::Unsurveyed { id, system, surveyed: false },
                    Some(seen) => PlanetView::Surveyed {
                        id,
                        system,
                        surveyed: true,
                        owner: self.owner_name(seen.owner),
                        yields: site.yields,
                        population: seen.population / MILLI,
                        population_limit: (self.planets[p].owner == Owner::Civ(civ))
                            .then(|| self.population_limit(p) / MILLI),
                        garrison: seen.garrison / MILLI,
                        fortress: Some(seen.fortress / MILLI).filter(|&f| f > 0),
                        seen_tick: Some(seen.tick).filter(|&t| t != self.tick),
                    },
                }
            })
            .collect()
    }

    fn system_views(&self, civ: usize) -> Vec<SystemView> {
        let me = &self.civs[civ];
        let odds = Milli(self.mission_odds(civ));
        let lane_ticks = self.lane_ticks(civ);
        let lane_view = |(to, lane): (usize, usize)| {
            let lane = &self.map.lanes[lane];
            let ticks = lane_ticks(lane.ticks);
            let charted = me.charted.contains(&to);
            LaneView {
                to: system_id(to),
                ticks: charted.then_some(ticks),
                ticks_estimate: (!charted).then(|| [(ticks - 1).max(1), ticks + 1]),
                nebula: charted.then_some(lane.nebula),
                mission_success: (!charted).then_some(odds),
            }
        };
        self.known_systems(civ)
            .into_iter()
            .map(|s| {
                let charted = me.charted.contains(&s);
                let seen = me.fleet_sightings.get(&s).map(|f| f.0);
                SystemView {
                    id: system_id(s),
                    view: match seen {
                        Some(tick) if tick == self.tick => SystemKnowledge::Live,
                        Some(_) => SystemKnowledge::Remembered,
                        None => SystemKnowledge::Unknown,
                    },
                    charted,
                    seen_tick: seen.filter(|&t| t != self.tick),
                    // From a system it has reached, a civ sees every lane.
                    // Otherwise it only knows lanes on its charts.
                    lanes: self
                        .map
                        .neighbours(s)
                        .filter(|(to, _)| {
                            me.reached.contains(&s) || charted && me.charted.contains(to)
                        })
                        .map(lane_view)
                        .collect(),
                }
            })
            .collect()
    }

    fn fleet_view(&self, me: &Civ, id: u32) -> FleetView {
        let fleet = &me.fleets[&id];
        FleetView {
            id: fleet_id(id),
            kind: fleet.kind,
            strength: (fleet.kind == FleetKind::War).then_some(fleet.strength / MILLI),
            system: fleet.transit.is_none().then(|| system_id(fleet.system)),
            in_transit: fleet
                .transit
                .as_ref()
                .map(|t| InTransit { to: system_id(t.to), arrives_tick: self.tick + t.ticks_left }),
            destination: fleet.destination.map(system_id),
        }
    }

    /// News stays in the state for a whole strikeback period, so an agent
    /// that reconnects still hears it.
    fn recent_news(&self) -> Vec<News> {
        let from = self.tick.saturating_sub(self.rules.home.strikeback_ticks);
        self.news
            .iter()
            .filter(|n| n.tick >= from)
            .map(|n| {
                let home = self.civs[n.civ].home;
                let located = n.kind == NewsType::RetaliationBroadcast;
                News {
                    tick: n.tick,
                    kind: n.kind,
                    civ: self.civs[n.civ].name.clone(),
                    by: n.by.map(|attacker| self.civs[attacker].name.clone()),
                    planet: located.then(|| planet_id(home)),
                    system: located.then(|| system_id(self.map.planets[home].system)),
                }
            })
            .collect()
    }
}
