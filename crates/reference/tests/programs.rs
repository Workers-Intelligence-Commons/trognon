//! Whole programs, compared with loops that calculate the same thing in f64 (ADR 0065).

use std::collections::HashMap;
use trognon_user_program::{Format, Id, One, Program, Set, Two, Writing};
use trognon_reference::{
    limit::{Error, Hardware, What},
    run::{Failure, Given, Patience, Reference, Table},
    value::Around,
};

const PATIENCE: Patience = Patience { bits: 2048, depth: 100_000 };
const REAL: Set = Set::Real(Format::Real32);

fn index(w: &mut Writing, most: usize) -> Id {
    let limit = w.number(most as f64);
    w.within(limit)
}
fn given(w: &mut Writing, set: Set, sizes: &[usize]) -> Id {
    let sizes: Vec<Id> = sizes.iter().map(|&x| w.number(x as f64)).collect();
    w.given(set, &sizes)
}
fn sum(w: &mut Writing, i: Id, x: Id) -> Id {
    let zero = w.number(0.0);
    let before = w.before(i, zero);
    let next = w.two(Two::Add, before, x);
    w.next(before, next);
    w.last(before)
}
/// A processor that calculates in f32, with functions that are at most one unit of the last digit away.
struct Float;
impl Hardware for Float {
    fn error(&self, what: What, format: Format, _: f64) -> Error {
        let rounding = 2f64.powi(-(format.digits() as i32));
        let is_function = matches!(what, What::One(_));
        Error { relative: if is_function { 2.0 * rounding } else { rounding }, absolute: 2f64.powi(-149) }
    }
}
/// Different numbers between −1 and 1, the same ones each time.
fn numbers(count: usize, seed: u64) -> Vec<f64> {
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((state >> 40) as f64 / 2f64.powi(23) - 1.0) as f32 as f64
    };
    (0..count).map(|_| next()).collect()
}
fn shown(x: &Around) -> f64 {
    match x {
        Around::Real(b) => {
            let (low, high) = (b.low.to_f64(), b.high.to_f64());
            assert!((high - low).abs() <= 1e-15 * high.abs().max(1e-300), "{low:e} to {high:e} is wide");
            low
        }
        Around::Zero(_) => 0.0,
        Around::Infinity => f64::INFINITY,
        Around::MinusInfinity => f64::NEG_INFINITY,
        Around::Nan => f64::NAN,
    }
}
fn all(table: &Table) -> Vec<f64> {
    table.numbers.iter().map(shown).collect()
}
fn once(p: &Program, given: Given, wanted: Id) -> Result<Vec<f64>, Failure> {
    Reference::new(p, &Float, PATIENCE, HashMap::new()).run(&given, &[wanted]).map(|tables| all(&tables[0]))
}
fn assert_near(found: &[f64], expected: &[f64]) {
    assert_eq!(found.len(), expected.len());
    for (i, (a, b)) in found.iter().zip(expected).enumerate() {
        // The loops round in f64, a few hundred times at most.
        assert!((a - b).abs() <= 1e-13 * b.abs().max(1.0), "place {i}: {a:e} and {b:e}");
    }
}

/// Attention for one head: softmax(q kᵀ) v, where each row reads the rows up to its own.
#[test]
fn attention_gives_what_loops_give() {
    const T: usize = 6;
    const N: usize = 5;
    let mut w = Writing::new();
    let tables = [0, 1, 2].map(|_| given(&mut w, REAL, &[T, N]));
    let (t, n, one) = (index(&mut w, T), index(&mut w, N), w.number(1.0));
    let up_to = w.two(Two::Add, t, one);
    let j = w.within(up_to);
    let (a, b) = (w.read(tables[0], &[t, n]), w.read(tables[1], &[j, n]));
    let term = w.two(Two::Multiply, a, b);
    let score = sum(&mut w, n, term);
    let weight = w.one(One::Exp, score);
    let total = sum(&mut w, j, weight);
    let weight = w.two(Two::Divide, weight, total);
    let v = w.read(tables[2], &[j, n]);
    let term = w.two(Two::Multiply, weight, v);
    let read = sum(&mut w, j, term);
    let result = w.for_all(read, &[t, n]);
    let p = w.end().unwrap();

    let [q, k, v] = [1, 2, 3].map(|seed| numbers(T * N, seed));
    let mut expected = vec![];
    for t in 0..T {
        let score = |j: usize| (0..N).map(|n| q[t * N + n] * k[j * N + n]).sum::<f64>().exp();
        let total: f64 = (0..=t).map(score).sum();
        expected.extend((0..N).map(|n| (0..=t).map(|j| score(j) / total * v[j * N + n]).sum::<f64>()));
    }
    let given = HashMap::from([(tables[0], q), (tables[1], k), (tables[2], v)]);
    assert_near(&once(&p, given, result).unwrap(), &expected);
}

