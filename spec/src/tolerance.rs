//! How far the result of a correct kernel may be from the reference (ADR 0022).
//!
//! Each tolerance grows like the square root of the number of terms added, as
//! rounding errors usually do (ADR 0012).

use crate::{
    attention::attention_reference,
    dot::dot_reference,
    formula::{Formula, Function, Sign},
    linear_attention::Token,
    rms_norm::rms_norm_reference,
};

/// The number format a kernel calculates in.
#[derive(Clone, Copy)]
pub struct Format {
    /// Largest relative error of one rounding.
    pub unit: f64,
    /// Largest number. Anything larger becomes infinite.
    pub largest: f64,
    /// Smallest number kept with full precision. Hardware may turn anything smaller into zero.
    pub smallest: f64,
}

pub const F32: Format = Format {
    unit: f32::EPSILON as f64 / 2.0,
    largest: f32::MAX as f64,
    smallest: f32::MIN_POSITIVE as f64,
};

pub const F16: Format = Format {
    unit: 1.0 / 2048.0,
    largest: 65504.0,
    smallest: 1.0 / 16384.0,
};

/// Margin over the usual error of a sum.
const MARGIN: f64 = 4.0;

/// Relative error accepted from `exp`, counted in roundings.
const EXP_ROUNDINGS: f64 = 4.0;

/// Relative error accepted from the inverse of a square root, counted in roundings.
const ROOT_ROUNDINGS: f64 = 4.0;

fn sum(format: Format, terms: usize) -> f64 {
    MARGIN * format.unit * (terms as f64).sqrt()
}

fn too_small(format: Format, terms: usize) -> f64 {
    terms as f64 * format.smallest
}

pub fn dot(format: Format, a: &[f64], b: &[f64]) -> f64 {
    let size: f64 = a.iter().zip(b).map(|(a, b)| (a * b).abs()).sum();
    sum(format, a.len()) * size + too_small(format, a.len())
}

/// `errors` says how far each number may already be from the right one.
pub fn sum_of(format: Format, numbers: &[f64], errors: &[f64]) -> f64 {
    let size: f64 = numbers.iter().map(|x| x.abs()).sum();
    let before: f64 = errors.iter().sum();
    before + sum(format, numbers.len()) * (size + before) + format.smallest
}

pub fn mlp(format: Format, w1: &[Vec<f64>], b: &[f64], w2: &[f64], x: &[f64]) -> f64 {
    let mut from_hidden = 0.0;
    let mut size = 0.0;
    for ((row, b), w2) in w1.iter().zip(b).zip(w2) {
        let largest = b.abs() + row.iter().zip(x).map(|(w, x)| (w * x).abs()).sum::<f64>();
        from_hidden += w2.abs() * (sum(format, x.len() + 1) * largest + too_small(format, x.len()));
        size += w2.abs() * largest;
    }
    from_hidden + sum(format, w2.len()) * size + too_small(format, w2.len())
}

/// Each value counts as much as its key does in the result. An error on a
/// score multiplies the weight of its key, and it counts twice: in the sum
/// above the division and in the one below.
pub fn attention(format: Format, q: &Vec<f64>, k: &Vec<Vec<f64>>, v: &Vec<f64>) -> f64 {
    let sizes: Vec<f64> = v.iter().map(|v| v.abs()).collect();
    let from_scores = k.iter().map(|k| dot(format, q, k)).fold(0.0, f64::max);
    let relative = 2.0 * (from_scores + EXP_ROUNDINGS * format.unit + sum(format, k.len()));
    relative * attention_reference(q, k, &sizes)
        + format.smallest * (sizes.iter().sum::<f64>() + k.len() as f64)
}

/// Error added when a result calculated in a larger format is stored in this one.
pub fn stored(format: Format, result: f64) -> f64 {
    format.unit * result.abs() + format.smallest
}

/// One tolerance per number. `input` is how far each number of the row may
/// already be from the right one, when another operation gave it.
pub fn rms_norm(
    format: Format,
    x: &Vec<f64>,
    scale: &Vec<f64>,
    floor: f64,
    input: &[f64],
) -> Vec<f64> {
    let mean = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64;
    let square = mean(x) + floor;
    // The root moves at most as much as the input does, taken as a length.
    let from_root = (mean(input) / square).sqrt()
        + sum(format, x.len())
        + ROOT_ROUNDINGS * format.unit
        + format.smallest / square;
    let results = rms_norm_reference(x, scale, floor);
    results
        .iter()
        .zip(scale.iter().zip(input))
        .map(|(r, (s, e))| s.abs() * e / square.sqrt() + r.abs() * from_root + format.smallest)
        .collect()
}

