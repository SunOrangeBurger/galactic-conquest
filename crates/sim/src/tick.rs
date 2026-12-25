//! One tick, worked out in the order the rules give.

use crate::combat;
use crate::game::*;
use crate::map::Map;
use crate::math::{mul_div, permille, MILLI};
use crate::orders::Plan;
use contract::{FleetKind, NewsType, ParsedOrder, Unit};
use std::collections::{BTreeMap, BTreeSet};

pub type Orders = BTreeMap<usize, Vec<ParsedOrder>>;

/// One side of a battle: its fleets with the strength each brings, and
/// whether it also has the planet's garrison and fortress.
struct Side {
    owner: Owner,
    fleets: Vec<(u32, i64)>,
    holds_planet: bool,
}

impl Game {
    pub fn step(&mut self, orders: &Orders) -> Vec<Event> {
        let mut events = vec![];
        if self.ended.is_some() {
            return events;
        }
        let plans = self.take_payment(orders);
        self.depart(&plans);
        self.fight_battles(&plans, &mut events);
        self.travel(&mut events);
        self.survey(&plans, &mut events);
        self.settle_claims(&plans, &mut events);
        self.finish_construction();
        self.check_homeworlds(&mut events);
        self.grow(&plans);
        self.update_stability(&mut events);
        self.send_broadcasts(&plans, &mut events);
        self.score_and_finish(&mut events);
        self.tick += 1;
        for civ in 0..self.civs.len() {
            if self.civs[civ].fallen.is_none() {
                self.look(civ);
            }
        }
        events
    }

    fn announce(&mut self, kind: NewsType, civ: usize, events: &mut Vec<Event>) {
        let by = match (kind, self.planets[self.civs[civ].home].owner) {
            (NewsType::HomeworldCaptured, Owner::Civ(attacker)) => Some(attacker),
            _ => None,
        };
        self.news.push(NewsItem { tick: self.tick, kind, civ, by });
        events.push(Event::News { kind, civ });
    }

    // 1. Check all orders and take payment.
    fn take_payment(&mut self, orders: &Orders) -> BTreeMap<usize, Plan> {
        let mut plans = BTreeMap::new();
        for civ in self.alive().collect::<Vec<_>>() {
            let (statuses, plan) =
                self.check(civ, orders.get(&civ).map_or(&[], |orders| orders.as_slice()));
            let me = &mut self.civs[civ];
            me.last_orders = statuses;
            me.credits -= plan.cost;
            me.broadcast_used |= plan.broadcast;
            for &(planet, unit, quantity) in &plan.builds {
                me.construction.push(Construction { planet, unit, quantity, due: self.tick + 1 });
            }
            plans.insert(civ, plan);
        }
        plans
    }

    // 2. Moving fleets and missions leave.
    fn depart(&mut self, plans: &BTreeMap<usize, Plan>) {
        for (&civ, plan) in plans {
            for id in self.civs[civ].fleets.keys().copied().collect::<Vec<_>>() {
                let fleet = &self.civs[civ].fleets[&id];
                if fleet.transit.is_some() {
                    continue;
                }
                // A new order cancels the rest of an earlier move.
                let destination = match plan.busy.contains(&id) {
                    true => plan.moves.get(&id).copied(),
                    false => fleet.destination,
                };
                let from = fleet.system;
                let mission = plan.missions.get(&id).copied();
                let next = mission.or_else(|| self.next_stop(civ, from, destination?));
                let transit = next.map(|to| {
                    let lane = self.map.neighbours(from).find(|n| n.0 == to).expect("a lane").1;
                    let lane = &self.map.lanes[lane];
                    Transit {
                        to,
                        nebula: lane.nebula,
                        departed: self.tick,
                        ticks_left: self.lane_ticks(civ)(lane.ticks),
                        mission: mission.map(|_| (self.mission_odds(civ), self.tick)),
                    }
                });
                let fleet = self.civs[civ].fleets.get_mut(&id).unwrap();
                fleet.destination = destination.filter(|_| transit.is_some());
                fleet.transit = transit;
            }
        }
    }

