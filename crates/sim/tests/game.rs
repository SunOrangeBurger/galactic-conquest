//! Every rule of the game, on a small hand-made galaxy.

use contract::{NewsType, Order, OrderError, ParsedOrder, Track, Unit};
use serde_json::{json, Value};
use sim::game::*;
use sim::map::*;
use sim::rules::Rules;
use std::collections::BTreeMap;

const WARLORD: usize = 0;
const INDUSTRIALIST: usize = 1;
const BALANCED: usize = 4;

fn rules() -> Rules {
    Rules::from_toml(include_str!("../../../config/rules.toml")).unwrap()
}

/// Six systems in a row, two ticks apart:
///
///   S0: civ 0's home  planets 0 (homeworld), 1 (yield 8), 2 (yield 20)
///   S1..S4            planets 3 to 6, yield 10 each
///   S5: civ 1's home  planets 7 (homeworld), 8 (yield 28)
///
/// Every civ starts with war fleet 0 and scout 1.
fn game_with(types: [usize; 2], edit: impl Fn(&mut Rules)) -> Game {
    let mut rules = rules();
    // The sums in these tests use round numbers, so that tuning can't break them.
    rules.growth.per_tick_permille = 50;
    rules.combat.defender_bonus_permille = 250;
    rules.stability.invest_divisor = 2;
    edit(&mut rules);
    let yields = [vec![14, 8, 20], vec![10], vec![10], vec![10], vec![10], vec![14, 28]];
    let mut map = Map {
        systems: vec![],
        planets: vec![],
        lanes: (0..5).map(|a| Lane { a, b: a + 1, ticks: 2, nebula: false }).collect(),
        hazards: vec![],
        core_radius: 0,
        homes: vec![0, 7],
    };
    for (s, yields) in yields.iter().enumerate() {
        let first = map.planets.len();
        map.planets.extend(yields.iter().map(|&y| PlanetSite { system: s, yields: y }));
        map.systems.push(System {
            position: Point { x: s as i32, y: 0 },
            arm: 0,
            planets: (first..map.planets.len()).collect(),
            lanes: (0..5).filter(|&l| l == s || l + 1 == s).collect(),
        });
    }
    Game::with_map(rules, map, &types, &["ann".into(), "bob".into()], "secret")
}

fn game() -> Game {
    game_with([BALANCED, BALANCED], |_| {})
}

fn step(game: &mut Game, orders: &[(usize, Order)]) -> Vec<Event> {
    let mut all: BTreeMap<usize, Vec<ParsedOrder>> = BTreeMap::new();
    for (civ, order) in orders {
        all.entry(*civ).or_default().push(Ok(order.clone()));
    }
    game.step(&all)
}

fn wait(game: &mut Game, ticks: usize) {
    for _ in 0..ticks {
        step(game, &[]);
    }
}

fn codes(game: &Game, civ: usize, orders: &[Order]) -> Vec<Option<OrderError>> {
    let orders: Vec<ParsedOrder> = orders.iter().cloned().map(Ok).collect();
    game.check(civ, &orders).0.iter().map(|s| s.code).collect()
}

fn give(game: &mut Game, civ: usize, planet: usize) {
    game.planets[planet].owner = Owner::Civ(civ);
    game.planets[planet].population = game.population_limit(planet);
}

/// Puts a war fleet somewhere without the trip.
fn place(game: &mut Game, civ: usize, id: u32, system: usize, strength: i64) {
    let mut fleet = game.civs[civ].fleets[&0].clone();
    (fleet.system, fleet.strength) = (system, strength * 1000);
    game.civs[civ].fleets.insert(id, fleet);
    game.civs[civ].next_fleet = game.civs[civ].next_fleet.max(id + 1);
}

/// Lets agents see the results of `give` and `place`.
fn settle(game: &mut Game) {
    step(game, &[]);
}

fn view(game: &Game, civ: usize) -> Value {
    serde_json::to_value(game.view(civ)).unwrap()
}

fn planet(view: &Value, id: &str) -> Value {
    let planets = view["planets"].as_array().unwrap();
    planets.iter().find(|p| p["id"] == id).cloned().unwrap_or(Value::Null)
}

fn close(milli: i64, units: f64, tolerance: f64) {
    let actual = milli as f64 / 1000.0;
    assert!((actual - units).abs() <= tolerance, "{actual} should be about {units}");
}

