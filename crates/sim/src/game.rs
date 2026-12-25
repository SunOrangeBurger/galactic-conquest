//! The state of a match, and the quantities that follow from it.

use crate::map::Map;
use crate::math::{bonus, boosted, mul_div, permille, reduced, MILLI};
use crate::rules::Rules;
use contract::{CivStatus, FleetKind, NewsType, OrderStatus, Unit};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Fleet strength, population and credits are all in milli.
#[derive(Clone, Serialize)]
pub struct Game {
    #[serde(skip)]
    pub rules: Rules,
    #[serde(skip)]
    pub map: Map,
    #[serde(skip)]
    pub(crate) seed: String,
    /// The tick that is open for orders. The first is 1.
    pub tick: u32,
    pub planets: Vec<Planet>,
    pub civs: Vec<Civ>,
    pub news: Vec<NewsItem>,
    pub ended: Option<Ending>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    Free,
    Rebels,
    Civ(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    FullControl,
    LastStanding,
    Clock,
}

#[derive(Clone, Debug, Serialize)]
pub struct Planet {
    pub owner: Owner,
    pub population: i64,
    /// How far the garrison and fortress are below full strength.
    pub garrison_damage: i64,
    pub fortress_damage: i64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Investments {
    pub military: i64,
    pub economy: i64,
    pub population: i64,
    pub tech: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Fleet {
    pub kind: FleetKind,
    pub strength: i64,
    /// Where the fleet is, or the system it last left.
    pub system: usize,
    pub transit: Option<Transit>,
    /// The end of a longer move.
    pub destination: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Transit {
    pub to: usize,
    pub nebula: bool,
    pub departed: u32,
    pub ticks_left: u32,
    /// Set on a mission: the odds fixed at launch, and the launch tick.
    pub mission: Option<(i64, u32)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Construction {
    pub planet: usize,
    pub unit: Unit,
    pub quantity: i64,
    pub due: u32,
}

/// What a civ last saw of a planet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sighting {
    pub tick: u32,
    pub owner: Owner,
    pub population: i64,
    pub garrison: i64,
    pub fortress: i64,
}

/// Its owner, kind and strength.
pub type RivalFleet = (usize, FleetKind, i64);

#[derive(Clone, Debug, Serialize)]
pub struct Civ {
    pub name: String,
    pub civ_type: usize,
    pub home: usize,
    pub credits: i64,
    pub invested: Investments,
    pub stability: i64,
    pub unstable_ticks: u32,
    pub strikeback_ends: Option<u32>,
    pub broadcast_used: bool,
    pub fallen: Option<u32>,
    pub score: i64,
    pub fleets: BTreeMap<u32, Fleet>,
    pub next_fleet: u32,
    pub construction: Vec<Construction>,
    pub reached: BTreeSet<usize>,
    pub charted: BTreeSet<usize>,
    pub sightings: BTreeMap<usize, Sighting>,
    pub fleet_sightings: BTreeMap<usize, (u32, Vec<RivalFleet>)>,
    pub last_orders: Vec<OrderStatus>,
}

impl Civ {
    fn new(rules: &Rules, map: &Map, home: usize, civ_type: usize, name: String) -> Civ {
        let start = &rules.civ_types[civ_type];
        let system = map.planets[home].system;
        let ship =
            |kind, strength| Fleet { kind, strength, system, transit: None, destination: None };
        let mut fleets = BTreeMap::from([(0, ship(FleetKind::War, start.fleet * MILLI))]);
        for scout in 1..=start.scouts {
            fleets.insert(scout, ship(FleetKind::Scout, 0));
        }
        Civ {
            name,
            civ_type,
            home,
            credits: rules.home.start_credits * MILLI,
            invested: Investments::default(),
            stability: rules.stability.start,
            unstable_ticks: 0,
            strikeback_ends: None,
            broadcast_used: false,
            fallen: None,
            score: 0,
            next_fleet: fleets.len() as u32,
            fleets,
            construction: vec![],
            reached: BTreeSet::from([system]),
            charted: BTreeSet::from([system]),
            sightings: BTreeMap::new(),
            fleet_sightings: BTreeMap::new(),
            last_orders: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewsItem {
    pub tick: u32,
    pub kind: NewsType,
    pub civ: usize,
    /// Who captured the homeworld.
    pub by: Option<usize>,
}

/// Something that happened during a tick, for logs, reports and the dashboard.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Battle { planet: usize, sides: Vec<BattleSide>, winner: Option<Owner>, captured: bool },
    Colonized { civ: usize, planet: usize },
    MissionSucceeded { civ: usize, fleet: u32, system: usize },
    MissionFailed { civ: usize, fleet: u32, system: usize },
    Surveyed { civ: usize, planet: usize },
    Rebelled { civ: usize, planets: Vec<usize> },
    News { kind: NewsType, civ: usize },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BattleSide {
    pub owner: Owner,
    pub before: i64,
    pub after: i64,
}

impl Event {
    pub fn involves(&self, civ: usize) -> bool {
        match self {
            Event::Battle { sides, .. } => sides.iter().any(|s| s.owner == Owner::Civ(civ)),
            Event::News { .. } => true,
            Event::Colonized { civ: c, .. }
            | Event::MissionSucceeded { civ: c, .. }
            | Event::MissionFailed { civ: c, .. }
            | Event::Surveyed { civ: c, .. }
            | Event::Rebelled { civ: c, .. } => *c == civ,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Standing {
    pub rank: usize,
    pub civ: usize,
    pub name: String,
    pub score: i64,
    pub territory: i64,
    pub planets: usize,
    pub fallen: Option<u32>,
}

impl Game {
    pub fn new(rules: Rules, names: &[String], seed: &str) -> Result<Game, String> {
        let map = Map::generate(&rules, names.len(), seed)?;
        let default = &rules.home.default_type;
        let default = rules.civ_type(default).ok_or(format!("no civ type is called {default}"))?;
        Ok(Self::with_map(rules, map, &vec![default; names.len()], names, seed))
    }

    /// `types` are indexes into `Rules::civ_types`, one for each civ.
    pub fn with_map(rules: Rules, map: Map, types: &[usize], names: &[String], seed: &str) -> Game {
        let planets = map
            .planets
            .iter()
            .map(|_| Planet {
                owner: Owner::Free,
                population: 0,
                garrison_damage: 0,
                fortress_damage: 0,
            })
            .collect();
        let civs = names
            .iter()
            .enumerate()
            .map(|(i, name)| Civ::new(&rules, &map, map.homes[i], types[i], name.clone()));
        let mut game = Game {
            civs: civs.collect(),
            rules,
            map,
            seed: seed.to_string(),
            tick: 1,
            planets,
            news: vec![],
            ended: None,
        };
        for i in 0..game.civs.len() {
            let home = game.civs[i].home;
            game.planets[home].owner = Owner::Civ(i);
            game.planets[home].population = game.population_limit(home);
        }
        for i in 0..game.civs.len() {
            game.look(i);
            game.civs[i].score = game.score(i);
        }
        game
    }

    /// Starts a civ over as another type. Only for before the first tick.
    pub fn choose_type(&mut self, civ: usize, civ_type: usize) {
        assert!(self.tick == 1, "the match has started");
        let Civ { home, name, .. } = &self.civs[civ];
        self.civs[civ] = Civ::new(&self.rules, &self.map, *home, civ_type, name.clone());
        let home = self.civs[civ].home;
        self.planets[home].population = self.population_limit(home);
        self.look(civ);
        self.civs[civ].score = self.score(civ);
    }

    pub fn owned(&self, civ: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.planets.len()).filter(move |&p| self.planets[p].owner == Owner::Civ(civ))
    }

    pub fn alive(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.civs.len()).filter(|&c| self.civs[c].fallen.is_none())
    }

    pub fn status(&self, civ: usize) -> CivStatus {
        match (self.civs[civ].fallen, self.civs[civ].strikeback_ends) {
            (Some(_), _) => CivStatus::Fallen,
            (None, Some(_)) => CivStatus::Strikeback,
            (None, None) => CivStatus::Active,
        }
    }

    pub fn home_system(&self, civ: usize) -> usize {
        self.map.planets[self.civs[civ].home].system
    }

    /// The civ whose own homeworld this is, while it still holds it.
    fn held_home(&self, planet: usize) -> Option<&Civ> {
        match self.planets[planet].owner {
            Owner::Civ(c) if self.civs[c].home == planet => Some(&self.civs[c]),
            _ => None,
        }
    }

    /// The population limit before the owner's population bonus.
    fn base_limit(&self, planet: usize) -> i64 {
        let natural = self.map.planets[planet].yields * self.rules.galaxy.population_per_yield;
        let limit = self
            .held_home(planet)
            .map_or(natural, |civ| self.rules.civ_types[civ.civ_type].population);
        limit * MILLI
    }

    pub fn population_limit(&self, planet: usize) -> i64 {
        let invest = &self.rules.invest;
        let boost = match self.planets[planet].owner {
            Owner::Civ(c) => {
                bonus(self.civs[c].invested.population, invest.scale, invest.population_permille)
            }
            _ => 0,
        };
        boosted(self.base_limit(planet), boost)
    }

    pub fn planet_income(&self, planet: usize) -> i64 {
        let Owner::Civ(owner) = self.planets[planet].owner else { return 0 };
        let full = self.held_home(planet).map_or(self.map.planets[planet].yields * MILLI, |civ| {
            self.rules.civ_types[civ.civ_type].income_milli
        });
        let invest = &self.rules.invest;
        let boost = bonus(self.civs[owner].invested.economy, invest.scale, invest.economy_permille);
        let limit = self.base_limit(planet);
        mul_div(boosted(full, boost), self.planets[planet].population.min(limit), limit)
    }

    pub fn income(&self, civ: usize) -> i64 {
        self.owned(civ).map(|p| self.planet_income(p)).sum()
    }

    pub(crate) fn full_garrison(&self, planet: usize) -> i64 {
        let normal = permille(self.planets[planet].population, self.rules.combat.garrison_permille);
        match self.planets[planet].owner {
            Owner::Rebels => permille(normal, self.rules.stability.rebel_garrison_permille),
            _ => normal,
        }
    }

    pub fn garrison(&self, planet: usize) -> i64 {
        (self.full_garrison(planet) - self.planets[planet].garrison_damage).max(0)
    }

    pub(crate) fn full_fortress(&self, planet: usize) -> i64 {
        self.held_home(planet).map_or(0, |_| self.rules.combat.fortress * MILLI)
    }

    pub fn fortress(&self, planet: usize) -> i64 {
        (self.full_fortress(planet) - self.planets[planet].fortress_damage).max(0)
    }

    pub(crate) fn fighting_strength(&self, owner: Owner, strength: i64) -> i64 {
        let invest = &self.rules.invest;
        match owner {
            Owner::Civ(c) => boosted(
                strength,
                bonus(self.civs[c].invested.military, invest.scale, invest.military_permille),
            ),
            _ => strength,
        }
    }

    pub fn planets_supported(&self, civ: usize) -> i64 {
        let s = &self.rules.stability;
        let invested = self.civs[civ].invested.population;
        s.free_planets + (invested / s.invest_divisor).isqrt()
    }

    /// How long a lane takes this civ, given how long it takes without tech.
    pub fn lane_ticks(&self, civ: usize) -> impl Fn(u32) -> u32 {
        let invest = &self.rules.invest;
        let faster = bonus(self.civs[civ].invested.tech, invest.scale, invest.tech_speed_permille);
        move |ticks| {
            let millionths = reduced(ticks as i64 * 1_000_000, faster);
            (((millionths + 999_999) / 1_000_000) as u32).max(1)
        }
    }

    /// The chance of a mission succeeding, in permille.
    pub fn mission_odds(&self, civ: usize) -> i64 {
        let home = self.civs[civ].home;
        let others = || {
            let planets = &self.map.systems[self.home_system(civ)].planets;
            planets.iter().copied().filter(|&p| p != home)
        };
        let value = |p: usize| self.map.planets[p].yields;
        let total: i64 = others().map(value).sum();
        let held: i64 =
            others().filter(|&p| self.planets[p].owner == Owner::Civ(civ)).map(value).sum();
        let m = &self.rules.mission;
        let invest = &self.rules.invest;
        let safer = bonus(self.civs[civ].invested.tech, invest.scale, invest.tech_failure_permille);
        // In millionths, so that only the final result is rounded.
        let gained = mul_div((m.full_home_permille - m.base_permille) * MILLI, held, total.max(1));
        let failure = reduced((MILLI - m.base_permille) * MILLI - gained, safer);
        MILLI - failure / MILLI
    }

    pub fn territory(&self, civ: usize) -> i64 {
        self.owned(civ).map(|p| self.map.planets[p].yields).sum()
    }

    /// CivScore, in milli.
    pub fn score(&self, civ: usize) -> i64 {
        let w = &self.rules.score;
        let all: i64 = self.map.planets.iter().map(|p| p.yields).sum();
        let part = |x: i64, half: i64| mul_div(MILLI * MILLI, x, x + half);

        let fleets: i64 = self.civs[civ].fleets.values().map(|f| f.strength).sum();
        let garrisons: i64 = self.owned(civ).map(|p| self.garrison(p)).sum();
        let strength = self.fighting_strength(Owner::Civ(civ), fleets + garrisons);
        let population: i64 = self.owned(civ).map(|p| self.planets[p].population).sum();

        let territory = mul_div(MILLI * MILLI, self.territory(civ) * self.civs.len() as i64, all);
        (territory * w.territory_permille
            + part(strength, w.military_half * MILLI) * w.military_permille
            + part(self.income(civ), w.economy_half_milli) * w.economy_permille
            + part(population, w.population_half * MILLI) * w.population_permille)
            / MILLI
    }

    /// Survivors by score, then fallen civs with the last to fall first.
    pub fn standings(&self) -> Vec<Standing> {
        let mut order: Vec<usize> = (0..self.civs.len()).collect();
        let strength = |c: usize| self.civs[c].fleets.values().map(|f| f.strength).sum::<i64>();
        order.sort_by_key(|&c| {
            let civ = &self.civs[c];
            let fell = std::cmp::Reverse(civ.fallen.unwrap_or(u32::MAX));
            (fell, -civ.score, -self.territory(c), -strength(c), civ.name.clone())
        });
        order
            .into_iter()
            .enumerate()
            .map(|(i, c)| Standing {
                rank: i + 1,
                civ: c,
                name: self.civs[c].name.clone(),
                score: self.civs[c].score,
                territory: self.territory(c),
                planets: self.owned(c).count(),
                fallen: self.civs[c].fallen,
            })
            .collect()
    }

    /// A hash of everything that can change during a match.
    pub fn fingerprint(&self) -> String {
        let state = serde_json::to_vec(self).expect("the state is always serializable");
        blake3::hash(&state).to_hex().to_string()
    }
}