    // 3. Fight all battles using start-of-tick strengths.
    fn fight_battles(&mut self, plans: &BTreeMap<usize, Plan>, events: &mut Vec<Event>) {
        let mut attacks: BTreeMap<usize, BTreeMap<usize, Vec<u32>>> = BTreeMap::new();
        for (&civ, plan) in plans {
            for (&fleet, &planet) in &plan.attacks {
                attacks.entry(planet).or_default().entry(civ).or_default().push(fleet);
            }
        }
        let attackers: BTreeMap<usize, Vec<Side>> = attacks
            .iter()
            .map(|(&planet, civs)| {
                let sides = civs.iter().map(|(&civ, ids)| self.fleet_side(civ, ids)).collect();
                (planet, sides)
            })
            .collect();

        // A defender's idle fleets split up over the attacked planets in
        // their system, in proportion to the threat to each.
        let threat = |planet: usize| -> i64 {
            attackers[&planet].iter().map(|side| self.side_strength(side, planet)).sum()
        };
        let mut threats: BTreeMap<(usize, usize), Vec<(usize, i64)>> = BTreeMap::new();
        for &planet in attackers.keys() {
            if let Owner::Civ(owner) = self.planets[planet].owner {
                let system = self.map.planets[planet].system;
                threats.entry((owner, system)).or_default().push((planet, threat(planet)));
            }
        }
        let mut defenders: BTreeMap<usize, Vec<(u32, i64)>> = BTreeMap::new();
        for ((owner, system), planets) in threats {
            let busy = &plans[&owner].busy;
            for (&id, fleet) in &self.civs[owner].fleets {
                if !is_war_at(fleet, system) || busy.contains(&id) {
                    continue;
                }
                let (mut strength, mut total) =
                    (fleet.strength, planets.iter().map(|p| p.1).sum::<i64>());
                for &(planet, threat) in &planets {
                    let share = mul_div(strength, threat, total.max(1));
                    defenders.entry(planet).or_default().push((id, share));
                    strength -= share;
                    total -= threat;
                }
            }
        }

        let mut survivors = BTreeMap::new();
        let mut fought = BTreeSet::new();
        for (planet, mut sides) in attackers {
            sides.push(Side {
                owner: self.planets[planet].owner,
                fleets: defenders.remove(&planet).unwrap_or_default(),
                holds_planet: true,
            });
            fought.insert(planet);
            let winner = self.battle(planet, &sides, &mut survivors, events);
            if let Some(Owner::Civ(civ)) = winner {
                if self.planets[planet].owner != Owner::Civ(civ) {
                    self.capture(planet, civ);
                }
            }
        }
        self.count_survivors(survivors, events);

        for planet in (0..self.planets.len()).filter(|p| !fought.contains(p)) {
            let regrow = self.rules.combat.regrow_permille;
            let garrison = permille(self.full_garrison(planet), regrow);
            let fortress = permille(self.full_fortress(planet), regrow);
            let p = &mut self.planets[planet];
            p.garrison_damage = (p.garrison_damage - garrison).max(0);
            p.fortress_damage = (p.fortress_damage - fortress).max(0);
        }
    }

    fn fleet_side(&self, civ: usize, ids: &[u32]) -> Side {
        let fleets = ids.iter().map(|&id| (id, self.civs[civ].fleets[&id].strength)).collect();
        Side { owner: Owner::Civ(civ), fleets, holds_planet: false }
    }

    fn side_strength(&self, side: &Side, planet: usize) -> i64 {
        let mut strength: i64 = side.fleets.iter().map(|f| f.1).sum();
        if side.holds_planet {
            strength += self.garrison(planet) + self.fortress(planet);
            strength += permille(strength, self.rules.combat.defender_bonus_permille);
        }
        self.fighting_strength(side.owner, strength)
    }

    /// Fights one battle, damages the planet, and records what is left of
    /// each fleet. Returns the winner, if anyone is left.
    fn battle(
        &mut self,
        planet: usize,
        sides: &[Side],
        survivors: &mut BTreeMap<(usize, u32), i64>,
        events: &mut Vec<Event>,
    ) -> Option<Owner> {
        let before: Vec<i64> = sides.iter().map(|s| self.side_strength(s, planet)).collect();
        let after = combat::resolve(&before, self.rules.combat.steps);
        let mut winner = None;
        for ((side, &before), &after) in sides.iter().zip(&before).zip(&after) {
            if after > 0 {
                winner = Some(side.owner);
            }
            let left = |strength: i64| mul_div(strength, after, before.max(1));
            if let Owner::Civ(civ) = side.owner {
                for &(id, strength) in &side.fleets {
                    *survivors.entry((civ, id)).or_insert(0) += left(strength);
                }
            }
            if side.holds_planet {
                let (garrison, fortress) = (self.garrison(planet), self.fortress(planet));
                self.planets[planet].garrison_damage += garrison - left(garrison);
                self.planets[planet].fortress_damage += fortress - left(fortress);
            }
        }
        let record = |((side, &before), &after): ((&Side, &i64), &i64)| BattleSide {
            owner: side.owner,
            before,
            after,
        };
        events.push(Event::Battle {
            planet,
            sides: sides.iter().zip(&before).zip(&after).map(record).collect(),
            winner,
            captured: winner.is_some_and(|w| w != self.planets[planet].owner),
        });
        winner
    }

