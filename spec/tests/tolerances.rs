//! The tolerances accept a correct calculation in `f32` and refuse a wrong one.
//! The correct ones here add in another order than the reference, as a kernel does.

use trognon_spec::{
    attention::attention_reference,
    choice::{choice_reference, sum_reference},
    dot::dot_reference,
    formula::{Formula, Function, Sign, formula_reference},
    linear_attention::{Correction, Token, linear_attention_reference},
    mlp::mlp_reference,
    rms_norm::rms_norm_reference,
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
fn sum_accepts_the_right_calculation_and_refuses_a_term_left_out() {
    let mut random = Random(6);
    for n in SIZES {
        let mut x = random.numbers(n, 1.0);
        let skip = random.next() as usize % n;
        x[skip] = 1.0;
        let ones = vec![1.0; n];
        let is_accepted = |skip| {
            let tolerance = tolerance::sum_of(F32, &x, &vec![0.0; n]);
            accepted(dot_f32(&x, &ones, skip), sum_reference(&x), tolerance)
        };
        assert!(is_accepted(None), "size {n}");
        assert!(!is_accepted(Some(skip)), "size {n}");
    }
}

/// Each case is known without the reference.
#[test]
fn the_largest_numbers_are_chosen_and_the_first_of_equal_ones() {
    let chosen = |x: &[f64], count| {
        let chosen = choice_reference(&x.to_vec(), count);
        (0..x.len()).filter(|i| chosen[*i]).collect::<Vec<_>>()
    };
    assert_eq!(chosen(&[1.0, 5.0, -3.0, 4.0], 2), [1, 3]);
    assert_eq!(chosen(&[2.0, 7.0, 2.0, 2.0, 9.0], 3), [0, 1, 4]);
    assert_eq!(chosen(&[0.0, -0.0, 0.0], 1), [0]);
    assert_eq!(chosen(&[1.0, 2.0], 2), [0, 1]);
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

/// A mistake a kernel could make at one token, and at no other.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mistake {
    ForgetsToFade,
    LosesTheLastCorrection,
    CorrectsAllAtOnce,
    ReadsBeforeCorrecting,
}

fn linear_attention_f32(
    state: &[f64],
    tokens: &[Token<f64>],
    wrong: Option<(usize, Mistake)>,
) -> (Vec<f32>, Vec<f64>) {
    let mut state: Vec<f64> = state.to_vec();
    let mut results = vec![];
    for (t, token) in tokens.iter().enumerate() {
        let wrong = wrong.filter(|w| w.0 == t).map(|w| w.1);
        if wrong != Some(Mistake::ForgetsToFade) {
            state
                .iter_mut()
                .for_each(|s| *s = (*s as f32 * token.keep as f32) as f64);
        }
        let before = state.clone();
        let count =
            token.corrections.len() - (wrong == Some(Mistake::LosesTheLastCorrection)) as usize;
        for c in &token.corrections[..count] {
            let seen = if wrong == Some(Mistake::CorrectsAllAtOnce) {
                &before
            } else {
                &state
            };
            let missing = c.strength as f32 * (c.value as f32 - dot_f32(seen, &c.key, None));
            state
                .iter_mut()
                .zip(&c.key)
                .for_each(|(s, k)| *s = (*s as f32 + missing * *k as f32) as f64);
        }
        let read = if wrong == Some(Mistake::ReadsBeforeCorrecting) {
            &before
        } else {
            &state
        };
        results.push(dot_f32(&token.query, read, None));
    }
    (results, state)
}

#[test]
fn linear_attention_accepts_the_right_calculation_and_refuses_mistakes() {
    use Mistake::*;
    let mut random = Random(4);
    let (width, corrections, rows) = (64, 3, 64);
    let unit = |mut v: Vec<f64>| {
        let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        v.iter_mut().for_each(|x| *x = (*x / length) as f32 as f64);
        v
    };
    for count in [1, 7, 256] {
        for _ in 0..5 {
            let tokens: Vec<_> = (0..count)
                .map(|_| Token {
                    query: unit(random.numbers(width, 1.0)),
                    keep: 0.9 + random.numbers(1, 0.05)[0],
                    corrections: (0..corrections)
                        .map(|_| Correction {
                            key: unit(random.numbers(width, 1.0)),
                            value: 0.0,
                            strength: 0.5 + random.numbers(1, 0.25)[0],
                        })
                        .collect(),
                })
                .collect();
            // The rows of one head share everything but their state and their values.
            // On a single row, a mistake can by chance change almost nothing.
            let head: Vec<_> = (0..rows)
                .map(|_| {
                    let mut row = |c: &Correction<f64>| Correction {
                        key: c.key.clone(),
                        value: random.numbers(1, 1.5)[0],
                        strength: c.strength,
                    };
                    let tokens: Vec<_> = tokens
                        .iter()
                        .map(|t| Token {
                            query: t.query.clone(),
                            keep: t.keep,
                            corrections: t.corrections.iter().map(&mut row).collect(),
                        })
                        .collect();
                    (random.numbers(width, 0.5), tokens)
                })
                .collect();
            // The state alone, which goes to the next run.
            let states_accepted = |wrong| {
                head.iter().all(|(state, tokens)| {
                    let (_, tolerance) = tolerance::linear_attention(F32, state, tokens);
                    let (_, wanted) = linear_attention_reference(state.clone(), tokens);
                    let (_, got) = linear_attention_f32(state, tokens, wrong);
                    let mut both = got.iter().zip(&wanted);
                    both.all(|(got, wanted)| accepted(*got as f32, *wanted, tolerance))
                })
            };
            let head_accepted = |wrong| {
                head.iter().all(|(state, tokens)| {
                    let (tolerances, _) = tolerance::linear_attention(F32, state, tokens);
                    let (wanted, _) = linear_attention_reference(state.clone(), tokens);
                    let (results, _) = linear_attention_f32(state, tokens, wrong);
                    (0..count).all(|t| {
                        // A kernel may store its results in 16 bits, which hides the most.
                        let tolerance =
                            tolerances[t] + tolerance::stored(tolerance::F16, wanted[t]);
                        accepted(results[t], wanted[t], tolerance)
                    })
                })
            };
            assert!(head_accepted(None), "{count} tokens");
            assert!(states_accepted(None), "{count} tokens");
            for mistake in [ForgetsToFade, LosesTheLastCorrection, CorrectsAllAtOnce] {
                assert!(
                    !states_accepted(Some((count - 1, mistake))),
                    "{mistake:?} in the state, {count} tokens"
                );
            }
            // The hardest place: at the last token, nothing after it shows the mistake.
            for mistake in [
                ForgetsToFade,
                LosesTheLastCorrection,
                CorrectsAllAtOnce,
                ReadsBeforeCorrecting,
            ] {
                assert!(
                    !head_accepted(Some((count - 1, mistake))),
                    "{mistake:?}, {count} tokens"
                );
            }
        }
    }
}

fn rms_norm_f32(x: &[f64], scale: &[f64], floor: f64, skip: Option<usize>) -> Vec<f32> {
    let by = (dot_f32(x, x, skip) / x.len() as f32 + floor as f32)
        .sqrt()
        .recip();
    x.iter()
        .zip(scale)
        .map(|(x, s)| *x as f32 * by * *s as f32)
        .collect()
}

#[test]
fn rms_norm_accepts_the_right_calculation_and_refuses_mistakes() {
    let mut random = Random(5);
    let floor = 1e-6;
    for n in SIZES {
        for size in [1e-30, 1e-3, 1.0, 1e4] {
            let mut x = random.numbers(n, size);
            let skip = random.next() as usize % n;
            x[skip] = size;
            let scale = vec![1.0; n];
            let wanted = rms_norm_reference(&x, &scale, floor);
            let tolerances = tolerance::rms_norm(F32, &x, &scale, floor, &vec![0.0; n]);
            let all_accepted =
                |results: Vec<f32>| (0..n).all(|i| accepted(results[i], wanted[i], tolerances[i]));
            assert!(
                all_accepted(rms_norm_f32(&x, &scale, floor, None)),
                "size {n}, scale {size}"
            );
            // Next to the floor, a row of tiny numbers counts for nothing.
            if size > 1e-20 {
                assert!(
                    !all_accepted(rms_norm_f32(&x, &scale, floor, Some(skip))),
                    "term, size {n}, scale {size}"
                );
            }
            if size < 1.0 && size > 1e-20 {
                assert!(
                    !all_accepted(rms_norm_f32(&x, &scale, 0.0, None)),
                    "floor, size {n}, scale {size}"
                );
            }
        }
    }
}

fn formula_f32(formula: &Formula<f64>, values: &[f64]) -> f32 {
    match formula {
        Formula::Number(n) => *n as f32,
        Formula::Value(i) => values[*i] as f32,
        Formula::Pair(a, sign, b) => {
            let (a, b) = (formula_f32(a, values), formula_f32(b, values));
            match sign {
                Sign::Plus => a + b,
                Sign::Minus => a - b,
                Sign::Times => a * b,
                Sign::Over => a / b,
                Sign::Largest => a.max(b),
            }
        }
        Formula::Of(function, a) => {
            let a = formula_f32(a, values);
            match function {
                Function::Exp => a.exp(),
                Function::Log => a.ln(),
                Function::Sqrt => a.sqrt(),
                Function::Tanh => a.tanh(),
            }
        }
    }
}

/// `x / (y + exp(-x))`, which is the function silu when `y` is one.
#[test]
fn formula_accepts_the_right_calculation_and_refuses_mistakes() {
    let value = |i| Box::new(Formula::Value(i));
    let pair = |a, sign, b| Box::new(Formula::Pair(a, sign, b));
    let formula = |function, sign| {
        let minus = pair(Box::new(Formula::Number(0.0)), Sign::Minus, value(0));
        let below = pair(value(1), sign, Box::new(Formula::Of(function, minus)));
        Formula::Pair(value(0), Sign::Over, below)
    };
    let right = formula(Function::Exp, Sign::Plus);
    for x in [
        -300.0, -90.0, -20.0, -1.0, -1e-3, 0.0, 1e-30, 0.5, 3.0, 88.0, 6e4,
    ] {
        for y in [1.0, 1e-3, 7.0] {
            let values = vec![x, y];
            let wanted = formula_reference(&right, &values).unwrap();
            let tolerance =
                tolerance::formula(F32, &right, &values, &vec![0.0; values.len()], wanted);
            let is_accepted = |got: f32| accepted(got, wanted, tolerance);
            assert!(tolerance.is_finite(), "{values:?}");
            assert!(is_accepted(formula_f32(&right, &values)), "{values:?}");
            // Elsewhere, these mistakes change nothing that 32 bits can hold.
            if x.abs() > 1e-4 && x.abs() < 10.0 {
                let less = formula(Function::Exp, Sign::Minus);
                assert!(!is_accepted(formula_f32(&less, &values)), "{values:?}");
                let other = formula(Function::Tanh, Sign::Plus);
                assert!(!is_accepted(formula_f32(&other, &values)), "{values:?}");
                let near = formula_f32(&right, &values);
                assert!(!is_accepted(near * 1.00001), "{values:?}");
            }
        }
    }
    let nothing = Formula::Pair(value(0), Sign::Over, value(1));
    assert!(formula_reference(&nothing, &vec![1.0, 0.0]).is_none());
}

/// Numbers that are already a little wrong can move the result of a formula, but not further than
/// their own errors allow.
#[test]
fn formula_accepts_the_errors_of_its_numbers_and_no_more() {
    let value = |i| Box::new(Formula::Value(i));
    let formula = Formula::Pair(value(0), Sign::Times, value(1));
    let (values, errors) = (vec![3.0, -5.0], [1e-3, 2e-3]);
    let wanted = formula_reference(&formula, &values).unwrap();
    let tolerance = tolerance::formula(F32, &formula, &values, &errors, wanted);
    for (times, right) in [
        (0.0, true),
        (1.0, true),
        (-1.0, true),
        (1.1, false),
        (-1.1, false),
    ] {
        // Both errors push the result to the same side.
        let moved = [3.0 + times * errors[0], -5.0 - times * errors[1]];
        let got = formula_f32(&formula, &moved);
        assert_eq!(accepted(got, wanted, tolerance), right, "{times}");
    }
}