// --- Civilizations and scoring

#[test]
fn every_type_starts_with_the_same_score() {
    let names: Vec<String> = (0..10).map(|i| format!("team_{i}")).collect();
    let mut game = Game::new(rules(), &names, "x").unwrap();
    (0..10).for_each(|civ| game.choose_type(civ, civ % 5));
    let scores: Vec<i64> = game.civs.iter().map(|c| c.score).collect();
    let spread = scores.iter().max().unwrap() - scores.iter().min().unwrap();
    assert!(spread <= 50, "within 0.05 of each other: {scores:?}");
    close(scores[0], 87.0, 6.0);
}

#[test]
fn the_income_example_in_the_spec_adds_up() {
    let mut game = game_with([INDUSTRIALIST, BALANCED], |_| {});
    give(&mut game, 0, 1);
    game.planets[1].population = 364_000;
    assert_eq!(game.income(0), 31_200);
    assert_eq!(game.garrison(1), 18_200);
}

#[test]
fn a_team_can_choose_its_type_before_the_first_tick() {
    let mut game = game_with([BALANCED, BALANCED], |_| {});
    game.choose_type(0, INDUSTRIALIST);
    game.choose_type(0, WARLORD);
    game.choose_type(1, INDUSTRIALIST);
    let dealt = game_with([WARLORD, INDUSTRIALIST], |_| {});
    assert_eq!(game.fingerprint(), dealt.fingerprint());
    assert_eq!(view(&game, 0)["you"]["type"], "warlord");
}

#[test]
fn a_team_that_does_not_choose_is_balanced() {
    let names: Vec<String> = (0..7).map(|i| format!("team_{i}")).collect();
    let game = Game::new(rules(), &names, "x").unwrap();
    assert!(game.civs.iter().all(|c| c.civ_type == BALANCED));
}

// --- Economy

#[test]
fn a_colony_starts_at_a_fifth_and_is_full_after_16_ticks() {
    let mut game = game();
    step(&mut game, &[(0, Order::Survey { fleet: 1, planet: 1 })]);
    let before = game.civs[0].credits;
    let events = step(&mut game, &[(0, Order::Colonize { fleet: 0, planet: 1 })]);
    assert!(events.contains(&Event::Colonized { civ: 0, planet: 1 }));
    assert_eq!(game.planets[1].owner, Owner::Civ(0));
    assert!(game.civs[0].credits < before - 150_000 + 20_000, "paid for it");
    // 20% on arrival, plus the first tick's growth.
    assert_eq!(game.planets[1].population, 140_000);
    wait(&mut game, 14);
    assert!(game.planets[1].population < 560_000);
    wait(&mut game, 1);
    assert_eq!(game.planets[1].population, 560_000);
}

#[test]
fn investments_raise_income_from_the_next_tick() {
    let mut game = game();
    game.civs[0].credits = 3_000_000;
    step(&mut game, &[(0, Order::Invest { track: Track::Economy, amount: 3000 })]);
    assert_eq!(game.civs[0].credits, 14_000, "this tick still paid the old income");
    close(game.income(0), 14.0 * (1.0 + 0.5 * 0.63212), 0.01);
}

#[test]
fn ships_appear_a_tick_later_and_join_the_waiting_fleet() {
    let mut game = game();
    let build = |unit, quantity| Order::Build { planet: 0, unit, quantity };
    step(&mut game, &[(0, build(Unit::Warship, 10)), (0, build(Unit::Scout, 2))]);
    assert_eq!(game.civs[0].fleets.len(), 2);
    assert_eq!(game.civs[0].credits, (300 - 50 - 80 + 14) * 1000);
    wait(&mut game, 1);
    assert_eq!(game.civs[0].fleets.len(), 4);
    assert_eq!(game.civs[0].fleets[&0].strength, 1_360_000);
}

#[test]
fn an_unaffordable_order_is_skipped_and_later_ones_still_work() {
    let game = game();
    let invest = |amount| Order::Invest { track: Track::Tech, amount };
    assert_eq!(
        codes(&game, 0, &[invest(200), invest(200), invest(100), invest(1)]),
        [None, Some(OrderError::InsufficientCredits), None, Some(OrderError::InsufficientCredits)]
    );
}

// --- Orders

