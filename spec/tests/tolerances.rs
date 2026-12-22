//! The tolerances accept a correct calculation in `f32` and refuse a wrong one.
//! The correct ones here add in another order than the reference, as a kernel does.

use trognon_spec::{
    attention::attention_reference,
    dot::dot_reference,
    mlp::mlp_reference,
    tolerance::{self, F32},
};

const SIZES: [usize; 9] = [1, 2, 3, 7, 16, 61, 256, 1021, 4096];

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Between -scale and scale, and exact in `f32`.
    fn numbers(&mut self, n: usize, scale: f64) -> Vec<f64> {
        (0..n)
            .map(|_| ((self.next() >> 11) as f64 / (1u64 << 52) as f64 - 1.0) * scale)
            .map(|x| x as f32 as f64)
            .collect()
    }
    fn whole_numbers(&mut self, n: usize) -> Vec<f64> {
        (0..n).map(|_| (self.next() % 17) as f64 - 8.0).collect()
    }
}

/// Four sums side by side, in `f32`. `skip` leaves one term out.
fn dot_f32(a: &[f64], b: &[f64], skip: Option<usize>) -> f32 {
    let mut sums = [0f32; 4];
    for i in (0..a.len()).filter(|&i| Some(i) != skip) {
        sums[i % 4] += a[i] as f32 * b[i] as f32;
    }
    (sums[0] + sums[2]) + (sums[1] + sums[3])
}

fn mlp_f32(w1: &[Vec<f64>], b: &[f64], w2: &[f64], x: &[f64]) -> f32 {
    let hidden: Vec<f64> = w1
        .iter()
        .zip(b)
        .map(|(w, b)| (dot_f32(w, x, None) + *b as f32).max(0.0) as f64)
        .collect();
    dot_f32(w2, &hidden, None)
}

fn attention_f32(q: &[f64], k: &[Vec<f64>], v: &[f64]) -> f32 {
    let scores: Vec<f32> = k.iter().map(|k| dot_f32(q, k, None)).collect();
    let max = scores.iter().fold(f32::NEG_INFINITY, |m, s| m.max(*s));
    let weights: Vec<f64> = scores.iter().map(|s| (s - max).exp() as f64).collect();
    dot_f32(&weights, v, None) / dot_f32(&weights, &vec![1.0; v.len()], None)
}

#[test]
fn whole_numbers_give_the_same_bits_in_any_order() {
    let mut random = Random(1);
    for n in SIZES {
        for _ in 0..50 {
            let (a, b) = (random.whole_numbers(n), random.whole_numbers(n));
            assert_eq!(dot_f32(&a, &b, None) as f64, dot_reference(&a, &b));
        }
    }
}

/// False when the kernel gave an invalid number.
fn accepted(kernel: f32, reference: f64, tolerance: f64) -> bool {
    (kernel as f64 - reference).abs() <= tolerance
}

#[test]
fn a_term_left_out_is_refused() {
    let mut random = Random(2);
    for n in SIZES {
        for _ in 0..50 {
            let d = 1 + n % 48;
            let skip = random.next() as usize % n;
            let (mut a, mut b) = (random.numbers(n, 1.0), random.numbers(n, 1.0));
            (a[skip], b[skip]) = (1.0, 1.0);
            assert!(
                !accepted(
                    dot_f32(&a, &b, Some(skip)),
                    dot_reference(&a, &b),
                    tolerance::dot(F32, &a, &b)
                ),
                "dot, size {n}"
            );

            let x = random.numbers(d, 1.0);
            let mut rows: Vec<Vec<f64>> = (0..n).map(|_| random.numbers(d, 0.2)).collect();
            rows[skip] = vec![0.0; d];
            let mut without = b.clone();
            without[skip] = 0.0;
            let (kernel, reference) = (
                mlp_f32(&rows, &a, &without, &x),
                mlp_reference(&rows, &a, &b, &x),
            );
            assert!(
                !accepted(kernel, reference, tolerance::mlp(F32, &rows, &a, &b, &x)),
                "mlp, size {n}"
            );

            // The value left out is far from the others, as a weighted mean hides one that is close.
            let mut v = random.numbers(n, 1.0);
            v[skip] = 100.0;
            let mut without = v.clone();
            without[skip] = 0.0;
            let (kernel, reference) = (
                attention_f32(&x, &rows, &without),
                attention_reference(&x, &rows, &v),
            );
            assert!(
                !accepted(kernel, reference, tolerance::attention(F32, &x, &rows, &v)),
                "attention, size {n}"
            );
        }
    }
}

#[test]
fn a_huge_value_with_no_weight_does_not_widen_the_tolerance() {
    let (q, k, v) = (vec![1.0], vec![vec![0.0], vec![-60.0]], vec![1.0, 1e9]);
    assert!(!accepted(
        1.001,
        attention_reference(&q, &k, &v),
        tolerance::attention(F32, &q, &k, &v)
    ));
}

#[test]
fn correct_calculations_are_accepted() {
    let mut random = Random(3);
    for n in SIZES {
        for scale in [1e-30, 1e-3, 1.0, 30.0] {
            for _ in 0..10 {
                let (a, b) = (random.numbers(n, scale), random.numbers(n, scale));
                assert!(
                    accepted(
                        dot_f32(&a, &b, None),
                        dot_reference(&a, &b),
                        tolerance::dot(F32, &a, &b)
                    ),
                    "dot, size {n}, scale {scale}"
                );

                let d = 1 + n % 48;
                let rows: Vec<Vec<f64>> = (0..n).map(|_| random.numbers(d, scale)).collect();
                let x = random.numbers(d, 1.0);
                let (kernel, reference) =
                    (mlp_f32(&rows, &a, &b, &x), mlp_reference(&rows, &a, &b, &x));
                assert!(
                    accepted(kernel, reference, tolerance::mlp(F32, &rows, &a, &b, &x)),
                    "mlp, size {n}, scale {scale}"
                );

                let (kernel, reference) = (
                    attention_f32(&x, &rows, &b),
                    attention_reference(&x, &rows, &b),
                );
                assert!(
                    accepted(kernel, reference, tolerance::attention(F32, &x, &rows, &b)),
                    "attention, size {n}, scale {scale}"
                );
            }
        }
    }
}