    /// Applies fleet losses, then destroys scouts left alone with a winner.
    fn count_survivors(&mut self, survivors: BTreeMap<(usize, u32), i64>, events: &[Event]) {
        for ((civ, id), strength) in survivors {
            match strength {
                0 => drop(self.civs[civ].fleets.remove(&id)),
                _ => self.civs[civ].fleets.get_mut(&id).unwrap().strength = strength,
            }
        }
        for event in events {
            let Event::Battle { planet, winner: Some(Owner::Civ(winner)), .. } = event else {
                continue;
            };
            let system = self.map.planets[*planet].system;
            for civ in (0..self.civs.len()).filter(|c| c != winner) {
                let fleets = &mut self.civs[civ].fleets;
                if !fleets.values().any(|f| is_war_at(f, system)) {
                    fleets.retain(|_, f| f.system != system || f.transit.is_some());
                }
            }
        }
    }

    fn capture(&mut self, planet: usize, civ: usize) {
        self.planets[planet].owner = Owner::Civ(civ);
        let kept =
            permille(self.planets[planet].population, self.rules.growth.conquest_keep_permille);
        self.planets[planet].population = kept.min(self.population_limit(planet));
        self.planets[planet].garrison_damage = self.full_garrison(planet);
        self.planets[planet].fortress_damage = self.full_fortress(planet);
    }

    // 4. Fleets in transit advance, and missions succeed or fail.
    fn travel(&mut self, events: &mut Vec<Event>) {
        for civ in 0..self.civs.len() {
            for id in self.civs[civ].fleets.keys().copied().collect::<Vec<_>>() {
                let loss = self.rules.galaxy.nebula_loss_permille;
                let fleet = self.civs[civ].fleets.get_mut(&id).unwrap();
                let Some(transit) = &mut fleet.transit else { continue };
                transit.ticks_left -= 1;
                if transit.nebula && fleet.kind == FleetKind::War {
                    fleet.strength = permille(fleet.strength, MILLI - loss).max(1);
                }
                if transit.ticks_left > 0 {
                    continue;
                }
                let (system, mission) = (transit.to, transit.mission);
                fleet.system = system;
                fleet.transit = None;
                fleet.destination = fleet.destination.filter(|&d| d != system);

                // Another ship may have charted the system in the meantime.
                if let (Some((odds, launched)), false) =
                    (mission, self.civs[civ].charted.contains(&system))
                {
                    if self.mission_roll(civ, id, system, launched) >= odds {
                        self.civs[civ].fleets.remove(&id);
                        events.push(Event::MissionFailed { civ, fleet: id, system });
                        continue;
                    }
                    self.civs[civ].charted.insert(system);
                    events.push(Event::MissionSucceeded { civ, fleet: id, system });
                }
                self.civs[civ].reached.insert(system);
            }
        }
    }

    /// A number from 0 to 999 that only the match's secret seed decides.
    fn mission_roll(&self, civ: usize, fleet: u32, system: usize, launched: u32) -> i64 {
        let key = format!("{}|mission|{civ}|{fleet}|{system}|{launched}", self.seed);
        let digest = blake3::hash(key.as_bytes());
        let bytes: [u8; 8] = digest.as_bytes()[..8].try_into().unwrap();
        (u64::from_le_bytes(bytes) % MILLI as u64) as i64
    }

    fn survey(&mut self, plans: &BTreeMap<usize, Plan>, events: &mut Vec<Event>) {
        for (&civ, plan) in plans {
            for (fleet, &planet) in &plan.surveys {
                if self.civs[civ].fleets.contains_key(fleet) {
                    self.sight_planet(civ, planet);
                    events.push(Event::Surveyed { civ, planet });
                }
            }
        }
    }