#[test]
fn a_fleet_takes_one_order_and_a_civ_takes_200() {
    let mut game = game();
    game.civs[0].credits = 1_000_000;
    let survey = |planet| Order::Survey { fleet: 1, planet };
    assert_eq!(
        codes(&game, 0, &[survey(1), survey(2)]),
        [None, Some(OrderError::ConflictingOrders)]
    );
    let many = vec![Order::Invest { track: Track::Tech, amount: 1 }; 201];
    let codes = codes(&game, 0, &many);
    assert_eq!((codes[199], codes[200]), (None, Some(OrderError::TooManyActions)));
}

#[test]
fn hidden_and_missing_targets_look_the_same() {
    let game = game();
    let attack = |planet| Order::Attack { fleet: 0, planet };
    let go = |system| Order::Move { fleet: 0, system };
    let build = |planet| Order::Build { planet, unit: Unit::Scout, quantity: 1 };
    let hidden = Some(OrderError::NotVisible);
    for order in [attack(7), attack(999), go(5), go(999), build(7), build(999)] {
        assert_eq!(codes(&game, 0, std::slice::from_ref(&order)), [hidden], "{order:?}");
    }
    let unknown = Order::Move { fleet: 77, system: 1 };
    assert_eq!(codes(&game, 0, &[unknown]), [Some(OrderError::FleetUnavailable)]);
}

#[test]
fn planets_must_be_surveyed_and_free_to_colonize() {
    let mut game = game();
    let colonize = |fleet, planet| Order::Colonize { fleet, planet };
    assert_eq!(codes(&game, 0, &[colonize(0, 1)]), [Some(OrderError::NotSurveyed)]);
    assert_eq!(codes(&game, 0, &[colonize(0, 0)]), [Some(OrderError::InvalidTarget)]);
    step(&mut game, &[(0, Order::Survey { fleet: 1, planet: 1 })]);
    assert_eq!(codes(&game, 0, &[colonize(1, 1)]), [Some(OrderError::FleetUnavailable)]);
    assert_eq!(codes(&game, 0, &[colonize(0, 1)]), [None]);
}

// --- Missions and travel

fn survey_home(game: &mut Game) {
    for planet in [1, 2] {
        step(game, &[(0, Order::Survey { fleet: 1, planet })]);
    }
}

#[test]
fn missions_wait_for_the_home_survey_and_only_go_one_lane() {
    let mut game = game();
    let mission = |system| Order::LaunchMission { fleet: 1, system };
    assert_eq!(codes(&game, 0, &[mission(1)]), [Some(OrderError::HomeNotSurveyed)]);
    survey_home(&mut game);
    assert_eq!(codes(&game, 0, &[mission(1)]), [None]);
    assert_eq!(codes(&game, 0, &[mission(0)]), [Some(OrderError::AlreadyCharted)]);
    assert_eq!(codes(&game, 0, &[mission(2)]), [Some(OrderError::NotVisible)]);
    let go = Order::Move { fleet: 1, system: 1 };
    assert_eq!(codes(&game, 0, &[go]), [Some(OrderError::NotCharted)]);
}

#[test]
fn colonizing_the_home_system_improves_the_odds() {
    let mut game = game();
    assert_eq!(game.mission_odds(0), 500);
    give(&mut game, 0, 1);
    assert_eq!(game.mission_odds(0), 629, "8 of 28, as in the spec's example");
    give(&mut game, 0, 2);
    assert_eq!(game.mission_odds(0), 950);
    game.civs[0].invested.tech = 1_000_000;
    assert_eq!(game.mission_odds(0), 975, "tech can halve the risk");
}

#[test]
fn a_mission_charts_the_system_or_loses_the_ship() {
    for (odds, success) in [(1000, true), (0, false)] {
        let mut game = game_with([BALANCED, BALANCED], |r| r.mission.base_permille = odds);
        survey_home(&mut game);
        let credits = game.civs[0].credits;
        step(&mut game, &[(0, Order::LaunchMission { fleet: 1, system: 1 })]);
        assert_eq!(game.civs[0].credits, credits - 100_000 + 14_000);
        assert_eq!(game.civs[0].fleets.len(), 2, "still on its way");
        let events = step(&mut game, &[]);
        let won = events.contains(&Event::MissionSucceeded { civ: 0, fleet: 1, system: 1 });
        let lost = events.contains(&Event::MissionFailed { civ: 0, fleet: 1, system: 1 });
        assert_eq!((won, lost), (success, !success));
        assert_eq!(game.civs[0].charted.contains(&1), success);
        assert_eq!(game.civs[0].fleets.contains_key(&1), success);
        assert_eq!(planet(&view(&game, 0), "P4")["yield"].as_i64(), success.then_some(10));
    }
}

