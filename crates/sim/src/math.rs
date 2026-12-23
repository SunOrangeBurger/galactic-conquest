//! Whole-number maths. "Milli" values are thousandths, stored in an i64, and
//! every division rounds towards zero.

pub const MILLI: i64 = 1_000;
const CURVE_ONE: i64 = 1_000_000_000;

/// `1 - e^(-invested / scale)`, in billionths.
pub fn exp_curve(invested: i64, scale: i64) -> i64 {
    const ONE: i128 = 1_000_000_000_000_000_000;
    let (whole, rest) = ((invested / scale) as i128, (invested % scale) as i128);
    if whole > 40 {
        return CURVE_ONE;
    }
    // e^(-rest/scale) by Taylor series, then multiply by e^-1 once per whole.
    let series = |num: i128, den: i128| {
        let (mut term, mut sum) = (ONE, ONE);
        for n in 1..30 {
            term = -term * num / (den * n);
            sum += term;
        }
        sum
    };
    let inverse_e = series(1, 1);
    let mut value = series(rest, scale as i128);
    for _ in 0..whole {
        value = value * inverse_e / ONE;
    }
    CURVE_ONE - (value / (ONE / CURVE_ONE as i128)) as i64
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