    // 5. Claims on free planets are completed.
    fn settle_claims(&mut self, plans: &BTreeMap<usize, Plan>, events: &mut Vec<Event>) {
        let mut claims: BTreeMap<usize, BTreeMap<usize, Vec<u32>>> = BTreeMap::new();
        for (&civ, plan) in plans {
            for (&fleet, &planet) in &plan.colonies {
                claims.entry(planet).or_default().entry(civ).or_default().push(fleet);
            }
        }
        let mut survivors = BTreeMap::new();
        let first_event = events.len();
        for (planet, claimants) in claims {
            let sides: Vec<Side> =
                claimants.iter().map(|(&civ, ids)| self.fleet_side(civ, ids)).collect();
            let winner = match sides.as_slice() {
                [only] => Some(only.owner),
                _ => self.battle(planet, &sides, &mut survivors, events),
            };
            for &civ in claimants.keys() {
                if winner != Some(Owner::Civ(civ)) {
                    self.civs[civ].credits += self.rules.costs.colonize * MILLI;
                    continue;
                }
                self.planets[planet].owner = Owner::Civ(civ);
                let limit = self.population_limit(planet);
                let start = permille(limit, self.rules.growth.colony_start_permille);
                self.planets[planet].population = start;
                self.planets[planet].garrison_damage = 0;
                self.planets[planet].fortress_damage = self.full_fortress(planet);
                events.push(Event::Colonized { civ, planet });
            }
        }
        let battles = events[first_event..].to_vec();
        self.count_survivors(survivors, &battles);
    }