/// What each token says is kept, for people whose texts grow at different speeds.
#[test]
fn what_is_kept_grows_from_one_run_to_the_next() {
    let mut w = Writing::new();
    let tokens = w.at_most(8);
    let (person, position) = (w.given(Set::Natural, &[tokens]), w.given(Set::Natural, &[tokens]));
    let x = w.given(REAL, &[tokens]);
    let (runs, zero, one) = (w.runs(), w.number(0.0), w.number(1.0));
    let run = w.within(runs);
    let old = w.before(run, zero);
    let kept = w.replace(old, x, &[person, position]);
    w.next(old, kept);
    let t = w.within(tokens);
    let (who, at) = (w.read(person, &[t]), w.read(position, &[t]));
    let up_to = w.two(Two::Add, at, one);
    let j = w.within(up_to);
    let one_of_them = w.read(kept, &[who, j]);
    let total = sum(&mut w, j, one_of_them);
    let result = w.for_all(total, &[t]);
    let p = w.end().unwrap();

    let mut reference = Reference::new(&p, &Float, PATIENCE, HashMap::new());
    let mut said: [Vec<f64>; 3] = Default::default();
    for (run, people) in [vec![0, 0, 1], vec![1, 2], vec![2, 0, 0, 1, 2], vec![1]].into_iter().enumerate() {
        let new = numbers(people.len(), run as u64 + 9);
        let (mut positions, mut expected) = (vec![], vec![]);
        for (&person, &x) in people.iter().zip(&new) {
            positions.push(said[person].len() as f64);
            said[person].push(x);
        }
        for (&person, &position) in people.iter().zip(&positions) {
            expected.push(said[person][..=position as usize].iter().sum());
        }
        let given = HashMap::from([
            (tokens, vec![people.len() as f64]),
            (person, people.iter().map(|&x| x as f64).collect()),
            (position, positions),
            (x, new),
        ]);
        assert_near(&all(&reference.run(&given, &[result]).unwrap()[0]), &expected);
    }
}

/// a × 49157 + b does not fit in the digits of f32, and its remainder has to be exact.
#[test]
fn whole_numbers_are_exact() {
    let mut w = Writing::new();
    let x = given(&mut w, Set::Natural, &[2]);
    let (zero, one) = (w.number(0.0), w.number(1.0));
    let (a, b) = (w.read(x, &[zero]), w.read(x, &[one]));
    let (by, buckets) = (w.number(49157.0), w.number(1048576.0));
    let far = w.two(Two::Multiply, a, by);
    let far = w.two(Two::Add, far, b);
    let turns = w.two(Two::Divide, far, buckets);
    let turns = w.one(One::Floor, turns);
    let back = w.two(Two::Multiply, turns, buckets);
    let left = w.two(Two::Subtract, far, back);
    let p = w.end().unwrap();
    for (a, b) in [(49151u64, 49151u64), (4294967295, 4294967295), (1048576, 0), (0, 1048575)] {
        let given = HashMap::from([(x, vec![a as f64, b as f64])]);
        assert_eq!(once(&p, given, left).unwrap(), [((a * 49157 + b) % 1048576) as f64]);
    }
}