#[test]
fn long_moves_stop_briefly_in_each_system_and_lose_no_time() {
    let mut game = game();
    game.civs[0].charted.extend([1, 2]);
    step(&mut game, &[(0, Order::Move { fleet: 0, system: 2 })]);
    assert_eq!(view(&game, 0)["fleets"][0]["system"], Value::Null);
    assert_eq!(view(&game, 0)["fleets"][0]["in_transit"]["arrives_tick"], 3);
    step(&mut game, &[]);
    assert_eq!(view(&game, 0)["fleets"][0]["system"], "S2");
    wait(&mut game, 2);
    let fleet = &view(&game, 0)["fleets"][0];
    assert_eq!((&fleet["system"], &fleet["destination"]), (&json!("S3"), &Value::Null));
}

#[test]
fn nebula_lanes_wear_fleets_down() {
    let mut game = game();
    game.map.lanes[0].nebula = true;
    game.civs[0].charted.insert(1);
    step(&mut game, &[(0, Order::Move { fleet: 0, system: 1 })]);
    wait(&mut game, 1);
    assert_eq!(game.civs[0].fleets[&0].strength, 1_350_000 * 95 / 100 * 95 / 100);
}

// --- Fog of war

#[test]
fn agents_only_see_where_they_are() {
    let mut game = game();
    let start = view(&game, 0);
    assert_eq!(start["planets"].as_array().unwrap().len(), 3);
    assert_eq!(planet(&start, "P2"), json!({"id": "P2", "system": "S1", "surveyed": false}));
    let systems: Vec<_> = start["systems"].as_array().unwrap().iter().map(|s| &s["id"]).collect();
    assert_eq!(systems, ["S1", "S2"]);
    assert!(!start.to_string().contains("bob"));

    // Bob's fleet turns up at S4, first unseen, then in front of Ann's scout.
    place(&mut game, 1, 0, 3, 500);
    settle(&mut game);
    assert_eq!(view(&game, 0)["rival_fleets"], json!([]));
    game.civs[0].fleets.get_mut(&1).unwrap().system = 3;
    settle(&mut game);
    let seen = view(&game, 0)["rival_fleets"][0].clone();
    assert_eq!(seen, json!({"owner": "bob", "kind": "war", "strength": 500, "system": "S4"}));

    // The scout leaves, so the report gets old.
    game.civs[0].fleets.get_mut(&1).unwrap().system = 0;
    give(&mut game, 1, 5);
    settle(&mut game);
    let remembered = planet(&view(&game, 0), "P6");
    assert_eq!((&remembered["owner"], &remembered["seen_tick"]), (&Value::Null, &json!(3)));
}

#[test]
fn tech_extends_what_scouts_see() {
    let mut game = game();
    game.civs[0].fleets.get_mut(&1).unwrap().system = 2;
    for (tech, seen) in [(0, vec![3]), (2_100, vec![3, 4, 5]), (7_000, vec![3, 4, 5, 6])] {
        let mut game = game.clone();
        game.civs[0].invested.tech = tech;
        settle(&mut game);
        let view = view(&game, 0);
        for p in 4..8 {
            let visible = planet(&view, &format!("P{}", p + 1)) != Value::Null;
            assert_eq!(visible, seen.contains(&p) || p == 4, "tech {tech}, planet {p}");
        }
    }
}

// --- Combat

#[test]
fn an_attack_beats_a_garrison_and_halves_the_population() {
    let mut game = game();
    give(&mut game, 1, 5);
    place(&mut game, 0, 5, 3, 200);
    settle(&mut game);
    let events = step(&mut game, &[(0, Order::Attack { fleet: 5, planet: 5 })]);
    let Event::Battle { captured: true, winner: Some(Owner::Civ(0)), .. } = events[0] else {
        panic!("{events:?}")
    };
    // 700 people make a garrison of 35, worth 43.75 with the defender's bonus.
    let left = (200f64.powf(1.5) - 43.75f64.powf(1.5)).powf(2.0 / 3.0);
    close(game.civs[0].fleets[&5].strength, left, 0.5);
    assert_eq!(game.planets[5].owner, Owner::Civ(0));
    assert_eq!(game.planets[5].population, 350_000 + 35_000, "half, plus a tick of growth");
}

