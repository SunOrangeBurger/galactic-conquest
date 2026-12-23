//! Whole-number maths. "Milli" values are thousandths, stored in an i64, and
//! every division rounds towards zero.

pub const MILLI: i64 = 1_000;
const CURVE_ONE: i64 = 1_000_000_000;

/// `1 - e^(-invested / scale)`, in billionths. This runs for every planet on
/// every tick, so it works in 62-bit fractions, which need no slow divisions.
pub fn exp_curve(invested: i64, scale: i64) -> i64 {
    const BITS: u32 = 62;
    const ONE: i64 = 1 << BITS;
    const INVERSE_E: i64 = 1_696_544_475_317_221_318;
    let times = |a: i64, b: i64| ((a as i128 * b as i128) >> BITS) as i64;

    let whole = invested / scale;
    if whole > 40 {
        return CURVE_ONE;
    }
    // e^(-rest/scale) by Taylor series, then multiply by e^-1 once per whole.
    let rest = (((invested % scale) as i128) << BITS) / scale as i128;
    let (mut term, mut value) = (ONE, ONE);
    for n in 1..20 {
        term = -times(term, rest as i64) / n;
        value += term;
    }
    for _ in 0..whole {
        value = times(value, INVERSE_E);
    }
    CURVE_ONE - times(value, CURVE_ONE)
}

/// `max * curve`, in billionths, for a bonus that approaches `max_permille`.
pub fn bonus(invested: i64, scale: i64, max_permille: i64) -> i64 {
    exp_curve(invested, scale) / MILLI * max_permille
}

/// `value * num / den` without overflow.
pub fn mul_div(value: i64, num: i64, den: i64) -> i64 {
    (value as i128 * num as i128 / den as i128) as i64
}

/// `value * (1 + bonus)`, with the bonus in billionths.
pub fn boosted(value: i64, bonus: i64) -> i64 {
    mul_div(value, CURVE_ONE + bonus, CURVE_ONE)
}

/// `value * (1 - bonus)`, with the bonus in billionths.
pub fn reduced(value: i64, bonus: i64) -> i64 {
    mul_div(value, CURVE_ONE - bonus, CURVE_ONE)
}

pub fn permille(value: i64, share: i64) -> i64 {
    mul_div(value, share, MILLI)
}
