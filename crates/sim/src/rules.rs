//! The settings file, loaded once per match.

use serde::{Deserialize, Serialize};

macro_rules! settings {
    ($($name:ident { $($field:ident : $ty:ty),* $(,)? })*) => {
        $(#[derive(Clone, Debug, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $field: $ty),* })*
    };
}

settings! {
    Rules {
        clock: Clock, galaxy: Galaxy, home: Home, civ_types: Vec<CivType>, costs: Costs,
        invest: Invest, growth: Growth, stability: Stability, mission: Mission,
        combat: Combat, score: Score, sight: Sight,
    }
    Clock { ticks: u32, tick_ms: u64, orders_ms: u64, max_orders: usize, audience_delay_ticks: u32 }
    Galaxy {
        systems_per_civ: u32, planet_count_weights: Vec<(i64, u64)>,
        yield_weights: Vec<(i64, u64)>, population_per_yield: i64, arms: u32,
        bridges_min: u32, bridges_max: u32, arm_richness_permille: i64,
        systems_per_hazard: u32, nebula_extra_ticks: u32, nebula_loss_permille: i64,
        home_min_lanes: u32, fairness_lanes: u32, fairness_permille: i64,
        coordinate_radius: u32, core_radius_permille: u32, spiral_turns: u32, jitter_max: u32,
        maximum_lane_length: u32, hazard_radius: u32, typical_lane_ticks: u32,
        longest_lane_ticks: u32, retry_limit: u32,
    }
    Home {
        homeworld_yield: i64, others_total: i64,
        other_min: i64, start_credits: i64, strikeback_ticks: u32,
        default_type: String,
    }
    CivType { name: String, fleet: i64, income_milli: i64, population: i64, scouts: u32 }
    Costs { colonize: i64, warship: i64, scout: i64, mission: i64 }
    Invest {
        scale: i64, military_permille: i64, economy_permille: i64, population_permille: i64,
        tech_failure_permille: i64, tech_speed_permille: i64, scout_range_1: i64,
        scout_range_2: i64, broadcast: i64,
    }
    Growth { colony_start_permille: i64, per_tick_permille: i64, conquest_keep_permille: i64 }
    Stability {
        max: i64, start: i64, free_planets: i64, invest_divisor: i64, loss_per_planet: i64,
        loss_max: i64, recovery: i64, war_below: i64, war_after_ticks: u32,
        breakaway_permille: i64, reset: i64, rebel_garrison_permille: i64,
    }
    Mission { base_permille: i64, full_home_permille: i64 }
    Combat {
        defender_bonus_permille: i64, garrison_permille: i64, regrow_permille: i64,
        fortress: i64, steps: u32,
    }
    Sight { war_fleets_see: bool }
    Score {
        territory_permille: i64, military_permille: i64, economy_permille: i64,
        population_permille: i64, military_half: i64, economy_half_milli: i64,
        population_half: i64,
    }
}

impl Clock {
    /// Changes the speed of the match. The engine keeps its time after the
    /// deadline, so only the time for orders changes.
    pub fn set_tick_ms(&mut self, tick_ms: u64) -> Result<(), String> {
        let for_engine = self.tick_ms - self.orders_ms;
        if tick_ms <= for_engine {
            return Err(format!("a tick must be longer than {for_engine} ms"));
        }
        (self.tick_ms, self.orders_ms) = (tick_ms, tick_ms - for_engine);
        Ok(())
    }
}

impl Rules {
    pub fn from_toml(text: &str) -> Result<Rules, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// The index of a type in `civ_types`.
    pub fn civ_type(&self, name: &str) -> Option<usize> {
        self.civ_types.iter().position(|t| t.name == name)
    }
}
