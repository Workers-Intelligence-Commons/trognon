//! What the hardware can give, and nothing else (ADR 0056). No proof covers the largest error allowed nor the comparison
//! with it, so each rule has its case here (ADR 0065).

use std::collections::HashMap;
use trognon_user_program::{Format, Id, One, Set, Two, Writing};
use trognon_reference::{
    limit::{Error, Hardware, What},
    run::{Failure, Given, Patience, Reference, Table},
};

const PATIENCE: Patience = Patience { bits: 2048, depth: 100_000 };
const REAL: Set = Set::Real(Format::Real32);

/// A processor that calculates in f32, with functions that are at most one unit of the last digit away.
struct Float;
impl Hardware for Float {
    fn error(&self, what: What, format: Format, _: f64) -> Error {
        let rounding = 2f64.powi(-(format.digits() as i32));
        let is_function = matches!(what, What::One(_));
        Error { relative: if is_function { 2.0 * rounding } else { rounding }, absolute: 2f64.powi(-149) }
    }
}

/// The reference for a value made from as many numbers as are given.
fn judged(given: &[f64], value: impl Fn(&mut Writing, &[Id]) -> Id) -> Table {
    let mut w = Writing::new();
    let all: Vec<Id> = given.iter().map(|_| w.given(REAL, &[])).collect();
    let numbers: Vec<Id> = all.iter().map(|&x| w.read(x, &[])).collect();
    let result = value(&mut w, &numbers);
    let p = w.end().unwrap();
    let given = all.iter().zip(given).map(|(&id, &x)| (id, vec![x])).collect();
    Reference::new(&p, &Float, PATIENCE, HashMap::new()).run(&given, &[result]).unwrap().remove(0)
}
fn assert_accepts(table: &Table, right: &[f64], wrong: &[f64]) {
    for &x in right {
        assert!(table.accepts(0, x), "{x} is refused, with an error of {:e}", table.errors[0].error);
    }
    for &x in wrong {
        assert!(!table.accepts(0, x), "{x} is accepted, with an error of {:e}", table.errors[0].error);
    }
}

#[test]
fn what_is_not_a_real_number_accepts_only_itself() {
    let quotient = |x: f64, y: f64| judged(&[x, y], |w, x| w.two(Two::Divide, x[0], x[1]));
    let (infinity, nan) = (f64::INFINITY, f64::NAN);
    assert_accepts(&quotient(0.0, 0.0), &[nan], &[0.0, 1.0, infinity, -infinity]);
    assert_accepts(&quotient(1.0, 0.0), &[infinity], &[nan, 0.0, 1.0, -infinity]);
    // The sign of a zero that is given counts.
    assert_accepts(&quotient(1.0, -0.0), &[-infinity], &[nan, 0.0, 1.0, infinity]);
    assert_accepts(&quotient(1.0, 2.0), &[0.5], &[nan, 0.6, infinity, -infinity]);
}

/// 1 + 2⁻³⁰ is 1 once it is rounded, so a comparison or a condition that needs it can go the other way.
#[test]
fn a_choice_that_a_rounding_changes_accepts_both_sides() {
    let small = 2f64.powi(-30);
    let is_less = |x: f64| judged(&[1.0, x], |w, x| {
        let sum = w.two(Two::Add, x[0], x[1]);
        w.two(Two::Less, x[0], sum)
    });
    assert_accepts(&is_less(small), &[0.0, 1.0], &[3.0]);
    assert_accepts(&is_less(0.5), &[1.0], &[0.0]);
    let is_equal = |x: f64| judged(&[1.0, x], |w, x| {
        let sum = w.two(Two::Add, x[0], x[1]);
        w.two(Two::Equal, x[0], sum)
    });
    assert_accepts(&is_equal(small), &[0.0, 1.0], &[2.0]);
    assert_accepts(&is_equal(0.5), &[0.0], &[1.0]);
    let chosen = |x: f64| judged(&[1.0, x, 5.0, 7.0], |w, x| {
        let sum = w.two(Two::Add, x[0], x[1]);
        let left = w.two(Two::Subtract, sum, x[0]);
        w.choose(left, x[2], x[3])
    });
    assert_accepts(&chosen(small), &[5.0, 7.0], &[8.0]);
    assert_accepts(&chosen(0.5), &[5.0], &[7.0]);
}

