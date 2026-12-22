//! How far the result of a correct kernel may be from the reference (ADR 0022).
//!
//! Each tolerance grows like the square root of the number of terms added, as
//! rounding errors usually do (ADR 0012).

use crate::attention::attention_reference;

/// The number format a kernel calculates in.
#[derive(Clone, Copy)]
pub struct Format {
    /// Largest relative error of one rounding.
    pub unit: f64,
    /// Smallest number kept with full precision. Hardware may turn anything smaller into zero.
    pub smallest: f64,
}

pub const F32: Format = Format {
    unit: f32::EPSILON as f64 / 2.0,
    smallest: f32::MIN_POSITIVE as f64,
};

/// Margin over the usual error of a sum.
const MARGIN: f64 = 4.0;

/// Relative error accepted from `exp`, counted in roundings.
const EXP_ROUNDINGS: f64 = 4.0;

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
