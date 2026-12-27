//! The numbers of the reference against values found in another way.

use trognon_reference::{bounds::*, exact::Exact};
use vstd::prelude::Ghost;

/// A decimal text, as an exact number divided by a power of ten.
fn read(text: &str) -> (Exact, Exact) {
    let (digits, e) = text.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    let is_negative = digits.starts_with('-');
    let mut top = Exact::whole(0);
    let ten = Exact::whole(10);
    for d in digits.bytes().filter(u8::is_ascii_digit) {
        top = top.times(&ten).plus(&Exact::whole((d - b'0') as u64));
    }
    let after = digits.split_once('.').map_or(0, |(_, after)| after.len() as i32) - e;
    let mut by = Exact::whole(1);
    for _ in 0..after.abs() {
        by = by.times(&ten);
    }
    let top = if is_negative { top.opposite() } else { top };
    if after < 0 { (top.times(&by), Exact::whole(1)) } else { (top, by) }
}

#[test]
fn the_bounds_hold_known_values_and_are_close() {
    for line in include_str!("known_values.txt").lines() {
        let [name, x, known] = line.split(' ').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let x = Bounds::only(&Exact::from_f64(x.parse().unwrap()));
        for bits in [60, 200] {
            let r = match name {
                "exp" => exp_of(&x, bits, Ghost::assume_new()),
                "log" => log_of(&x, bits, Ghost::assume_new()),
                "sin" => sin_cos_of(&x, bits, Ghost::assume_new()).0,
                _ => sin_cos_of(&x, bits, Ghost::assume_new()).1,
            };
            let (top, by) = read(known);
            // The text is cut after 65 digits, so it can be off by one in the last one.
            let slack = top.around(1).1.moved(-210);
            let slack = if top.is_negative { slack.opposite() } else { slack }.times(&Exact::whole(4));
            let slack = slack.plus(&Exact::whole(1));
            let (low, high) = (r.low.times(&by), r.high.times(&by));
            assert!(!top.plus(&slack).is_less(&low), "{line} with {bits} bits: too high");
            assert!(!high.plus(&slack).is_less(&top), "{line} with {bits} bits: too low");
            let width = r.high.minus(&r.low).to_f64();
            let size = r.high.to_f64().abs().max(1.0);
            assert!(width <= size * 2f64.powi(4 - bits as i32), "{line} with {bits} bits: {width:e} wide");
        }
    }
}

#[test]
fn an_f64_becomes_the_same_number() {
    let mut x = 5e-324;
    for i in 0..4000u64 {
        // Every size of number, with many different bits.
        let bits = i.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        x = if i < 3 { x } else { f64::from_bits(bits) };
        if x.is_finite() {
            assert_eq!(Exact::from_f64(x).to_f64(), x, "{x:e}");
        }
    }
    let (a, b) = (Exact::from_f64(0.75), Exact::from_f64(-2.5));
    assert_eq!(a.times(&b).to_f64(), -1.875);
    assert_eq!(a.plus(&b).to_f64(), -1.75);
    assert_eq!(b.floor().to_f64(), -3.0);
    assert_eq!(a.floor().to_f64(), 0.0);
    let (low, high) = a.quotient(&b, 80);
    assert!(low.to_f64() == -0.3 && high.to_f64() == -0.3 && low.is_less(&high));
    let (low, high) = b.quotient(&Exact::from_f64(0.5), 80);
    assert!(low.to_f64() == -5.0 && !low.is_less(&high));
}