/// One tolerance per token, then the one of each number of the state at the end. The error on the
/// state is followed as a length,
/// token after token: fading shrinks it, a correction whose strength and key
/// are not too large never makes it longer, and each step adds its own
/// roundings, which add up like the square root of their number.
pub fn linear_attention(format: Format, state: &[f64], tokens: &[Token<f64>]) -> (Vec<f64>, f64) {
    let length = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let rounding = |size: f64| MARGIN * format.unit * size + too_small(format, state.len());
    let mut state = state.to_vec();
    let mut error = 0.0f64;
    let mut tolerances = vec![];
    for token in tokens {
        state.iter_mut().for_each(|s| *s *= token.keep);
        error = (error * token.keep.abs()).hypot(rounding(length(&state)));
        for c in &token.corrections {
            let key = length(&c.key);
            let missing = c.strength * (c.value - dot_reference(&state, &c.key));
            let from_known = c.strength.abs() * dot(format, &state, &c.key) * key;
            state
                .iter_mut()
                .zip(&c.key)
                .for_each(|(s, k)| *s += missing * k);
            let steps = rounding(length(&state) + 3.0 * missing.abs() * key);
            let growth = (1.0 - c.strength * key * key).abs().max(1.0);
            error = (error * growth).hypot(from_known + steps);
        }
        tolerances.push(length(&token.query) * error + dot(format, &state, &token.query));
    }
    (tolerances, error)
}

/// The smallest and the largest number that a correct kernel can hold at some point.
#[derive(Clone, Copy)]
struct Span(f64, f64);

impl Span {
    fn around(numbers: [f64; 4]) -> Span {
        // Zero times an infinite number, for example, can be anything.
        if numbers.iter().any(|n| n.is_nan()) {
            return Span(f64::NEG_INFINITY, f64::INFINITY);
        }
        let largest = numbers.into_iter().fold(f64::NEG_INFINITY, f64::max);
        Span(numbers.into_iter().fold(f64::INFINITY, f64::min), largest)
    }

    /// After a calculation that is right within this many roundings.
    fn rounded(self, format: Format, roundings: f64) -> Span {
        let far = |x: f64| x.abs() * roundings * format.unit + format.smallest;
        let stored = |x: f64, edge: f64| if x.abs() > format.largest { edge } else { x };
        let (low, high) = (self.0 - far(self.0), self.1 + far(self.1));
        // A number too large is infinite, or the largest one when it was barely too large.
        let low = stored(
            low,
            if low > 0.0 {
                format.largest
            } else {
                f64::NEG_INFINITY
            },
        );
        let high = stored(
            high,
            if high > 0.0 {
                f64::INFINITY
            } else {
                -format.largest
            },
        );
        Span(low, high)
    }
}

/// How far a kernel may be from `result`, which the reference gives on these numbers. `errors` is
/// how far each number may already be from the right one, when another operation gave it. Each
/// function may take more roundings than a sign, because hardware often calculates it with less
/// precision. Even so, `tanh` has to stay precise near zero.
pub fn formula(
    format: Format,
    formula: &Formula<f64>,
    values: &[f64],
    errors: &[f64],
    result: f64,
) -> f64 {
    let around = |(x, error): (&f64, &f64)| Span(x - error, x + error);
    let values: Vec<Span> = values.iter().zip(errors).map(around).collect();
    let Span(low, high) = span(format, formula, &values);
    (high - result).max(result - low)
}

/// The smallest and the largest number that a kernel may store, when what it calculates can be this
/// far from `result`. `near` gives the number that is stored for a calculated one. It must never
/// decrease when its input grows, because it is only applied to the two ends.
pub fn nearest(near: impl Fn(f64) -> f64, result: f64, tolerance: f64) -> (f64, f64) {
    (near(result - tolerance), near(result + tolerance))
}

fn span(format: Format, formula: &Formula<f64>, values: &[Span]) -> Span {
    match formula {
        Formula::Number(n) => Span(*n, *n).rounded(format, 1.0),
        Formula::Value(i) => Span(values[*i].0, values[*i].1),
        Formula::Pair(a, sign, b) => {
            let (a, b) = (span(format, a, values), span(format, b, values));
            let corners = |by: fn(f64, f64) -> f64| {
                Span::around([by(a.0, b.0), by(a.0, b.1), by(a.1, b.0), by(a.1, b.1)])
            };
            match sign {
                Sign::Plus => corners(|a, b| a + b).rounded(format, 1.0),
                Sign::Minus => corners(|a, b| a - b).rounded(format, 1.0),
                Sign::Times => corners(|a, b| a * b).rounded(format, 1.0),
                Sign::Over if b.0 <= 0.0 && b.1 >= 0.0 => Span(f64::NEG_INFINITY, f64::INFINITY),
                Sign::Over => corners(|a, b| a / b).rounded(format, 5.0),
                Sign::Largest => Span(a.0.max(b.0), a.1.max(b.1)),
            }
        }
        Formula::Of(function, a) => {
            let a = span(format, a, values);
            let each = |by: fn(f64) -> f64| Span(by(a.0), by(a.1));
            match function {
                Function::Exp => {
                    // Beyond this, the result is zero or infinite, whatever the rounding.
                    let size = a.0.abs().max(a.1.abs()).min(200.0);
                    each(f64::exp).rounded(format, 6.0 + 4.0 * size)
                }
                Function::Log if a.0 <= 0.0 => Span(f64::NEG_INFINITY, f64::INFINITY),
                Function::Log => {
                    let Span(low, high) = each(f64::ln).rounded(format, 6.0);
                    Span(low - 8.0 * format.unit, high + 8.0 * format.unit)
                }
                Function::Sqrt => each(|x| x.max(0.0).sqrt()).rounded(format, ROOT_ROUNDINGS),
                Function::Tanh => each(f64::tanh).rounded(format, 64.0),
            }
        }
    }
}
