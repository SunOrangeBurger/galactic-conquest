//! Deals out a fair galaxy.

use crate::geometry::{lay_out, LaneHazard, Layout, Unplaceable};
use crate::rules::Rules;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::geometry::{HazardKind, HazardZone, Point};

/// One generated galaxy. Everything refers to everything else by index, and
/// the indexes are shuffled so that an id gives nothing away.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub systems: Vec<System>,
    pub planets: Vec<PlanetSite>,
    pub lanes: Vec<Lane>,
    pub hazards: Vec<HazardZone>,
    pub core_radius: u32,
    /// Each civ's homeworld.
    pub homes: Vec<usize>,
    /// Each civ's index into `Rules::civ_types`.
    pub civ_types: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct System {
    pub position: Point,
    pub arm: u8,
    pub planets: Vec<usize>,
    pub lanes: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanetSite {
    pub system: usize,
    pub yields: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub a: usize,
    pub b: usize,
    pub ticks: u32,
    pub nebula: bool,
}

impl Map {
    /// Tries seeded random layouts until one passes every fairness check.
    pub fn generate(rules: &Rules, civs: usize, seed: &str) -> Result<Map, String> {
        for attempt in 0..rules.galaxy.retry_limit {
            let digest = blake3::hash(format!("{seed}|map|{attempt}").as_bytes());
            let mut rng = StdRng::from_seed(*digest.as_bytes());
            if let Ok(map) = Self::attempt(rules, civs, &mut rng) {
                return Ok(map);
            }
        }
        Err(format!("no fair map for {civs} civs in {} attempts", rules.galaxy.retry_limit))
    }

    fn attempt(rules: &Rules, civs: usize, rng: &mut StdRng) -> Result<Map, Unplaceable> {
        let layout = lay_out(&rules.galaxy, civs as u32 * rules.galaxy.systems_per_civ, rng)?;
        let mut map = Map::from_layout(rules, layout, rng);
        let hops: Vec<Vec<u32>> = (0..map.systems.len()).map(|s| map.hops_from(s)).collect();
        let homes = spread_homes(&hops, civs, rules.galaxy.home_min_lanes, rng)?;

        let mut yields = draw_yields(rules, &map, rng);
        for (s, system) in yields.iter_mut().enumerate() {
            if homes.contains(&s) {
                *system = home_yields(rules, rng);
            }
        }
        balance(rules, &mut yields, &homes, &hops)?;

        // Number the planets at random, so ids don't reveal system sizes.
        let mut sites: Vec<(usize, i64, bool)> = Vec::new();
        for (s, system) in yields.iter().enumerate() {
            for (i, &y) in system.iter().enumerate() {
                sites.push((s, y, i == 0 && homes.contains(&s)));
            }
        }
        sites.shuffle(rng);
        for (p, &(system, yields, is_homeworld)) in sites.iter().enumerate() {
            map.planets.push(PlanetSite { system, yields });
            map.systems[system].planets.push(p);
            if is_homeworld {
                map.homes.push(p);
            }
        }
        map.homes.shuffle(rng);

        // Every type appears once before any repeats.
        while map.civ_types.len() < civs {
            let mut round: Vec<usize> = (0..rules.civ_types.len()).collect();
            round.shuffle(rng);
            map.civ_types.extend(round);
        }
        map.civ_types.truncate(civs);
        Ok(map)
    }

    /// Systems and lanes, with systems renumbered at random.
    fn from_layout(rules: &Rules, layout: Layout, rng: &mut StdRng) -> Map {
        let mut number: Vec<usize> = (0..layout.systems.len()).collect();
        number.shuffle(rng);
        let mut systems: Vec<(usize, System)> = layout
            .systems
            .iter()
            .map(|s| {
                let system =
                    System { position: s.position, arm: s.region, planets: vec![], lanes: vec![] };
                (number[s.id as usize], system)
            })
            .collect();
        systems.sort_by_key(|s| s.0);
        let mut systems: Vec<System> = systems.into_iter().map(|s| s.1).collect();

        let g = &rules.galaxy;
        let mut lengths: Vec<u32> = layout.lanes.iter().map(|l| l.length).collect();
        lengths.sort_unstable();
        let typical = lengths[lengths.len() / 2].max(1);
        let mut lanes: Vec<Lane> = layout
            .lanes
            .iter()
            .map(|l| {
                let nebula = l.hazard == LaneHazard::Nebula;
                let ticks = (l.length * g.typical_lane_ticks * 2 + typical) / (typical * 2);
                let (a, b) = (number[l.a as usize], number[l.b as usize]);
                Lane {
                    a: a.min(b),
                    b: a.max(b),
                    ticks: ticks.clamp(1, g.longest_lane_ticks)
                        + if nebula { g.nebula_extra_ticks } else { 0 },
                    nebula,
                }
            })
            .collect();
        lanes.sort_by_key(|l| (l.a, l.b));
        for (i, lane) in lanes.iter().enumerate() {
            systems[lane.a].lanes.push(i);
            systems[lane.b].lanes.push(i);
        }
        Map {
            systems,
            planets: vec![],
            lanes,
            hazards: layout.hazards,
            core_radius: layout.core_radius,
            homes: vec![],
            civ_types: vec![],
        }
    }

    /// The systems one lane away, with the lane that leads there.
    pub fn neighbours(&self, system: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.systems[system].lanes.iter().map(move |&l| {
            let lane = &self.lanes[l];
            (if lane.a == system { lane.b } else { lane.a }, l)
        })
    }

    /// Lanes to every system, or `u32::MAX` if it can't be reached.
    pub fn hops_from(&self, system: usize) -> Vec<u32> {
        let mut hops = vec![u32::MAX; self.systems.len()];
        let mut queue = std::collections::VecDeque::from([system]);
        hops[system] = 0;
        while let Some(s) = queue.pop_front() {
            for (next, _) in self.neighbours(s) {
                if hops[next] == u32::MAX {
                    hops[next] = hops[s] + 1;
                    queue.push_back(next);
                }
            }
        }
        hops
    }

    /// Travel ticks to every system, and the system before it on the fastest
    /// route. Only lanes that `open(system)` allows at both ends are used.
    pub fn routes_from(
        &self,
        start: usize,
        open: impl Fn(usize) -> bool,
        lane_ticks: impl Fn(u32) -> u32,
    ) -> Vec<Option<(u32, usize)>> {
        let mut best: Vec<Option<(u32, usize)>> = vec![None; self.systems.len()];
        let mut frontier = BTreeSet::from([(0, start, start)]);
        while let Some((ticks, s, from)) = frontier.pop_first() {
            if best[s].is_some() {
                continue;
            }
            best[s] = Some((ticks, from));
            for (next, lane) in self.neighbours(s) {
                if best[next].is_none() && open(next) {
                    frontier.insert((ticks + lane_ticks(self.lanes[lane].ticks), next, s));
                }
            }
        }
        best
    }

    /// The systems on the route found by `routes_from`, without the start.
    pub fn path(routes: &[Option<(u32, usize)>], start: usize, end: usize) -> Option<Vec<usize>> {
        let mut path = vec![];
        let mut at = end;
        while at != start {
            path.push(at);
            at = routes[at]?.1;
        }
        path.reverse();
        Some(path)
    }
}

/// Puts homes as far apart as possible, starting from the best of a few
/// random first picks.
fn spread_homes(
    hops: &[Vec<u32>],
    civs: usize,
    min_lanes: u32,
    rng: &mut StdRng,
) -> Result<Vec<usize>, Unplaceable> {
    let mut firsts: Vec<usize> = (0..hops.len()).collect();
    firsts.shuffle(rng);
    let mut best: Option<(u32, Vec<usize>)> = None;
    for first in firsts {
        let mut homes = vec![first];
        let mut nearest = hops[first].clone();
        let mut spacing = u32::MAX;
        while homes.len() < civs {
            let next = (0..hops.len()).max_by_key(|&s| (nearest[s], usize::MAX - s)).unwrap();
            spacing = spacing.min(nearest[next]);
            homes.push(next);
            for (n, &h) in nearest.iter_mut().zip(&hops[next]) {
                *n = (*n).min(h);
            }
        }
        if spacing >= min_lanes && best.as_ref().is_none_or(|b| spacing > b.0) {
            best = Some((spacing, homes));
        }
    }
    best.map(|b| b.1).ok_or(Unplaceable)
}

fn weighted<T: Copy>(options: &[(T, u64)], rng: &mut StdRng) -> T {
    let mut draw = rng.gen_range(0..options.iter().map(|o| o.1).sum::<u64>());
    for &(value, weight) in options {
        if draw < weight {
            return value;
        }
        draw -= weight;
    }
    unreachable!()
}

/// Planet yields for every system. A richer arm draws rich planets more often.
fn draw_yields(rules: &Rules, map: &Map, rng: &mut StdRng) -> Vec<Vec<i64>> {
    let g = &rules.galaxy;
    let arms: Vec<Vec<(i64, u64)>> = (0..g.arms)
        .map(|_| {
            let richer = 1000 + rng.gen_range(-g.arm_richness_permille..=g.arm_richness_permille);
            let mut odds = vec![];
            let mut factor = 1000;
            for &(yields, weight) in &g.yield_weights {
                odds.push((yields, weight * factor as u64));
                factor = factor * richer / 1000;
            }
            odds
        })
        .collect();
    map.systems
        .iter()
        .map(|system| {
            let count = weighted(&g.planet_count_weights, rng);
            (0..count).map(|_| weighted(&arms[system.arm as usize], rng)).collect()
        })
        .collect()
}

/// The homeworld first, then the others sharing out a fixed total.
fn home_yields(rules: &Rules, rng: &mut StdRng) -> Vec<i64> {
    let h = &rules.home;
    let others = weighted(&rules.galaxy.planet_count_weights, rng) as usize - 1;
    let mut yields = vec![h.other_min; others];
    for _ in 0..h.others_total - h.other_min * others as i64 {
        yields[rng.gen_range(0..others as u32) as usize] += 1;
    }
    yields.insert(0, h.homeworld_yield);
    yields
}

/// Swaps planets between systems until the space around every home is worth
/// about the same. Swapping keeps the galaxy's mix of planets unchanged.
fn balance(
    rules: &Rules,
    yields: &mut [Vec<i64>],
    homes: &[usize],
    hops: &[Vec<u32>],
) -> Result<(), Unplaceable> {
    let near: Vec<Vec<bool>> = (0..yields.len())
        .map(|s| homes.iter().map(|&h| hops[h][s] <= rules.galaxy.fairness_lanes).collect())
        .collect();
    let mut sums = vec![0; homes.len()];
    for (system, near) in yields.iter().zip(&near) {
        for (sum, _) in sums.iter_mut().zip(near).filter(|(_, &near)| near) {
            *sum += system.iter().sum::<i64>();
        }
    }
    let n = homes.len() as i64;
    let unfairness = |sums: &[i64]| -> i64 {
        let total: i64 = sums.iter().sum();
        let allowed = total * rules.galaxy.fairness_permille / 1000;
        sums.iter().map(|s| ((s * n - total).abs() - allowed).max(0).pow(2)).sum()
    };

    for _ in 0..500 {
        let current = unfairness(&sums);
        if current == 0 {
            return Ok(());
        }
        // Planets with the same yield and the same homes nearby are
        // interchangeable, so consider one of each.
        let mut kinds: BTreeMap<(i64, &[bool]), (usize, usize)> = BTreeMap::new();
        for (s, system) in yields.iter().enumerate().filter(|(s, _)| !homes.contains(s)) {
            for (i, &y) in system.iter().enumerate() {
                kinds.entry((y, &near[s])).or_insert((s, i));
            }
        }
        let kinds: Vec<_> = kinds.into_iter().collect();
        let mut best = (current, None);
        let mut trial = sums.clone();
        for (i, ((y1, near1), at1)) in kinds.iter().enumerate() {
            for ((y2, near2), at2) in &kinds[i + 1..] {
                if y1 == y2 || near1 == near2 {
                    continue;
                }
                for h in 0..homes.len() {
                    trial[h] = sums[h] + (y2 - y1) * (near1[h] as i64 - near2[h] as i64);
                }
                let score = unfairness(&trial);
                if score < best.0 {
                    best = (score, Some((*at1, *at2, trial.clone())));
                }
            }
        }
        let Some(((s1, i1), (s2, i2), improved)) = best.1 else {
            return Err(Unplaceable);
        };
        let (y1, y2) = (yields[s1][i1], yields[s2][i2]);
        yields[s1][i1] = y2;
        yields[s2][i2] = y1;
        sums = improved;
    }
    Err(Unplaceable)
}
