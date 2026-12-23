//! Multi-sided Lanchester battles, worked out in small whole-number steps.

use crate::integer::integer_sqrt;

const FINE: i128 = 1_000_000_000; // extra precision on top of milli
const ONE: i128 = 1_000_000_000_000;

/// Fights every side against every other and returns what each has left.
/// Strengths are in milli. At most one side survives, and an exact tie for
/// strongest leaves nobody.
///
/// Per step, side i removes `h * sqrt(S_i)` strength, spread over its enemies
/// in proportion to their strength. The step that would destroy a side is cut
/// short, so nobody takes fire from a side that is already dead.
pub fn resolve(strengths: &[i64], steps: u32) -> Vec<i64> {
    let mut s: Vec<i128> = strengths.iter().map(|&x| x as i128 * FINE).collect();
    let total: i128 = s.iter().sum();
    // A battle can't last longer than 2 * sqrt(total).
    let h = 2 * integer_sqrt(total as u128) as i128 / steps as i128;

    for _ in 0..steps as usize + s.len() {
        if s.iter().filter(|&&x| x > 0).count() < 2 {
            break;
        }
        let total: i128 = s.iter().sum();
        let fire: Vec<i128> = s
            .iter()
            .map(|&x| match x {
                0 => 0,
                _ => integer_sqrt(x as u128) as i128 * ONE * 1_000_000 / (total - x),
            })
            .collect();
        let all_fire: i128 = fire.iter().sum();
        // The share of its strength each side loses per unit of time.
        let loss = |i: usize| all_fire - fire[i];
        let worst = (0..s.len()).filter(|&i| s[i] > 0).map(loss).max().unwrap();
        let cut_short = h * worst / 1_000_000 >= ONE;
        let shares: Vec<i128> = (0..s.len())
            .map(|i| match cut_short {
                true => loss(i) * ONE / worst,
                false => h * loss(i) / 1_000_000,
            })
            .collect();
        for (strength, share) in s.iter_mut().zip(shares) {
            *strength -= *strength * share / ONE;
        }
    }

    let best = s.iter().copied().max().unwrap_or(0);
    let tied = s.iter().filter(|&&x| x == best).count() > 1;
    s.iter()
        .map(|&x| match x == best && x > 0 && !tied {
            true => ((x / FINE) as i64).max(1),
            false => 0,
        })
        .collect()
}