#[test]
fn defending_fleets_join_in_and_losers_are_destroyed() {
    let mut game = game();
    give(&mut game, 1, 5);
    place(&mut game, 0, 5, 3, 1000);
    place(&mut game, 1, 5, 3, 1000);
    settle(&mut game);
    step(&mut game, &[(0, Order::Attack { fleet: 5, planet: 5 })]);
    assert!(!game.civs[0].fleets.contains_key(&5));
    assert_eq!(game.planets[5].owner, Owner::Civ(1));
    let left = game.civs[1].fleets[&5].strength;
    assert!((1..1_000_000).contains(&left), "the winner takes losses: {left}");
    assert!(game.planets[5].garrison_damage > 0);
}

#[test]
fn defenders_split_up_when_several_planets_are_attacked() {
    let mut game = game();
    give(&mut game, 1, 8);
    game.civs[1].fleets.get_mut(&0).unwrap().strength = 1_000_000;
    game.rules.combat.fortress = 0;
    place(&mut game, 0, 5, 5, 3000);
    place(&mut game, 0, 6, 5, 3000);
    settle(&mut game);
    let attack = |fleet, planet| (0, Order::Attack { fleet, planet });
    let events = step(&mut game, &[attack(5, 7), attack(6, 8)]);
    let defence = |event: &Event| match event {
        Event::Battle { sides, .. } => sides.last().unwrap().before,
        _ => panic!("{event:?}"),
    };
    // Half the fleet each, plus garrisons of 150 and 98, all with 25% extra.
    assert_eq!(defence(&events[0]), (500 + 150) * 1250);
    assert_eq!(defence(&events[1]), (500 + 98) * 1250);
}

#[test]
fn the_fortress_only_helps_the_original_owner() {
    let mut game = game();
    assert_eq!(game.fortress(0), 2_000_000);
    give(&mut game, 1, 0);
    assert_eq!(game.fortress(0), 0);
    assert_eq!(game.population_limit(0), 980_000, "and nor does the bigger population");
}

#[test]
fn damaged_garrisons_regrow_by_a_fifth_each_tick() {
    let mut game = game();
    game.planets[0].garrison_damage = 150_000;
    wait(&mut game, 1);
    assert_eq!(game.garrison(0), 30_000);
    wait(&mut game, 4);
    assert_eq!(game.garrison(0), 150_000);
}

#[test]
fn an_unescorted_scout_dies_when_a_rival_wins_nearby() {
    let mut game = game();
    give(&mut game, 1, 5);
    game.civs[1].fleets.get_mut(&1).unwrap().system = 3;
    place(&mut game, 0, 5, 3, 500);
    settle(&mut game);
    step(&mut game, &[(0, Order::Attack { fleet: 5, planet: 5 })]);
    assert!(!game.civs[1].fleets.contains_key(&1));
}

#[test]
fn rival_claims_are_settled_by_battle_and_only_the_winner_pays() {
    for (bob, winner) in [(1500, Owner::Civ(0)), (2000, Owner::Free)] {
        let mut game = game();
        place(&mut game, 0, 5, 3, 2000);
        place(&mut game, 1, 5, 3, bob);
        settle(&mut game);
        let claim = |civ| (civ, Order::Colonize { fleet: 5, planet: 5 });
        step(&mut game, &[claim(0), claim(1)]);
        assert_eq!(game.planets[5].owner, winner);
        assert_eq!(game.civs[1].credits, 328_000, "the loser pays nothing");
        assert!(!game.civs[1].fleets.contains_key(&5));
        if winner == Owner::Free {
            assert_eq!(game.civs[0].credits, 328_000);
            assert!(!game.civs[0].fleets.contains_key(&5), "a tie destroys both");
        } else {
            close(game.civs[0].fleets[&5].strength, 994.0, 5.0);
        }
    }
}

// --- Losing a homeworld

