//! Step 1 of a tick: deciding which of a civ's orders can go ahead.
//!
//! This depends only on the civ's own position at the start of the tick, so
//! the server can answer an agent straight away.

use crate::game::{Fleet, Game, Investments, Owner};
use crate::math::MILLI;
use contract::{FleetKind, Order, OrderError, OrderStatus, ParsedOrder, Track, Unit, Verdict};
use std::collections::{BTreeMap, BTreeSet};

/// The accepted orders of one civ, and what they cost in milli.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub cost: i64,
    pub invest: Investments,
    pub builds: Vec<(usize, Unit, i64)>,
    /// Fleet to system.
    pub moves: BTreeMap<u32, usize>,
    pub missions: BTreeMap<u32, usize>,
    /// Fleet to planet.
    pub surveys: BTreeMap<u32, usize>,
    pub colonies: BTreeMap<u32, usize>,
    pub attacks: BTreeMap<u32, usize>,
    pub broadcast: bool,
    /// Every fleet with an accepted order.
    pub busy: BTreeSet<u32>,
}

impl Game {
    pub fn check(&self, civ: usize, orders: &[ParsedOrder]) -> (Vec<OrderStatus>, Plan) {
        let mut plan = Plan::default();
        let statuses = orders
            .iter()
            .enumerate()
            .map(|(index, order)| {
                let verdict = match order {
                    _ if index >= self.rules.clock.max_orders => Err(OrderError::TooManyActions),
                    Ok(order) => self.accept(civ, order, &mut plan),
                    Err(code) => Err(*code),
                };
                OrderStatus {
                    index,
                    status: if verdict.is_ok() { Verdict::Accepted } else { Verdict::Rejected },
                    code: verdict.err(),
                }
            })
            .collect();
        (statuses, plan)
    }

    fn accept(&self, civ: usize, order: &Order, plan: &mut Plan) -> Result<(), OrderError> {
        use OrderError::*;
        let costs = &self.rules.costs;
        let me = &self.civs[civ];
        let credits_left = me.credits - plan.cost;
        let afford = |credits: i64| match credits.checked_mul(MILLI) {
            Some(cost) if cost <= credits_left => Ok(cost),
            _ => Err(InsufficientCredits),
        };

        match *order {
            Order::Invest { track, amount } => {
                plan.cost += afford(amount)?;
                *match track {
                    Track::Military => &mut plan.invest.military,
                    Track::Economy => &mut plan.invest.economy,
                    Track::Population => &mut plan.invest.population,
                    Track::Tech => &mut plan.invest.tech,
                } += amount;
            }
            Order::Build { planet, unit, quantity } => {
                self.visible_planet(civ, planet)?;
                if self.planets[planet].owner != Owner::Civ(civ) {
                    return Err(NotOwner);
                }
                let price = match unit {
                    Unit::Warship => costs.warship,
                    Unit::Scout => costs.scout,
                };
                plan.cost += afford(price.saturating_mul(quantity))?;
                plan.builds.push((planet, unit, quantity));
            }
            Order::Move { fleet, system } => {
                let ship = self.available(civ, fleet, None, plan)?;
                self.visible_system(civ, system)?;
                if !me.charted.contains(&system) {
                    return Err(NotCharted);
                }
                if ship.system == system {
                    return Err(InvalidTarget);
                }
                self.next_stop(civ, ship.system, system).ok_or(NoRoute)?;
                plan.moves.insert(fleet, system);
                plan.busy.insert(fleet);
            }
            Order::LaunchMission { fleet, system } => {
                let ship = self.available(civ, fleet, None, plan)?;
                self.visible_system(civ, system)?;
                if me.charted.contains(&system) {
                    return Err(AlreadyCharted);
                }
                if !self.map.neighbours(ship.system).any(|(s, _)| s == system) {
                    return Err(NoRoute);
                }
                let home = &self.map.systems[self.home_system(civ)];
                if !home.planets.iter().all(|p| me.sightings.contains_key(p)) {
                    return Err(HomeNotSurveyed);
                }
                plan.cost += afford(costs.mission)?;
                plan.missions.insert(fleet, system);
                plan.busy.insert(fleet);
            }
            Order::Survey { fleet, planet } => {
                let ship = self.available(civ, fleet, Some(FleetKind::Scout), plan)?;
                self.visible_planet(civ, planet)?;
                let system = self.map.planets[planet].system;
                if system != self.home_system(civ) || ship.system != system {
                    return Err(InvalidTarget);
                }
                plan.surveys.insert(fleet, planet);
                plan.busy.insert(fleet);
            }
            Order::Colonize { fleet, planet } => {
                self.war_target(civ, fleet, planet, plan)?;
                if self.planets[planet].owner != Owner::Free {
                    return Err(InvalidTarget);
                }
                // Several fleets can back one claim, which is paid for once.
                if !plan.colonies.values().any(|&p| p == planet) {
                    plan.cost += afford(costs.colonize)?;
                }
                plan.colonies.insert(fleet, planet);
                plan.busy.insert(fleet);
            }
            Order::Attack { fleet, planet } => {
                self.war_target(civ, fleet, planet, plan)?;
                if [Owner::Free, Owner::Civ(civ)].contains(&self.planets[planet].owner) {
                    return Err(InvalidTarget);
                }
                plan.attacks.insert(fleet, planet);
                plan.busy.insert(fleet);
            }
            Order::Broadcast => {
                if me.broadcast_used || plan.broadcast {
                    return Err(AlreadyUsed);
                }
                if me.invested.tech < self.rules.invest.broadcast {
                    return Err(BroadcastLocked);
                }
                if me.strikeback_ends.is_none() {
                    return Err(NotInStrikeback);
                }
                plan.broadcast = true;
            }
        }
        Ok(())
    }

