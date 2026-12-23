use sim::map::Map;
use sim::rules::Rules;
use std::collections::{BTreeMap, BTreeSet};

fn rules() -> Rules {
    Rules::from_toml(include_str!("../../../config/rules.toml")).unwrap()
}

/// 200 maps across the smallest, typical and largest matches.
fn maps() -> Vec<(usize, Map)> {
    let rules = rules();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|w| {
                let rules = &rules;
                scope.spawn(move || {
                    (0..200)
                        .filter(|i| i % 4 == w)
                        .map(|i| {
                            let civs = [8, 12, 16, 20, 5][i / 4 % 5];
                            (civs, Map::generate(rules, civs, &format!("seed {i}")).unwrap())
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    })
}

#[test]
fn two_hundred_maps_pass_every_fairness_check() {
    let mut counts = BTreeMap::new();
    let mut ticks = BTreeMap::new();
    let mut home_counts = BTreeSet::new();
    for (civs, map) in maps() {
        assert_eq!(map.systems.len(), civs * 10);
        assert_eq!(map.homes.len(), civs);
        let yield_of = |s: usize| -> i64 {
            map.systems[s].planets.iter().map(|&p| map.planets[p].yields).sum()
        };

        let homes: Vec<usize> = map.homes.iter().map(|&p| map.planets[p].system).collect();
        let mut nearby = vec![];
        for (civ, &home) in homes.iter().enumerate() {
            assert_eq!(map.planets[map.homes[civ]].yields, 14);
            assert_eq!(yield_of(home), 42, "equal home systems");
            assert!(map.systems[home].planets.iter().all(|&p| map.planets[p].yields >= 3));
            let hops = map.hops_from(home);
            assert!(hops.iter().all(|&h| h != u32::MAX), "every system is reachable");
            assert!(homes.iter().all(|&h| h == home || hops[h] >= 4), "homes 4 lanes apart");
            nearby.push((0..hops.len()).filter(|&s| hops[s] <= 3).map(yield_of).sum::<i64>());
        }
        let total: i64 = nearby.iter().sum();
        for n in nearby {
            let off = (n * civs as i64 - total).abs() * 1000;
            assert!(off <= total * 100, "within 10% of the average");
        }

        for (s, system) in map.systems.iter().enumerate() {
            assert!((2..=8).contains(&system.planets.len()));
            *counts.entry(system.planets.len()).or_insert(0) += 1;
            if homes.contains(&s) {
                home_counts.insert(system.planets.len());
            }
        }
        for lane in &map.lanes {
            assert!((1..=8).contains(&lane.ticks) && lane.a != lane.b);
            *ticks.entry(lane.ticks).or_insert(0) += 1;
        }
        let mut dealt = vec![0; 5];
        map.civ_types.iter().for_each(|&t| dealt[t] += 1);
        assert!(dealt.iter().max().unwrap() - dealt.iter().min().unwrap() <= 1, "{dealt:?}");
    }
    assert_eq!(home_counts, (2..=8).collect(), "home systems come in every size");
    let all: usize = counts.values().sum();
    let middle = counts[&4] + counts[&5] + counts[&6];
    assert!((65..=75).contains(&(middle * 100 / all)), "about 70% have 4 to 6: {counts:?}");
    assert_eq!(ticks.iter().max_by_key(|t| t.1).unwrap().0, &2, "usually 2 ticks: {ticks:?}");
}

#[test]
fn the_same_seed_gives_the_same_map_and_another_seed_does_not() {
    let make = |seed| Map::generate(&rules(), 8, seed).unwrap();
    assert_eq!(make("a"), make("a"));
    assert_ne!(make("a"), make("b"));
}