/// Bob takes Ann's homeworld on tick 2.
fn captured() -> Game {
    let mut game = game();
    give(&mut game, 0, 1);
    game.civs[0].fleets.get_mut(&0).unwrap().system = 2;
    place(&mut game, 1, 5, 0, 9000);
    settle(&mut game);
    let events = step(&mut game, &[(1, Order::Attack { fleet: 5, planet: 0 })]);
    assert!(events.contains(&Event::News { kind: NewsType::HomeworldCaptured, civ: 0 }));
    assert_eq!(game.civs[0].strikeback_ends, Some(32));
    game
}

#[test]
fn the_news_names_who_captured_a_homeworld() {
    let mut game = captured();
    for civ in 0..2 {
        let expected = json!([
            {"tick": 2, "type": "homeworld_captured", "civ": "ann", "by": "bob"}
        ]);
        assert_eq!(view(&game, civ)["news"], expected);
    }
    // The planet changing hands again doesn't rewrite the news.
    game.planets[0].owner = Owner::Civ(0);
    settle(&mut game);
    let news = view(&game, 1)["news"].clone();
    assert_eq!((&news[0]["by"], news[1].get("by")), (&json!("bob"), None));
}

#[test]
fn a_civ_falls_when_strikeback_runs_out() {
    let mut game = captured();
    game.civs[1].home = 7;
    game.rules.clock.ticks = 100;
    while game.tick < 32 {
        settle(&mut game);
    }
    assert_eq!(game.civs[0].fallen, None, "it has until the end of tick 32");
    settle(&mut game);
    assert_eq!(game.civs[0].fallen, Some(32));
    assert_eq!(game.planets[1].owner, Owner::Free, "its other planets are free");
    assert_eq!(game.planets[0].owner, Owner::Civ(1), "the conqueror keeps the homeworld");
    assert!(game.civs[0].fleets.is_empty() && game.civs[0].credits == 0);
    assert_eq!(game.ended, Some(Ending::LastStanding));
    assert_eq!(game.standings()[0].name, "bob");
}

#[test]
fn retaking_the_homeworld_in_time_saves_the_civ() {
    let mut game = captured();
    game.civs[1].fleets.clear();
    place(&mut game, 0, 9, 0, 5000);
    settle(&mut game);
    let events = step(&mut game, &[(0, Order::Attack { fleet: 9, planet: 0 })]);
    assert!(events.contains(&Event::News { kind: NewsType::HomeworldRetaken, civ: 0 }));
    assert_eq!(game.civs[0].strikeback_ends, None);
    wait(&mut game, 40);
    assert_eq!(game.civs[0].fallen, None);
}