    // 6. Ships ordered last tick appear, unless the planet has been lost.
    fn finish_construction(&mut self) {
        for civ in 0..self.civs.len() {
            let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.civs[civ].construction)
                .into_iter()
                .partition(|c| c.due <= self.tick);
            self.civs[civ].construction = later;
            for Construction { planet, unit, quantity, .. } in due {
                if self.planets[planet].owner != Owner::Civ(civ) {
                    continue;
                }
                let system = self.map.planets[planet].system;
                let me = &mut self.civs[civ];
                let mut launch = |kind, strength| {
                    let fleet = Fleet { kind, strength, system, transit: None, destination: None };
                    me.fleets.insert(me.next_fleet, fleet);
                    me.next_fleet += 1;
                };
                if unit == Unit::Scout {
                    (0..quantity).for_each(|_| launch(FleetKind::Scout, 0));
                    continue;
                }
                let waiting = |f: &&mut Fleet| is_war_at(f, system) && f.destination.is_none();
                match self.civs[civ].fleets.values_mut().find(waiting) {
                    Some(fleet) => fleet.strength += quantity * MILLI,
                    None => {
                        let me = &mut self.civs[civ];
                        let fleet = Fleet {
                            kind: FleetKind::War,
                            strength: quantity * MILLI,
                            system,
                            transit: None,
                            destination: None,
                        };
                        me.fleets.insert(me.next_fleet, fleet);
                        me.next_fleet += 1;
                    }
                }
            }
        }
    }

    // 7. Strikebacks start, succeed or run out.
    fn check_homeworlds(&mut self, events: &mut Vec<Event>) {
        let mut falling = vec![];
        for civ in self.alive().collect::<Vec<_>>() {
            let held = self.planets[self.civs[civ].home].owner == Owner::Civ(civ);
            match (held, self.civs[civ].strikeback_ends) {
                (false, None) => {
                    let ends = self.tick + self.rules.home.strikeback_ticks;
                    self.civs[civ].strikeback_ends = Some(ends);
                    self.announce(NewsType::HomeworldCaptured, civ, events);
                }
                (true, Some(_)) => {
                    self.civs[civ].strikeback_ends = None;
                    self.announce(NewsType::HomeworldRetaken, civ, events);
                }
                (false, Some(ends)) if self.tick >= ends => falling.push(civ),
                _ => {}
            }
        }
        for civ in falling {
            self.fall(civ, events);
        }
    }

    fn fall(&mut self, civ: usize, events: &mut Vec<Event>) {
        for planet in self.owned(civ).collect::<Vec<_>>() {
            self.planets[planet] = Planet {
                owner: Owner::Free,
                population: 0,
                garrison_damage: 0,
                fortress_damage: 0,
            };
        }
        let me = &mut self.civs[civ];
        me.fallen = Some(self.tick);
        me.strikeback_ends = None;
        me.credits = 0;
        me.fleets.clear();
        me.construction.clear();
        self.announce(NewsType::CivFallen, civ, events);
    }

    // 8. Income, population growth and investments.
    fn grow(&mut self, plans: &BTreeMap<usize, Plan>) {
        for civ in self.alive().collect::<Vec<_>>() {
            self.civs[civ].credits += self.income(civ);
        }
        for planet in 0..self.planets.len() {
            if self.planets[planet].owner != Owner::Free {
                let limit = self.population_limit(planet);
                let growth = permille(limit, self.rules.growth.per_tick_permille);
                let p = &mut self.planets[planet];
                p.population = (p.population + growth).min(limit);
            }
        }
        for (&civ, plan) in plans {
            if self.civs[civ].fallen.is_none() {
                let invested = &mut self.civs[civ].invested;
                invested.military += plan.invest.military;
                invested.economy += plan.invest.economy;
                invested.population += plan.invest.population;
                invested.tech += plan.invest.tech;
            }
        }
    }

    // 9. Stability, and civil wars.
    fn update_stability(&mut self, events: &mut Vec<Event>) {
        for civ in self.alive().collect::<Vec<_>>() {
            if self.civs[civ].strikeback_ends.is_some() {
                continue; // frozen
            }
            let excess = self.owned(civ).count() as i64 - self.planets_supported(civ);
            let s = &self.rules.stability;
            let me = &mut self.civs[civ];
            me.stability = match excess > 0 {
                true => (me.stability - (excess * s.loss_per_planet).min(s.loss_max)).max(0),
                false => (me.stability + s.recovery).min(s.max),
            };
            me.unstable_ticks = if me.stability < s.war_below { me.unstable_ticks + 1 } else { 0 };
            if me.unstable_ticks >= s.war_after_ticks {
                me.stability = s.reset;
                me.unstable_ticks = 0;
                self.civil_war(civ, events);
            }
        }
    }

    fn civil_war(&mut self, civ: usize, events: &mut Vec<Event>) {
        let routes = self.map.routes_from(self.home_system(civ), |_| true, |ticks| ticks);
        let distance = |p: usize| routes[self.map.planets[p].system].map(|r| r.0);
        let mut planets: Vec<usize> = self.owned(civ).collect();
        let leaving = permille(planets.len() as i64, self.rules.stability.breakaway_permille);
        planets.retain(|&p| p != self.civs[civ].home);
        planets.sort_by_key(|&p| (std::cmp::Reverse(distance(p)), p));
        planets.truncate(leaving.max(1) as usize);
        if planets.is_empty() {
            return;
        }
        planets.sort();
        for &planet in &planets {
            self.planets[planet].owner = Owner::Rebels;
            self.planets[planet].garrison_damage = 0;
            let limit = self.population_limit(planet);
            let p = &mut self.planets[planet];
            p.population = p.population.min(limit);
        }
        events.push(Event::Rebelled { civ, planets });
        self.announce(NewsType::CivilWar, civ, events);
    }

    // 10. A retaliation broadcast charts every civ's shortest route.
    fn send_broadcasts(&mut self, plans: &BTreeMap<usize, Plan>, events: &mut Vec<Event>) {
        for (&sender, _) in plans.iter().filter(|(_, plan)| plan.broadcast) {
            if self.civs[sender].fallen.is_some() {
                continue;
            }
            let target = self.home_system(sender);
            for civ in self.alive().collect::<Vec<_>>() {
                let from = self.home_system(civ);
                let routes = self.map.routes_from(from, |_| true, |ticks| ticks);
                let path = Map::path(&routes, from, target).expect("every system is reachable");
                self.civs[civ].charted.extend(path);
            }
            self.announce(NewsType::RetaliationBroadcast, sender, events);
        }
    }

    // 11. Scores, and the end of the match.
    fn score_and_finish(&mut self, events: &mut Vec<Event>) {
        let owner = self.planets[0].owner;
        if owner != Owner::Free
            && owner != Owner::Rebels
            && self.planets.iter().all(|p| p.owner == owner)
        {
            self.ended = Some(Ending::FullControl);
            for civ in self.alive().collect::<Vec<_>>() {
                if self.civs[civ].strikeback_ends.is_some() {
                    self.fall(civ, events);
                }
            }
        } else if self.alive().count() <= 1 {
            self.ended = Some(Ending::LastStanding);
        } else if self.tick >= self.rules.clock.ticks {
            self.ended = Some(Ending::Clock);
        }
        for civ in self.alive().collect::<Vec<_>>() {
            self.civs[civ].score = self.score(civ);
        }
    }
}

fn is_war_at(fleet: &Fleet, system: usize) -> bool {
    fleet.kind == FleetKind::War && fleet.system == system && fleet.transit.is_none()
}