#[test]
fn a_whole_part_next_to_a_whole_number_accepts_both() {
    let floor = |x: f64| judged(&[3.0, x], |w, x| {
        let sum = w.two(Two::Add, x[0], x[1]);
        w.one(One::Floor, sum)
    });
    assert_accepts(&floor(-2f64.powi(-30)), &[2.0, 3.0], &[0.0, 4.0]);
    assert_accepts(&floor(-0.5), &[2.0], &[3.0]);
}

/// The errors of both numbers of a product count, whichever comes first.
#[test]
fn a_product_carries_the_error_of_each_number() {
    // A little more than half of the last digit of 1, so the sum is rounded up as much as it can be.
    let (one, more) = (1.0, (1.0 + 2f64.powi(-10)) * 2f64.powi(-24));
    let sum = one as f32 + more as f32;
    // Both roundings go the same way, so the error is larger than that of the product alone.
    let by = (1u32 << 23..1 << 24).map(|x| x as f32).find(|&x| {
        let exact = (one + more) * x as f64;
        (sum * x) as f64 - exact > exact * 2f64.powi(-24) * 1.2
    });
    let by = by.expect("one of all these numbers rounds up") as f64;
    for is_first in [true, false] {
        let table = judged(&[one, more, by], |w, x| {
            let sum = w.two(Two::Add, x[0], x[1]);
            if is_first { w.two(Two::Multiply, sum, x[2]) } else { w.two(Two::Multiply, x[2], sum) }
        });
        assert_accepts(&table, &[(sum * by as f32) as f64], &[(sum * by as f32) as f64 * (1.0 + 2f64.powi(-20))]);
    }
}

/// Each addition rounds, so the error of a sum grows with its length.
#[test]
fn a_long_sum_accepts_what_f32_gives_in_order() {
    const N: usize = 1000;
    let mut w = Writing::new();
    let (count, zero) = (w.number(N as f64), w.number(0.0));
    let (x, i) = (w.given(REAL, &[count]), w.within(count));
    let (term, before) = (w.read(x, &[i]), w.before(i, zero));
    let next = w.two(Two::Add, before, term);
    w.next(before, next);
    let result = w.last(before);
    let p = w.end().unwrap();
    let tenth = 0.1f32;
    let given = HashMap::from([(x, vec![tenth as f64; N])]);
    let table = Reference::new(&p, &Float, PATIENCE, HashMap::new()).run(&given, &[result]).unwrap().remove(0);
    let found = (0..N).fold(0f32, |sum, _| sum + tenth) as f64;
    assert!((found - N as f64 * tenth as f64).abs() > 5e-6 * found, "f32 is too good here to show anything");
    // One term too many, or one too few, is a mistake.
    assert_accepts(&table, &[found], &[found + 0.1, found - 0.1]);
}

#[test]
fn a_run_knows_its_rank_and_the_largest_size() {
    let mut w = Writing::new();
    let (size, runs) = (w.at_most(4), w.runs());
    let (i, run) = (w.within(size), w.within(runs));
    let both = w.two(Two::Add, i, run);
    let result = w.for_all(both, &[i]);
    let p = w.end().unwrap();
    let mut reference = Reference::new(&p, &Float, PATIENCE, HashMap::new());
    let mut run = |n: f64| reference.run(&Given::from([(size, vec![n])]), &[result]).map(|x| x[0].numbers.len());
    assert_eq!(run(5.0), Err(Failure::Outside(size)));
    assert_eq!(run(4.0), Ok(4));
    let next = reference.run(&Given::from([(size, vec![2.0])]), &[result]).unwrap().remove(0);
    assert_accepts(&next, &[1.0], &[0.0, 2.0]);
}