#[test]
fn the_retaliation_broadcast_needs_tech_and_a_lost_homeworld() {
    let mut safe = game();
    let broadcast = [Order::Broadcast];
    assert_eq!(codes(&safe, 0, &broadcast), [Some(OrderError::BroadcastLocked)]);
    safe.civs[0].invested.tech = 5000;
    assert_eq!(codes(&safe, 0, &broadcast), [Some(OrderError::NotInStrikeback)]);

    let mut game = captured();
    game.civs[0].invested.tech = 5000;
    assert!(!game.civs[1].charted.contains(&3));
    step(&mut game, &[(0, Order::Broadcast)]);
    assert!((0..=5).all(|s| game.civs[1].charted.contains(&s)), "the whole route is charted");
    let news = view(&game, 1)["news"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((&news["type"], &news["planet"]), (&json!("retaliation_broadcast"), &json!("P1")));
    assert_eq!(codes(&game, 0, &broadcast), [Some(OrderError::AlreadyUsed)]);
}

// --- Stability

#[test]
fn an_overgrown_empire_splits_and_an_invested_one_does_not() {
    for invested in [0, 3528] {
        let mut game = game_with([BALANCED, BALANCED], |r| {
            r.stability.free_planets = 0;
            r.stability.loss_per_planet = 30;
        });
        game.civs[0].invested.population = invested;
        for p in [1, 2, 3, 4, 5] {
            give(&mut game, 0, p);
        }
        // 24 ticks to fall below 300, then 20 in a row to split.
        let events: Vec<Event> = (0..43).flat_map(|_| step(&mut game, &[])).collect();
        let split = events.contains(&Event::Rebelled { civ: 0, planets: vec![5] });
        assert_eq!(split, invested == 0);
        if split {
            assert_eq!(game.planets[5].owner, Owner::Rebels, "the farthest goes first");
            assert_eq!(game.civs[0].stability, 500);
            assert_eq!(game.garrison(5), 70_000, "twice a normal garrison of 35");
            assert!(events.contains(&Event::News { kind: NewsType::CivilWar, civ: 0 }));
        }
    }
}

#[test]
fn support_grows_as_in_the_spec_table() {
    let mut game = game();
    game.rules = rules();
    for (invested, planets) in [(0, 8), (8670, 25), (52_920, 50), (253_920, 100), (1_756_920, 250)]
    {
        game.civs[0].invested.population = invested;
        assert_eq!(game.planets_supported(0), planets);
    }
}

// --- The end

#[test]
fn owning_every_planet_ends_the_match_at_once() {
    let mut game = game();
    for p in 0..9 {
        give(&mut game, 1, p);
    }
    settle(&mut game);
    assert_eq!(game.ended, Some(Ending::FullControl));
    assert_eq!(game.civs[0].fallen, Some(1), "no chance left to retake the homeworld");
}

#[test]
fn the_clock_ends_the_match_and_the_best_score_wins() {
    let mut game = game_with([WARLORD, BALANCED], |r| r.clock.ticks = 5);
    give(&mut game, 1, 5);
    wait(&mut game, 5);
    assert_eq!(game.ended, Some(Ending::Clock));
    assert_eq!(game.standings()[0].name, "bob");
    let tick = game.tick;
    assert!(step(&mut game, &[]).is_empty());
    assert_eq!(game.tick, tick, "nothing happens after the end");
}

// --- The dashboard's feed

#[test]
fn spectators_see_everything_that_happened_in_a_tick() {
    let start = serde_json::to_value(game().spectate_tick(&[])).unwrap();
    assert_eq!((&start["tick"], &start["state"]), (&json!(0), &json!("running")));

    let mut game = game();
    give(&mut game, 0, 1);
    game.civs[0].charted.insert(1);
    place(&mut game, 1, 5, 0, 9000);
    settle(&mut game);
    let events = step(
        &mut game,
        &[(0, Order::Move { fleet: 1, system: 1 }), (1, Order::Attack { fleet: 5, planet: 0 })],
    );
    let map = serde_json::to_value(game.spectate_map()).unwrap();
    assert_eq!(
        map["planets"][0],
        json!({
            "id": "P1", "system": "S1", "yield": 14, "homeworld_of": "ann"
        })
    );

    let tick = serde_json::to_value(game.spectate_tick(&events)).unwrap();
    assert_eq!(tick["tick"], 2);
    assert_eq!(tick["planets"][0]["owner"], "bob");
    let ann = tick["civs"].as_array().unwrap().iter().find(|c| c["id"] == "ann").unwrap();
    assert_eq!(
        (&ann["status"], &ann["strikeback_ends_tick"], &ann["homeworld_owner"]),
        (&json!("strikeback"), &json!(32), &json!("bob"))
    );
    assert_eq!(
        tick["fleets"][0],
        json!({
            "id": "F2", "owner": "ann", "kind": "scout", "strength": 0, "system": null,
            "from": "S1", "to": "S2", "departed_tick": 1, "arrives_tick": 3
        })
    );
    let events = tick["events"].as_array().unwrap();
    assert_eq!(events[0]["type"], "battle");
    assert_eq!((&events[0]["winner"], &events[0]["captured"]), (&json!("bob"), &json!(true)));
    assert_eq!(
        events[1],
        json!({
            "tick": 2, "system": "S1", "type": "homeworld_captured", "civ": "ann", "by": "bob"
        })
    );
}

#[test]
fn a_civ_always_learns_that_it_lost_a_planet() {
    let mut game = game();
    give(&mut game, 0, 5);
    place(&mut game, 1, 5, 3, 500);
    settle(&mut game);
    step(&mut game, &[(1, Order::Attack { fleet: 5, planet: 5 })]);
    assert_eq!(planet(&view(&game, 0), "P6")["owner"], "bob", "Ann has nothing left there");
    settle(&mut game);
    let lost = planet(&view(&game, 0), "P6");
    assert_eq!((&lost["owner"], &lost["seen_tick"]), (&json!("bob"), &json!(3)));
}
