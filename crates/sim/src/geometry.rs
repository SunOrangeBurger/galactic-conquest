//! Where stars, lanes and hazard zones go. Whole numbers only.
//!
//! Every star ends up with 3 to 5 lanes, and there is always a connected
//! network of lanes that avoids every hazard.

use crate::integer::integer_sqrt;
use crate::rules::Galaxy;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HazardKind {
    Void,
    Nebula,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HazardZone {
    pub kind: HazardKind,
    pub center: Point,
    pub radius: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneHazard {
    None,
    Void,
    Nebula,
}

#[derive(Debug, Clone)]
pub struct SystemState {
    pub id: u32,
    pub position: Point,
    pub region: u8,
}

#[derive(Debug, Clone)]
pub struct LaneState {
    pub a: u32,
    pub b: u32,
    pub length: u32,
    pub hazard: LaneHazard,
    pub blocked: bool,
}

/// This random attempt can't satisfy the layout rules, so try another.
#[derive(Debug)]
pub struct Unplaceable;

pub struct Layout {
    pub systems: Vec<SystemState>,
    pub lanes: Vec<LaneState>,
    pub hazards: Vec<HazardZone>,
    pub core_radius: u32,
}

pub fn lay_out(config: &Galaxy, systems: u32, rng: &mut StdRng) -> Result<Layout, Unplaceable> {
    let core_radius = config.coordinate_radius * config.core_radius_permille / 1000;
    let systems = place_systems(config, systems, core_radius, rng)?;
    let mut lanes = build_lanes(config, &systems, core_radius, rng)?;
    let hazards = place_hazards(config, &systems, core_radius, &mut lanes, rng)?;
    ensure_clear_routes(config, &systems, core_radius, &hazards, &mut lanes)?;
    lanes.retain(|lane| !lane.blocked);
    lanes.sort_unstable_by_key(|lane| (lane.a, lane.b));
    Ok(Layout { systems, lanes, hazards, core_radius })
}

const Q30: u128 = 1 << 30;
const CORDIC_GAIN_Q30: i64 = 652_032_874;
const PI_Q30: i64 = 3_373_259_426;
const ATAN_Q30: [i64; 31] = [
    843_314_857,
    497_837_829,
    263_043_837,
    133_525_159,
    67_021_687,
    33_543_516,
    16_775_851,
    8_388_437,
    4_194_283,
    2_097_149,
    1_048_576,
    524_288,
    262_144,
    131_072,
    65_536,
    32_768,
    16_384,
    8_192,
    4_096,
    2_048,
    1_024,
    512,
    256,
    128,
    64,
    32,
    16,
    8,
    4,
    2,
    1,
];

fn place_systems(
    config: &Galaxy,
    count: u32,
    core_radius: u32,
    rng: &mut StdRng,
) -> Result<Vec<SystemState>, Unplaceable> {
    let mut systems = Vec::with_capacity(count as usize);
    let base = count / config.arms;
    let remainder = count % config.arms;
    for arm in 0..config.arms {
        let arm_count = base + u32::from(arm < remainder);
        if arm_count < 2 {
            return Err(Unplaceable);
        }
        let inner_radius = core_radius.saturating_add(config.jitter_max.saturating_mul(2)).max(1);
        let outer_radius =
            config.coordinate_radius.saturating_sub(config.jitter_max.saturating_mul(2));
        let radii = geometric_radii(inner_radius, outer_radius.max(inner_radius), arm_count);
        for index in 0..arm_count {
            let angle_millidegrees = i64::from(arm) * 360_000 / i64::from(config.arms)
                + i64::from(index) * i64::from(config.spiral_turns) * 360_000
                    / i64::from(arm_count - 1);
            let (sin, cos) = cordic_sin_cos(angle_millidegrees);
            let radius = i64::from(radii[index as usize]);
            let jitter_x = rng.gen_range(-(config.jitter_max as i32)..=config.jitter_max as i32);
            let jitter_y = rng.gen_range(-(config.jitter_max as i32)..=config.jitter_max as i32);
            let x = (cos * radius / Q30 as i64 + i64::from(jitter_x)) as i32;
            let y = (sin * radius / Q30 as i64 + i64::from(jitter_y)) as i32;
            let id = systems.len() as u32;
            systems.push(SystemState { id, position: Point { x, y }, region: arm as u8 });
        }
    }
    Ok(systems)
}

fn geometric_radii(start: u32, end: u32, count: u32) -> Vec<u32> {
    if count <= 1 {
        return vec![end];
    }
    let ratio_q = u128::from(end.max(start)) * Q30 / u128::from(start);
    let mut low = Q30;
    let mut high = Q30 * 2;
    while low + 1 < high {
        let mid = (low + high) / 2;
        if q30_pow(mid, count - 1) >= ratio_q {
            high = mid;
        } else {
            low = mid;
        }
    }
    let mut radii = Vec::with_capacity(count as usize);
    let mut factor = Q30;
    for index in 0..count {
        let radius = u128::from(start) * factor / Q30;
        radii.push(if index + 1 == count { end } else { radius as u32 });
        factor = factor * high / Q30;
    }
    radii
}

fn q30_pow(base: u128, exponent: u32) -> u128 {
    let mut result = Q30;
    for _ in 0..exponent {
        result = result.saturating_mul(base) / Q30;
    }
    result
}

fn cordic_sin_cos(angle_millidegrees: i64) -> (i64, i64) {
    match angle_millidegrees.rem_euclid(360_000) {
        0 => return (0, Q30 as i64),
        90_000 => return (Q30 as i64, 0),
        180_000 => return (0, -(Q30 as i64)),
        270_000 => return (-(Q30 as i64), 0),
        _ => {}
    }
    let mut angle = (i128::from(angle_millidegrees) * i128::from(PI_Q30) / 180_000) as i64;
    let tau = PI_Q30 * 2;
    angle %= tau;
    if angle > PI_Q30 {
        angle -= tau;
    } else if angle < -PI_Q30 {
        angle += tau;
    }
    let half_pi = PI_Q30 / 2;
    let mut flip = 1_i64;
    if angle > half_pi {
        angle -= PI_Q30;
        flip = -1;
    } else if angle < -half_pi {
        angle += PI_Q30;
        flip = -1;
    }

    let mut x = CORDIC_GAIN_Q30;
    let mut y = 0_i64;
    let mut z = angle;
    for (index, atan) in ATAN_Q30.iter().enumerate() {
        let old_x = x;
        if z >= 0 {
            x -= y >> index;
            y += old_x >> index;
            z -= atan;
        } else {
            x += y >> index;
            y -= old_x >> index;
            z += atan;
        }
    }
    (y * flip, x * flip)
}

fn build_lanes(
    config: &Galaxy,
    systems: &[SystemState],
    core_radius: u32,
    rng: &mut StdRng,
) -> Result<Vec<LaneState>, Unplaceable> {
    let mut candidates = Vec::new();
    for a in 0..systems.len() {
        for b in a + 1..systems.len() {
            let length = distance(systems[a].position, systems[b].position);
            if length <= config.maximum_lane_length
                && !segment_intersects_circle(
                    systems[a].position,
                    systems[b].position,
                    Point { x: 0, y: 0 },
                    core_radius,
                )
            {
                candidates.push((length, a as u32, b as u32));
            }
        }
    }
    candidates.sort_unstable();
    let mut edges = Vec::new();
    let mut degree = vec![0_u8; systems.len()];
    let mut edge_set = std::collections::BTreeSet::new();

    // Build a short, degree-bounded backbone within each spiral arm.
    for arm in 0..config.arms as u8 {
        let arm_ids: Vec<usize> = systems
            .iter()
            .filter(|system| system.region == arm)
            .map(|system| system.id as usize)
            .collect();
        let mut parent: Vec<usize> = (0..systems.len()).collect();
        let mut remaining = arm_ids.len().saturating_sub(1);
        for (length, a, b) in &candidates {
            if systems[*a as usize].region != arm || systems[*b as usize].region != arm {
                continue;
            }
            if degree[*a as usize] >= 5 || degree[*b as usize] >= 5 {
                continue;
            }
            let mut root_a = *a as usize;
            while parent[root_a] != root_a {
                root_a = parent[root_a];
            }
            let mut root_b = *b as usize;
            while parent[root_b] != root_b {
                root_b = parent[root_b];
            }
            if root_a == root_b {
                continue;
            }
            parent[root_a] = root_b;
            edges.push((*length, *a, *b));
            edge_set.insert((*a, *b));
            degree[*a as usize] += 1;
            degree[*b as usize] += 1;
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
        if remaining != 0 || arm_ids.len() < 2 {
            return Err(Unplaceable);
        }
    }

    // Bridge lanes for each adjacent arm pair. Core-safe route completion
    // below guarantees a bypass network if hazards remove any of these links.
    for arm in 0..config.arms as u8 {
        let next_arm = (arm + 1) % config.arms as u8;
        let pair_candidates: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|(_, a, b)| {
                systems[*a as usize].region == arm && systems[*b as usize].region == next_arm
                    || systems[*a as usize].region == next_arm && systems[*b as usize].region == arm
            })
            .collect();
        let bridges = rng.gen_range(config.bridges_min..=config.bridges_max);
        let mut selected = 0;
        for candidate in pair_candidates {
            let (length, a, b) = candidate;
            if degree[a as usize] >= 5 || degree[b as usize] >= 5 || !edge_set.insert((a, b)) {
                continue;
            }
            edges.push((length, a, b));
            degree[a as usize] += 1;
            degree[b as usize] += 1;
            selected += 1;
            if selected == bridges {
                break;
            }
        }
        if selected < bridges {
            return Err(Unplaceable);
        }
    }

    for (length, a, b) in &candidates {
        if (degree[*a as usize] < 3 && degree[*b as usize] < 5
            || degree[*b as usize] < 3 && degree[*a as usize] < 5)
            && edge_set.insert((*a, *b))
        {
            edges.push((*length, *a, *b));
            degree[*a as usize] += 1;
            degree[*b as usize] += 1;
        }
    }
    if degree.iter().any(|degree| *degree < 3 || *degree > 5) {
        return Err(Unplaceable);
    }
    edges.sort_unstable_by_key(|edge| (edge.1, edge.2));
    let lanes: Vec<LaneState> = edges
        .into_iter()
        .map(|(length, a, b)| LaneState { a, b, length, hazard: LaneHazard::None, blocked: false })
        .collect();
    if !is_connected(systems.len(), &lanes) {
        return Err(Unplaceable);
    }
    Ok(lanes)
}

fn place_hazards(
    config: &Galaxy,
    systems: &[SystemState],
    core_radius: u32,
    lanes: &mut Vec<LaneState>,
    rng: &mut StdRng,
) -> Result<Vec<HazardZone>, Unplaceable> {
    let count = (systems.len() as u32).div_ceil(config.systems_per_hazard);
    let void_count = count.div_ceil(2);
    let mut hazards = Vec::with_capacity(count as usize);
    let mut kinds = vec![HazardKind::Void; void_count as usize];
    kinds.extend(std::iter::repeat_n(HazardKind::Nebula, (count - void_count) as usize));
    kinds.shuffle(rng);

    for kind in kinds {
        let mut placed = false;
        for _ in 0..config.retry_limit {
            let center = Point {
                x: rng.gen_range(
                    -(config.coordinate_radius as i32)..=config.coordinate_radius as i32,
                ),
                y: rng.gen_range(
                    -(config.coordinate_radius as i32)..=config.coordinate_radius as i32,
                ),
            };
            if distance(center, Point { x: 0, y: 0 }) <= core_radius
                || distance(center, Point { x: 0, y: 0 }) > config.coordinate_radius
            {
                continue;
            }
            let mut candidate_lanes = lanes.clone();
            let mut affected_lanes = 0;
            for lane in &mut candidate_lanes {
                let a = systems[lane.a as usize].position;
                let b = systems[lane.b as usize].position;
                if segment_intersects_circle(a, b, center, config.hazard_radius) {
                    affected_lanes += 1;
                    match kind {
                        HazardKind::Void => {
                            lane.blocked = true;
                            lane.hazard = LaneHazard::Void;
                        }
                        HazardKind::Nebula if !lane.blocked => lane.hazard = LaneHazard::Nebula,
                        HazardKind::Nebula => {}
                    }
                }
            }
            if affected_lanes > 0 {
                let zone = HazardZone { kind, center, radius: config.hazard_radius };
                let mut candidate_hazards = hazards.clone();
                candidate_hazards.push(zone.clone());
                if ensure_clear_routes(
                    config,
                    systems,
                    core_radius,
                    &candidate_hazards,
                    &mut candidate_lanes,
                )
                .is_ok()
                {
                    *lanes = candidate_lanes;
                    hazards.push(zone);
                    placed = true;
                    break;
                }
            }
        }
        if !placed {
            return Err(Unplaceable);
        }
    }
    Ok(hazards)
}

/// Ensures there is a connected route using only unblocked lanes that avoid
/// every hazard and the black-hole core. New links are added after hazard
/// placement, so they are checked against the complete hazard set.
fn ensure_clear_routes(
    config: &Galaxy,
    systems: &[SystemState],
    core_radius: u32,
    hazards: &[HazardZone],
    lanes: &mut Vec<LaneState>,
) -> Result<(), Unplaceable> {
    let mut components = DisjointSet::new(systems.len());
    let mut degree = vec![0_u8; systems.len()];
    let mut existing = std::collections::BTreeSet::new();
    for lane in lanes.iter() {
        degree[lane.a as usize] += 1;
        degree[lane.b as usize] += 1;
        existing.insert((lane.a, lane.b));
        if !lane.blocked && lane.hazard == LaneHazard::None {
            components.union(lane.a as usize, lane.b as usize);
        }
    }
    if components.count == 1 {
        return Ok(());
    }

    let mut candidates = Vec::new();
    for a in 0..systems.len() {
        for b in a + 1..systems.len() {
            if degree[a] >= 5 || degree[b] >= 5 || components.same(a, b) {
                continue;
            }
            let first = systems[a].position;
            let second = systems[b].position;
            let length = distance(first, second);
            if length > config.maximum_lane_length
                || segment_intersects_circle(first, second, Point { x: 0, y: 0 }, core_radius)
                || hazards
                    .iter()
                    .any(|zone| segment_intersects_circle(first, second, zone.center, zone.radius))
            {
                continue;
            }
            candidates.push((length, a as u32, b as u32));
        }
    }
    candidates.sort_unstable();
    for (length, a, b) in candidates {
        if components.count == 1 {
            break;
        }
        if existing.contains(&(a, b))
            || degree[a as usize] >= 5
            || degree[b as usize] >= 5
            || components.same(a as usize, b as usize)
        {
            continue;
        }
        lanes.push(LaneState { a, b, length, hazard: LaneHazard::None, blocked: false });
        existing.insert((a, b));
        degree[a as usize] += 1;
        degree[b as usize] += 1;
        components.union(a as usize, b as usize);
    }
    if components.count != 1 {
        return Err(Unplaceable);
    }
    Ok(())
}

struct DisjointSet {
    parent: Vec<usize>,
    count: usize,
}

impl DisjointSet {
    fn new(size: usize) -> Self {
        Self { parent: (0..size).collect(), count: size }
    }

    fn find(&mut self, item: usize) -> usize {
        if self.parent[item] != item {
            self.parent[item] = self.find(self.parent[item]);
        }
        self.parent[item]
    }

    fn same(&mut self, a: usize, b: usize) -> bool {
        self.find(a) == self.find(b)
    }

    fn union(&mut self, a: usize, b: usize) {
        let root_a = self.find(a);
        let root_b = self.find(b);
        if root_a != root_b {
            self.parent[root_b] = root_a;
            self.count -= 1;
        }
    }
}

fn is_connected(system_count: usize, lanes: &[LaneState]) -> bool {
    if system_count == 0 {
        return false;
    }
    let mut adjacency = vec![Vec::new(); system_count];
    for lane in lanes.iter().filter(|lane| !lane.blocked) {
        adjacency[lane.a as usize].push(lane.b as usize);
        adjacency[lane.b as usize].push(lane.a as usize);
    }
    let mut seen = vec![false; system_count];
    let mut stack = vec![0];
    seen[0] = true;
    while let Some(node) = stack.pop() {
        for next in &adjacency[node] {
            if !seen[*next] {
                seen[*next] = true;
                stack.push(*next);
            }
        }
    }
    seen.into_iter().all(|value| value)
}

fn distance(a: Point, b: Point) -> u32 {
    let dx = i128::from(a.x) - i128::from(b.x);
    let dy = i128::from(a.y) - i128::from(b.y);
    let square = (dx * dx + dy * dy) as u128;
    let floor = integer_sqrt(square);
    (if floor * floor == square { floor } else { floor + 1 }) as u32
}

fn segment_intersects_circle(a: Point, b: Point, center: Point, radius: u32) -> bool {
    let ax = i128::from(a.x) - i128::from(center.x);
    let ay = i128::from(a.y) - i128::from(center.y);
    let bx = i128::from(b.x) - i128::from(center.x);
    let by = i128::from(b.y) - i128::from(center.y);
    let dx = bx - ax;
    let dy = by - ay;
    let length_sq = dx * dx + dy * dy;
    let radius_sq = i128::from(radius) * i128::from(radius);
    if length_sq == 0 {
        return ax * ax + ay * ay <= radius_sq;
    }
    let projection = -(ax * dx + ay * dy);
    if projection <= 0 {
        return ax * ax + ay * ay <= radius_sq;
    }
    if projection >= length_sq {
        return bx * bx + by * by <= radius_sq;
    }
    let cross = ax * dy - ay * dx;
    cross * cross <= radius_sq * length_sq
}
