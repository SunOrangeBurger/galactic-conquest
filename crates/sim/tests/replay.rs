//! Whole matches on real maps, played with random orders.

use contract::{parse_order, ParsedOrder};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde_json::{json, Value};
use sim::game::{Game, Owner};
use sim::rules::Rules;
use std::collections::{BTreeMap, BTreeSet};

/// Mostly sensible orders, chosen only from what the agent can see.
fn random_orders(view: &Value, rng: &mut StdRng) -> Vec<ParsedOrder> {
    let list = |name: &str| view[name].as_array().unwrap().clone();
    let any = |items: &[Value], rng: &mut StdRng| items.choose(rng).map(|i| i["id"].clone());
    let (planets, systems) = (list("planets"), list("systems"));
    let mut orders = vec![];
    for fleet in list("fleets") {
        let nearby: Vec<Value> =
            planets.iter().filter(|p| p["system"] == fleet["system"]).cloned().collect();
        let kinds = ["move", "launch_mission", "survey", "colonize", "attack", "attack"];
        orders.push(json!({
            "type": kinds.choose(rng), "fleet": fleet["id"],
            "system": any(&systems, rng), "planet": any(&nearby, rng),
        }));
    }
    let tracks = ["military", "economy", "population", "tech"];
    orders.push(json!({"type": "invest", "track": tracks.choose(rng), "amount": 20}));
    orders.push(json!({"type": "broadcast"}));
    let unit = if rng.gen_bool(0.2) { "scout" } else { "warship" };
    let quantity = rng.gen_range(1..80);
    let planet = any(&planets, rng);
    orders.push(json!({"type": "build", "planet": planet, "unit": unit, "quantity": quantity}));
    orders.iter().map(parse_order).collect()
}

#[test]
fn a_replay_matches_exactly_and_the_rules_always_hold() {
    let mut rules = Rules::from_toml(include_str!("../../../config/rules.toml")).unwrap();
    rules.clock.ticks = 400;
    rules.home.start_credits = 3000;
    rules.combat.fortress = 100; // so that homeworlds fall
    rules.invest.broadcast = 100;
    let names: Vec<String> = (0..8).map(|i| format!("team_{i}")).collect();
    let mut game = Game::new(rules, &names, "fuzz").unwrap();
    let mut replay = game.clone();
    let mut rng = StdRng::seed_from_u64(1);
    let mut seen = BTreeSet::new();

    while game.ended.is_none() {
        let orders: BTreeMap<usize, Vec<ParsedOrder>> = game
            .alive()
            .map(|c| {
                let view = serde_json::to_value(game.view(c)).unwrap();
                (c, random_orders(&view, &mut rng))
            })
            .collect();
        for event in game.step(&orders) {
            seen.insert(serde_json::to_value(&event).unwrap()["type"].as_str().unwrap().to_owned());
        }
        replay.step(&orders);
        assert_eq!(game.fingerprint(), replay.fingerprint(), "tick {}", game.tick);

        for (c, civ) in game.civs.iter().enumerate() {
            assert!(civ.credits >= 0 && (0..=1000).contains(&civ.stability));
            assert!(civ
                .fleets
                .values()
                .all(|f| (f.strength > 0) == (f.kind == contract::FleetKind::War)));
            let home_lost = game.planets[civ.home].owner != Owner::Civ(c);
            assert_eq!(home_lost, civ.strikeback_ends.is_some() || civ.fallen.is_some());
            if civ.fallen.is_some() {
                assert!(civ.fleets.is_empty() && game.owned(c).next().is_none());
            }
        }
        for p in 0..game.planets.len() {
            assert!((0..=game.population_limit(p)).contains(&game.planets[p].population));
        }
    }
    for kind in ["battle", "colonized", "mission_succeeded", "mission_failed", "surveyed", "news"] {
        assert!(seen.contains(kind), "the match had no {kind}: {seen:?}");
    }
}