    /// A fleet that is not travelling and has no other order this tick.
    fn available(
        &self,
        civ: usize,
        fleet: u32,
        kind: Option<FleetKind>,
        plan: &Plan,
    ) -> Result<&Fleet, OrderError> {
        let ship = self.civs[civ].fleets.get(&fleet).ok_or(OrderError::FleetUnavailable)?;
        if plan.busy.contains(&fleet) {
            return Err(OrderError::ConflictingOrders);
        }
        if ship.transit.is_some() || kind.is_some_and(|k| k != ship.kind) {
            return Err(OrderError::FleetUnavailable);
        }
        Ok(ship)
    }

    /// Checks a war fleet and a surveyed planet in the same system.
    fn war_target(
        &self,
        civ: usize,
        fleet: u32,
        planet: usize,
        plan: &Plan,
    ) -> Result<(), OrderError> {
        let ship = self.available(civ, fleet, Some(FleetKind::War), plan)?;
        self.visible_planet(civ, planet)?;
        if !self.civs[civ].sightings.contains_key(&planet) {
            return Err(OrderError::NotSurveyed);
        }
        if ship.system != self.map.planets[planet].system {
            return Err(OrderError::InvalidTarget);
        }
        Ok(())
    }

    /// The answer MUST be the same for a hidden planet and a missing one.
    fn visible_planet(&self, civ: usize, planet: usize) -> Result<(), OrderError> {
        let home = &self.map.systems[self.home_system(civ)].planets;
        match self.civs[civ].sightings.contains_key(&planet) || home.contains(&planet) {
            true => Ok(()),
            false => Err(OrderError::NotVisible),
        }
    }

    fn visible_system(&self, civ: usize, system: usize) -> Result<(), OrderError> {
        match self.known_systems(civ).contains(&system) {
            true => Ok(()),
            false => Err(OrderError::NotVisible),
        }
    }

    /// The next system on the fastest charted route.
    pub(crate) fn next_stop(&self, civ: usize, from: usize, to: usize) -> Option<usize> {
        let charted = &self.civs[civ].charted;
        let routes =
            self.map.routes_from(from, |s| charted.contains(&s), |t| self.lane_ticks(civ, t));
        crate::map::Map::path(&routes, from, to)?.first().copied()
    }
}