#[test]
fn the_last_row_written_at_a_place_wins() {
    let mut w = Writing::new();
    let (table, by, to) = (given(&mut w, REAL, &[4]), given(&mut w, REAL, &[3]), given(&mut w, Set::Natural, &[3]));
    let result = w.replace(table, by, &[to]);
    let p = w.end().unwrap();
    let run = |places: [f64; 3]| {
        let old = vec![1.0, 2.0, 3.0, 4.0];
        once(&p, HashMap::from([(table, old), (by, vec![10.0, 20.0, 30.0]), (to, places.to_vec())]), result)
    };
    assert_eq!(run([2.0, 0.0, 2.0]).unwrap(), [20.0, 2.0, 30.0, 4.0]);
    assert_eq!(run([2.0, 4.0, 2.0]), Err(Failure::Outside(result)));
}

#[test]
fn a_place_outside_of_a_table_fails_unless_it_is_not_read() {
    let mut w = Writing::new();
    let (x, place) = (given(&mut w, REAL, &[4]), given(&mut w, Set::Natural, &[]));
    let place_now = w.read(place, &[]);
    let read = w.read(x, &[place_now]);
    let (four, zero) = (w.number(4.0), w.number(0.0));
    let is_inside = w.two(Two::Less, place_now, four);
    let safe = w.choose(is_inside, read, zero);
    let p = w.end().unwrap();
    let run = |at: f64, wanted| once(&p, HashMap::from([(x, vec![1.0, 2.0, 3.0, 4.0]), (place, vec![at])]), wanted);
    assert_eq!(run(3.0, read).unwrap(), [4.0]);
    assert_eq!(run(4.0, read), Err(Failure::Outside(read)));
    assert_eq!(run(4.0, safe).unwrap(), [0.0]);
}

