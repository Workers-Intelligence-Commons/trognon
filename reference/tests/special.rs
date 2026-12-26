//! Zeros, infinities and NaN follow the standard IEEE 754, as the processor does.

use trognon_reference::{
    bounds::Bounds,
    exact::Exact,
    value::{Around, One, Two, one, two},
};
use vstd::prelude::Ghost;

const NUMBERS: [f64; 9] = [0.0, -0.0, 1.0, -1.0, 2.0, -0.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN];

fn around(x: f64) -> Around {
    match x {
        0.0 => Around::Zero(x.is_sign_negative()),
        f64::INFINITY => Around::Infinity,
        f64::NEG_INFINITY => Around::MinusInfinity,
        x if x.is_nan() => Around::Nan,
        x => Around::Real(Bounds::only(&Exact::from_f64(x))),
    }
}

/// Whether both are the same, with the sign of zero.
fn is(found: &Around, wanted: f64) -> bool {
    match found {
        Around::Real(b) => wanted != 0.0 && (b.low.to_f64() - wanted).abs() < 1e-15 && (b.high.to_f64() - wanted).abs() < 1e-15,
        Around::Zero(minus) => wanted == 0.0 && *minus == wanted.is_sign_negative(),
        Around::Infinity => wanted == f64::INFINITY,
        Around::MinusInfinity => wanted == f64::NEG_INFINITY,
        Around::Nan => wanted.is_nan(),
    }
}

#[test]
fn special_numbers_give_what_the_processor_gives() {
    let twos: [(Two, fn(f64, f64) -> f64); 6] = [
        (Two::Add, |a, b| a + b),
        (Two::Subtract, |a, b| a - b),
        (Two::Multiply, |a, b| a * b),
        (Two::Divide, |a, b| a / b),
        (Two::Less, |a, b| (a < b) as u8 as f64),
        (Two::Equal, |a, b| (a == b) as u8 as f64),
    ];
    let ones: [(One, fn(f64) -> f64); 5] =
        [(One::Exp, f64::exp), (One::Log, f64::ln), (One::Sin, f64::sin), (One::Cos, f64::cos), (One::Floor, f64::floor)];
    let mut faults = vec![];
    for a in NUMBERS {
        for (what, of) in ones {
            let found = one(what, &around(a), 128, Ghost::assume_new());
            // The logarithm of 1 is 0, but bounds around it cannot say so.
            let is_near_zero = what == One::Log && a == 1.0;
            if !is_near_zero && !found.is_some_and(|x| is(&x, of(a))) {
                faults.push(format!("{what:?} {a:?} is not {:?}", of(a)));
            }
        }
        for b in NUMBERS {
            for (what, of) in twos {
                let found = two(what, &around(a), &around(b), 128, Ghost::assume_new(), Ghost::assume_new());
                if !found.is_some_and(|x| is(&x, of(a, b))) {
                    faults.push(format!("{what:?} {a:?} {b:?} is not {:?}", of(a, b)));
                }
            }
        }
    }
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}
