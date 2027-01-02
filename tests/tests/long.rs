//! Programs that are absurdly long. They have to run, in pieces that leave the screen usable (ADR 0064). Their results are
//! known in advance and are whole numbers, which the hardware calculates exactly, so nothing here needs the reference.

use std::collections::HashMap;
use trognon::kernel_selection::fastest_plan::planner::Given;
use trognon::hardware::run::Sequential;
use trognon_user_program::{Id, Program, Two, Writing};
use trognon_tests::{author::numbers, machines, say, timed::Timed};

/// Another program can take the hardware during a piece, so a piece that is too long is looked at again.
const TRIES: usize = 3;

fn check(p: &Program, wanted: Id, right: impl Fn(usize) -> f64) {
    for k in 0..machines().len() {
        let limit = machines()[k].0.longest();
        let mut longest = vec![];
        while longest.len() < TRIES && longest.last().is_none_or(|x| *x > limit) {
            let (on, times) = Timed::new(machines().into_iter().nth(k).unwrap().0);
            let mut machine = Sequential::new(p.clone(), Box::new(on), limit, &HashMap::new()).unwrap();
            let found = numbers(p, wanted, &machine.run(&Given::default(), &[wanted]).expect("it is long, and it is right")[0]);
            for (i, &x) in found.iter().enumerate() {
                assert_eq!(x, right(i), "at {i}");
            }
            let times = times.lock().unwrap();
            longest.push(*times.iter().max().unwrap());
            say(&format!("{} pieces, the longest took {:?}, and the limit is {limit:?}", times.len(), longest.last().unwrap()));
        }
        assert!(*longest.last().unwrap() <= limit, "each time, a piece was too long: {longest:?}, and the limit is {limit:?}");
    }
}

/// 20,000 steps, one after the other, that add 1 and take it away.
#[test]
fn thousands_of_steps() {
    let mut w = Writing::new();
    let (four, one) = (w.number(4.0), w.number(1.0));
    let i = w.within(four);
    let mut x = i;
    for _ in 0..10_000 {
        let more = w.two(Two::Add, x, one);
        x = w.two(Two::Subtract, more, one);
    }
    let result = w.for_all(x, &[i]);
    check(&w.end().unwrap(), result, |i| i as f64);
}

/// The same steps, for the place of a number in a table.
#[test]
fn a_place_that_needs_thousands_of_steps() {
    let mut w = Writing::new();
    let (four, one) = (w.number(4.0), w.number(1.0));
    let (i, j) = (w.within(four), w.within(four));
    let double = w.two(Two::Add, j, j);
    let table = w.for_all(double, &[j]);
    let mut place = i;
    for _ in 0..10_000 {
        let more = w.two(Two::Add, place, one);
        place = w.two(Two::Subtract, more, one);
    }
    let read = w.read(table, &[place]);
    let result = w.for_all(read, &[i]);
    check(&w.end().unwrap(), result, |i| 2.0 * i as f64);
}

/// A few lines that turn ten million times.
#[test]
fn a_loop_that_turns_very_long() {
    let mut w = Writing::new();
    let (four, two, one, count) = (w.number(4.0), w.number(2.0), w.number(1.0), w.number(1e7));
    let (i, k) = (w.within(four), w.within(count));
    // It goes up at each even step, and down at the next one.
    let half = w.two(Two::Divide, k, two);
    let whole = w.one(trognon_user_program::One::Floor, half);
    let is_even = w.two(Two::Equal, half, whole);
    let before = w.before(k, i);
    let (up, down) = (w.two(Two::Add, before, one), w.two(Two::Subtract, before, one));
    let next = w.choose(is_even, up, down);
    w.next(before, next);
    let last = w.last(before);
    let result = w.for_all(last, &[i]);
    check(&w.end().unwrap(), result, |i| i as f64);
}

/// Many results, each with a long sum: four billion additions.
#[test]
fn many_results_that_are_long() {
    const SIDE: usize = 1024;
    let mut w = Writing::new();
    let (side, count, zero) = (w.number(SIDE as f64), w.number(4096.0), w.number(0.0));
    let (i, j, k) = (w.within(side), w.within(side), w.within(count));
    // How many k are below i + j.
    let limit = w.two(Two::Add, i, j);
    let is_below = w.two(Two::Less, k, limit);
    let before = w.before(k, zero);
    let next = w.two(Two::Add, before, is_below);
    w.next(before, next);
    let last = w.last(before);
    let result = w.for_all(last, &[i, j]);
    check(&w.end().unwrap(), result, |at| (at / SIDE + at % SIDE) as f64);
}

/// Thousands of conditions, each one inside the one before.
#[test]
fn thousands_of_conditions() {
    let mut w = Writing::new();
    let (four, one, zero) = (w.number(4.0), w.number(1.0), w.number(0.0));
    let i = w.within(four);
    let mut x = i;
    for k in 0..5_000 {
        // The condition is never true, and the value that is chosen is the one from before, plus 1 then minus 1.
        let limit = w.number(-1.0 - k as f64);
        let is_never = w.two(Two::Less, i, limit);
        let what = if k % 2 == 0 { Two::Add } else { Two::Subtract };
        let next = w.two(what, x, one);
        x = w.choose(is_never, zero, next);
    }
    let result = w.for_all(x, &[i]);
    check(&w.end().unwrap(), result, |i| i as f64);
}