#[test]
fn what_is_not_a_real_number_follows_ieee_754() {
    let values = [0.0, 1.5, -2.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    let mut w = Writing::new();
    let x = given(&mut w, REAL, &[values.len()]);
    let (i, j) = (index(&mut w, values.len()), index(&mut w, values.len()));
    let (a, b) = (w.read(x, &[i]), w.read(x, &[j]));
    type Of = fn(f64, f64) -> f64;
    let twos: [(Two, Of); 6] = [
        (Two::Add, |a, b| a + b),
        (Two::Subtract, |a, b| a - b),
        (Two::Multiply, |a, b| a * b),
        (Two::Divide, |a, b| a / b),
        (Two::Less, |a, b| (a < b) as u8 as f64),
        (Two::Equal, |a, b| (a == b) as u8 as f64),
    ];
    type OfOne = fn(f64) -> f64;
    let ones: [(One, OfOne); 5] =
        [(One::Exp, f64::exp), (One::Log, f64::ln), (One::Sin, f64::sin), (One::Cos, f64::cos), (One::Floor, f64::floor)];
    let wanted_twos = twos.map(|(what, _)| {
        let y = w.two(what, a, b);
        w.for_all(y, &[i, j])
    });
    let wanted_ones = ones.map(|(what, _)| {
        let y = w.one(what, a);
        w.for_all(y, &[i])
    });
    let p = w.end().unwrap();
    let given = HashMap::from([(x, values.to_vec())]);
    let same = |found: f64, expected: f64, what: &str| {
        let is_near = (found - expected).abs() <= 1e-15 * expected.abs().max(1.0);
        assert!(found == expected || is_near || found.is_nan() && expected.is_nan(), "{what}: {found}, not {expected}");
    };
    for (id, (what, of)) in wanted_twos.into_iter().zip(twos) {
        let found = once(&p, given.clone(), id).unwrap();
        for (k, &found) in found.iter().enumerate() {
            let (a, b) = (values[k / values.len()], values[k % values.len()]);
            same(found, of(a, b), &format!("{what:?} of {a} and {b}"));
        }
    }
    for (id, (what, of)) in wanted_ones.into_iter().zip(ones) {
        for (&found, a) in once(&p, given.clone(), id).unwrap().iter().zip(values) {
            same(found, of(a), &format!("{what:?} of {a}"));
        }
    }
}

/// x + 2⁻³⁰⁰ is larger than x, but only after 300 bits. log(8) / log(2) is 3, and no digits can show it.
#[test]
fn the_reference_takes_more_digits_or_says_that_it_cannot_decide() {
    let mut w = Writing::new();
    let x = given(&mut w, REAL, &[]);
    let x_now = w.read(x, &[]);
    let (tiny, two, eight) = (w.number(2f64.powi(-300)), w.number(2.0), w.number(8.0));
    let third = w.number(3.0);
    let third = w.two(Two::Divide, x_now, third);
    let more = w.two(Two::Add, third, tiny);
    let is_more = w.two(Two::Less, third, more);
    let (a, b) = (w.one(One::Log, eight), w.one(One::Log, two));
    let three = w.two(Two::Divide, a, b);
    let floor = w.one(One::Floor, three);
    let p = w.end().unwrap();
    assert_eq!(once(&p, HashMap::from([(x, vec![1.0])]), is_more).unwrap(), [1.0]);
    assert_eq!(once(&p, HashMap::from([(x, vec![1.0])]), floor), Err(Failure::Undecided(floor)));
}

/// The same results when each table is calculated from the one before it, with smaller limits. What is kept goes on.
#[test]
fn a_table_that_is_taken_counts_as_exact() {
    let mut w = Writing::new();
    let x = given(&mut w, REAL, &[6]);
    let (i, j, runs, zero) = (index(&mut w, 6), index(&mut w, 6), w.runs(), w.number(0.0));
    let x_i = w.read(x, &[i]);
    let grown = w.one(One::Exp, x_i);
    let first = w.for_all(grown, &[i]);
    let one = w.read(first, &[j]);
    let all_of_them = sum(&mut w, j, one);
    let run = w.within(runs);
    let old = w.before(run, zero);
    let kept = w.two(Two::Add, old, all_of_them);
    w.next(old, kept);
    let p = w.end().unwrap();

    let new = || Reference::new(&p, &Float, PATIENCE, HashMap::new());
    let (mut whole, mut cut, mut expected) = (new(), new(), 0.0);
    for run in 0..3 {
        let given = HashMap::from([(x, numbers(6, run))]);
        expected += given[&x].iter().map(|x| x.exp()).sum::<f64>();
        let right = whole.run(&given, &[first, kept]).unwrap();
        assert_near(&all(&right[1]), &[expected]);

        let places: Vec<Vec<u64>> = (0..6).map(|x| vec![x]).collect();
        assert_eq!(cut.sizes(&given, &[first, kept]).unwrap(), [vec![6], vec![]]);
        let found = all(&cut.at(&given, first, &places).unwrap());
        assert_near(&found, &all(&right[0]));
        cut.take(first, vec![6], &found);
        let found = cut.at(&given, kept, &[vec![]]).unwrap();
        assert_near(&all(&found), &[expected]);
        assert!(found.errors[0].error < right[1].errors[0].error, "the errors of the first table are still there");
        // A table that is taken is still calculated when it is asked for, and another one follows what was taken.
        cut.take(first, vec![6], &[2.0; 6]);
        assert_near(&all(&cut.at(&given, first, &places).unwrap()), &all(&right[0]));
        let before = expected - given[&x].iter().map(|x| x.exp()).sum::<f64>();
        assert_near(&all(&cut.at(&given, kept, &[vec![]]).unwrap()), &[before + 12.0]);
        cut.take(kept, vec![], &[expected]);
        cut.follow();
    }
}

/// Rounding needs to know that a number is exactly half way between two others.
#[test]
fn a_quotient_that_is_exact_stays_exact() {
    let mut w = Writing::new();
    let (x, divisor) = (given(&mut w, REAL, &[]), given(&mut w, REAL, &[]));
    let (x_now, by_now, half) = (w.read(x, &[]), w.read(divisor, &[]), w.number(0.5));
    let quotient = w.two(Two::Divide, x_now, by_now);
    let floor = w.one(One::Floor, quotient);
    let rest = w.two(Two::Subtract, quotient, floor);
    let is_half = w.two(Two::Equal, rest, half);
    let p = w.end().unwrap();
    for by in [1.0, 2.0, 3.0, 0.75, 1.0 / 1024.0] {
        for k in 0..20 {
            let found = once(&p, HashMap::from([(x, vec![(k as f64 + 0.5) * by]), (divisor, vec![by])]), is_half);
            assert_eq!(found.unwrap(), [1.0], "{k} and a half times {by}");
        }
    }
}

#[test]
fn the_larger_of_two_equal_numbers_is_known() {
    let mut w = Writing::new();
    let (two, three, eight) = (w.number(2.0), w.number(3.0), w.number(8.0));
    let (a, log) = (w.one(One::Log, eight), w.one(One::Log, two));
    let b = w.two(Two::Multiply, three, log);
    let is_less = w.two(Two::Less, a, b);
    let (larger, smaller, other) = (w.choose(is_less, b, a), w.choose(is_less, a, b), w.choose(is_less, b, two));
    let p = w.end().unwrap();
    for id in [larger, smaller] {
        assert_near(&once(&p, HashMap::new(), id).unwrap(), &[8f64.ln()]);
    }
    // Here the answer changes the result.
    assert_eq!(once(&p, HashMap::new(), other), Err(Failure::Undecided(is_less)));
}

#[test]
fn a_run_without_its_numbers_is_refused() {
    let mut w = Writing::new();
    let x = given(&mut w, REAL, &[3]);
    let p = w.end().unwrap();
    assert_eq!(once(&p, HashMap::new(), x), Err(Failure::NotGiven(x)));
    assert_eq!(once(&p, HashMap::from([(x, vec![1.0])]), x), Err(Failure::NotGiven(x)));
}

/// The same sum in any order stays within the limit. One term forgotten, or one term rounded to 16 bits when
/// it carries the whole sum, does not.
#[test]
fn the_limit_of_a_sum_accepts_any_order_and_refuses_mistakes() {
    const N: usize = 300;
    let mut w = Writing::new();
    let (a, b) = (given(&mut w, REAL, &[N]), given(&mut w, REAL, &[N]));
    let i = index(&mut w, N);
    let (x, y) = (w.read(a, &[i]), w.read(b, &[i]));
    let term = w.two(Two::Multiply, x, y);
    let result = sum(&mut w, i, term);
    let p = w.end().unwrap();
    let judge = |x: &[f64], y: &[f64]| {
        let given = HashMap::from([(a, x.to_vec()), (b, y.to_vec())]);
        Reference::new(&p, &Float, PATIENCE, HashMap::new()).run(&given, &[result]).unwrap().remove(0)
    };
    let (x, y) = (numbers(N, 5), numbers(N, 6));
    let terms: Vec<f32> = x.iter().zip(&y).map(|(&x, &y)| x as f32 * y as f32).collect();
    fn halves(terms: &[f32]) -> f32 {
        if let [x] = terms { *x } else { halves(&terms[..terms.len() / 2]) + halves(&terms[terms.len() / 2..]) }
    }
    let table = judge(&x, &y);
    let orders = [terms.iter().sum::<f32>(), terms.iter().rev().sum(), halves(&terms)];
    for (k, found) in orders.into_iter().enumerate() {
        assert!(table.accepts(0, found as f64), "order {k}: {found} with an error of {:e}", table.errors[0].error);
    }
    assert!(!table.accepts(0, terms[1..].iter().sum::<f32>() as f64), "the first term was forgotten");
    let mut alone = vec![0.0; N];
    alone[7] = 1.0 + 2f64.powi(-12);
    let table = judge(&alone, &vec![1.0; N]);
    assert!(table.accepts(0, alone[7]) && !table.accepts(0, 1.0), "error {:e}", table.errors[0].error);
}

/// Random programs of f32 operations stay within the limit, and the limit is not much larger than what happens.
#[test]
fn the_limit_holds_for_what_f32_gives() {
    const N: usize = 400;
    let mut w = Writing::new();
    let (a, b) = (given(&mut w, REAL, &[N]), given(&mut w, REAL, &[N]));
    let i = index(&mut w, N);
    let (x, y) = (w.read(a, &[i]), w.read(b, &[i]));
    let (three, tenth) = (w.number(3.0), w.number(0.1));
    let mut all: Vec<(Id, fn(f32, f32) -> f32)> = vec![];
    let near_one = w.two(Two::Multiply, x, tenth);
    let near_one = w.two(Two::Add, near_one, three);
    all.push((near_one, |x, _| x * 0.1 + 3.0));
    let log = w.one(One::Log, near_one);
    all.push((log, |x, _| (x * 0.1 + 3.0).ln()));
    let divided = w.two(Two::Divide, y, log);
    all.push((divided, |x, y| y / (x * 0.1 + 3.0).ln()));
    let exp = w.one(One::Exp, divided);
    all.push((exp, |x, y| (y / (x * 0.1 + 3.0).ln()).exp()));
    let sin = w.one(One::Sin, exp);
    all.push((sin, |x, y| (y / (x * 0.1 + 3.0).ln()).exp().sin()));
    let less = w.two(Two::Subtract, sin, exp);
    all.push((less, |x, y| {
        let e = (y / (x * 0.1 + 3.0).ln()).exp();
        e.sin() - e
    }));
    let wanted: Vec<Id> = all.iter().map(|x| w.for_all(x.0, &[i])).collect();
    let p = w.end().unwrap();
    let (x, y) = (numbers(N, 1), numbers(N, 2));
    let given = HashMap::from([(a, x.clone()), (b, y.clone())]);
    let tables = Reference::new(&p, &Float, PATIENCE, HashMap::new()).run(&given, &wanted).unwrap();
    for (k, (table, (_, of))) in tables.iter().zip(&all).enumerate() {
        let mut largest = 0f64;
        for r in 0..N {
            let found = of(x[r] as f32, y[r] as f32) as f64;
            let exact = shown(&table.numbers[r]);
            assert!(table.accepts(r, found), "value {k} at {r}: {found}, not {exact} ± {:e}", table.errors[r].error);
            largest = largest.max((found - exact).abs() / table.errors[r].error);
        }
        assert!(largest > 0.1, "value {k}: the limit is {} times what happens", 1.0 / largest);
    }
}

/// A result too large for its format is the infinity with its sign, and no other number.
#[test]
fn a_result_that_is_too_large_accepts_only_its_infinity() {
    let mut w = Writing::new();
    let x = given(&mut w, REAL, &[4]);
    let i = index(&mut w, 4);
    let at = w.read(x, &[i]);
    let exp = w.one(One::Exp, at);
    let zero = w.number(0.0);
    let opposite = w.two(Two::Subtract, zero, exp);
    let [exps, opposites] = [exp, opposite].map(|y| w.for_all(y, &[i]));
    let k = index(&mut w, 4);
    let term = w.read(x, &[k]);
    let total = sum(&mut w, k, term);
    let p = w.end().unwrap();
    let run = |numbers: [f64; 4], wanted| Reference::new(&p, &Float, PATIENCE, HashMap::new()).run(&HashMap::from([(x, numbers.to_vec())]), &[wanted]).unwrap().remove(0);
    let all = [f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 0.0, 1.0, f32::MAX as f64];
    let accepted = |table: &trognon_reference::run::Table, rank| all.map(|x| table.accepts(rank, x));
    let only_infinity = [true, false, false, false, false, false];

    let table = run([100.0, 1e5, 1.0, -1e5], exps);
    assert_eq!(accepted(&table, 0), only_infinity);
    assert_eq!(accepted(&table, 1), only_infinity);
    assert!(table.accepts(2, 1f32.exp() as f64) && !table.accepts(2, f64::INFINITY));
    assert_eq!(accepted(&table, 3), [false, false, false, true, false, false]);
    // What is calculated from an infinity that may or may not be there is not followed.
    assert_eq!(accepted(&run([100.0, 0.0, 0.0, 0.0], opposites), 0), [true; 6]);

    let large = 3e38;
    assert_eq!(accepted(&run([large, large, 0.0, 0.0], total), 0), only_infinity);
    assert_eq!(accepted(&run([-large, -large, 0.0, 0.0], total), 0), [false, true, false, false, false, false]);
    // In another order, this sum goes past the largest number before it comes back.
    let table = run([large, large, -large, 0.0], total);
    assert_eq!([large as f32 as f64, f64::INFINITY, f64::NEG_INFINITY, 0.0].map(|x| table.accepts(0, x)), [true, true, false, false]);
}

/// A table that grows starts with the numbers and with the size of the table before it.
#[test]
fn a_table_that_grows_from_another_one_keeps_all_of_it() {
    let mut w = Writing::new();
    let (start, new, to, place) = (given(&mut w, REAL, &[3]), given(&mut w, REAL, &[1]), given(&mut w, Set::Natural, &[1]), given(&mut w, Set::Natural, &[]));
    let runs = w.runs();
    let run = w.within(runs);
    let old = w.before(run, start);
    let kept = w.replace(old, new, &[to]);
    w.next(old, kept);
    let place_now = w.read(place, &[]);
    let read = w.read(kept, &[place_now]);
    let p = w.end().unwrap();
    let mut reference = Reference::new(&p, &Float, PATIENCE, HashMap::new());
    let mut run = |x: f64, at: f64, read_at: f64| {
        let given = HashMap::from([(start, vec![1.0, 2.0, 3.0]), (new, vec![x]), (to, vec![at]), (place, vec![read_at])]);
        reference.run(&given, &[read]).map(|found| all(&found[0]))
    };
    assert_near(&run(10.0, 0.0, 2.0).unwrap(), &[3.0]);
    assert_near(&run(20.0, 3.0, 2.0).unwrap(), &[3.0]);
    assert_near(&run(30.0, 1.0, 3.0).unwrap(), &[20.0]);
    assert_near(&run(30.0, 1.0, 0.0).unwrap(), &[10.0]);
}

/// A taken table that grows has its start where nobody wrote, in this run and in the next one.
#[test]
fn a_taken_table_that_grows_has_its_start_where_nobody_wrote() {
    let mut w = Writing::new();
    let (new, to) = (given(&mut w, REAL, &[1]), given(&mut w, Set::Natural, &[1]));
    let (runs, start, i) = (w.runs(), w.number(0.5), index(&mut w, 4));
    let run = w.within(runs);
    let old = w.before(run, start);
    let kept = w.replace(old, new, &[to]);
    w.next(old, kept);
    let read = w.read(kept, &[i]);
    let result = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    let mut reference = Reference::new(&p, &Float, PATIENCE, HashMap::new());
    let places: Vec<Vec<u64>> = (0..4).map(|x| vec![x]).collect();
    for (x, at, sizes, taken, expected) in [
        (7.0, 1.0, vec![2], vec![0.5, 7.0], [0.5, 7.0, 0.5, 0.5]),
        (9.0, 0.0, vec![2], vec![9.0, 7.0], [9.0, 7.0, 0.5, 0.5]),
    ] {
        let given = HashMap::from([(new, vec![x]), (to, vec![at])]);
        // What is kept is found again from the run before.
        assert_near(&all(&reference.at(&given, result, &places).unwrap()), &expected);
        reference.take(kept, sizes, &taken);
        let found = reference.at(&given, result, &places).unwrap();
        assert_near(&all(&found), &expected);
        assert!((0..4).all(|k| found.accepts(k, expected[k]) && !found.accepts(k, expected[k] + 1.0)));
        reference.follow();
    }
}

/// A table of 3 numbers grows by one place at a time, because a place in between would have no number.
#[test]
fn a_place_that_nobody_wrote_is_outside() {
    let mut w = Writing::new();
    let (three, two) = (w.number(3.0), w.number(2.0));
    let i = w.within(three);
    let twice = w.two(Two::Multiply, i, two);
    let start = w.for_all(twice, &[i]);
    let (new, to, place) = (given(&mut w, REAL, &[1]), given(&mut w, Set::Natural, &[1]), given(&mut w, Set::Natural, &[]));
    let runs = w.runs();
    let run = w.within(runs);
    let old = w.before(run, start);
    let written = w.replace(old, new, &[to]);
    w.next(old, written);
    let place_now = w.read(place, &[]);
    let read = w.read(written, &[place_now]);
    let p = w.end().unwrap();
    let run = |to_now: f64, at: f64| once(&p, HashMap::from([(new, vec![7.0]), (to, vec![to_now]), (place, vec![at])]), read);
    assert_eq!(run(3.0, 3.0).unwrap(), [7.0]);
    assert_eq!(run(3.0, 2.0).unwrap(), [4.0]);
    assert!(matches!(run(3.0, 4.0), Err(Failure::Outside(_))));
    assert!(matches!(run(4.0, 3.0), Err(Failure::Outside(_))));
}
