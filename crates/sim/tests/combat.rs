use sim::combat::resolve;
use sim::math::exp_curve;

fn units(v: &[i64]) -> Vec<i64> {
    v.iter().map(|s| s * 1000).collect()
}

#[test]
fn two_sided_battles_match_the_formula_within_one_percent() {
    for (w, l) in [(1300, 1250), (1500, 1250), (2000, 1500), (3000, 1250), (50_000, 10), (7, 6)] {
        let left = resolve(&units(&[w, l]), 1024);
        let formula = ((w as f64).powf(1.5) - (l as f64).powf(1.5)).powf(2.0 / 3.0) * 1000.0;
        assert_eq!(left[1], 0, "{w} v {l}: loser is destroyed");
        let error = (left[0] as f64 - formula).abs() / formula;
        assert!(error < 0.01, "{w} v {l}: got {}, formula {formula}", left[0]);
    }
}

#[test]
fn an_exact_tie_destroys_everyone() {
    assert_eq!(resolve(&units(&[900, 900]), 1024), vec![0, 0]);
    assert_eq!(resolve(&units(&[900, 100, 900]), 1024), vec![0, 0, 0]);
}

#[test]
fn a_three_way_battle_leaves_one_side_and_ignores_the_order_of_sides() {
    let a = resolve(&units(&[2000, 700, 600]), 1024);
    let b = resolve(&units(&[600, 2000, 700]), 1024);
    assert!(a[0] > 0 && a[1] == 0 && a[2] == 0, "{a:?}");
    assert_eq!((a[0], a[1], a[2]), (b[1], b[2], b[0]));
}

#[test]
fn an_undefended_side_costs_the_winner_nothing() {
    assert_eq!(resolve(&units(&[100, 0]), 1024), units(&[100, 0]));
    assert_eq!(resolve(&units(&[100]), 1024), units(&[100]));
}

#[test]
fn investment_curve_matches_one_minus_e_to_the_minus_x() {
    for invested in [0, 1, 100, 2100, 3000, 7000, 50_000, 10_000_000] {
        let exact = (1.0 - (-(invested as f64) / 3000.0).exp()) * 1e9;
        assert!((exp_curve(invested, 3000) as f64 - exact).abs() < 2.0, "{invested}");
    }
}
