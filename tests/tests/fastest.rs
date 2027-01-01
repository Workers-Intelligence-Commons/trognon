//! On the hardware, the plan that Trognon takes is the fastest one (ADR 0062). Each program here has a plan that is much
//! faster than the others, so that what changes between two measures of one plan cannot hide it.

use std::{collections::HashMap, time::Duration};
use trognon::hardware::backend::Backend;
use trognon::kernel_selection::fastest_plan::planner::{Given, Ways};
use trognon::hardware::run::Sequential;
use trognon::kernel_selection::basic_operations::parts::Origin;
use trognon_user_program::{Id, One, Program, Two, Writing};
use trognon_tests::{machines, say, timed::{Times, Timed}};

/// How many times each plan is measured, once the first runs found how large its pieces can be.
const MEASURES: usize = 5;
const BEFORE: usize = 2;
/// Another program can take the hardware during a measure, so a program that fails is measured again.
const TRIES: usize = 3;

fn measured(times: &Times, mut run: impl FnMut()) -> Vec<Duration> {
    (0..BEFORE + MEASURES)
        .map(|_| {
            times.lock().unwrap().clear();
            run();
            times.lock().unwrap().iter().sum()
        })
        .skip(BEFORE)
        .collect()
}

/// Whether each measure of `a` is shorter than each one of `b`.
fn is_faster(a: &[Duration], b: &[Duration]) -> bool {
    a.iter().max() < b.iter().min()
}

fn check(name: &str, p: &Program, wanted: &[Id]) {
    for k in 0..machines().len() {
        let mut faults = vec![];
        while faults.len() < TRIES {
            let Err(fault) = compared(name, p, wanted, k) else { break };
            say(&fault);
            faults.push(fault);
        }
        assert!(faults.len() < TRIES, "each time, something is wrong:\n{}", faults.join("\n"));
    }
}

fn compared(name: &str, p: &Program, wanted: &[Id], k: usize) -> Result<(), String> {
    let (on, times) = Timed::new(machines().into_iter().nth(k).unwrap().0);
    let longest = on.longest();
    let mut machine = Sequential::new(p.clone(), Box::new(on), longest, &HashMap::new()).unwrap();
    let given = Given::default();
    let first = machine.choices(wanted).unwrap();
    assert!((1..=4).contains(&first.len()), "{name}: {} values can have a table or not", first.len());
    let mut plans: Vec<(Ways, Vec<Duration>)> = vec![];
    for which in 0..1usize << first.len() {
        let ways: Ways = first.iter().enumerate().map(|(k, &(id, _))| (id, if which >> k & 1 == 1 { Origin::Table } else { Origin::Again })).collect();
        let found = measured(&times, || drop(machine.run_with(&given, wanted, &ways).unwrap()));
        plans.push((ways, found));
    }
    let taken = measured(&times, || drop(machine.run(&given, wanted).unwrap()));
    for (ways, found) in &plans {
        say(&format!("{name}: {:?} {found:?}", ways.iter().map(|x| x.1).collect::<Vec<_>>()));
    }
    say(&format!("{name}: taken {taken:?}"));
    let best = plans.iter().min_by_key(|x| x.1.iter().min()).expect("there is at least one plan");
    if !plans.iter().any(|x| is_faster(&best.1, &x.1)) {
        return Err(format!("{name}: no plan is clearly faster, so this program shows nothing"));
    }
    match plans.iter().find(|x| is_faster(&x.1, &taken)) {
        Some((ways, found)) => Err(format!("{name}: the plan {ways:?} takes {found:?}, and the one that was taken {taken:?}")),
        None => Ok(()),
    }
}

/// Each result reads all the numbers of a value that is long to calculate, so this value needs a table.
#[test]
fn a_long_value_that_is_read_often_gets_a_table() {
    let mut w = Writing::new();
    let (side, steps, zero) = (w.number(512.0), w.number(256.0), w.number(0.0));
    let (i, j, k) = (w.within(side), w.within(side), w.within(steps));
    let more = w.two(Two::Add, j, k);
    // Between 0 and 1, so that nothing becomes infinite.
    let most = w.number(1024.0);
    let small = w.two(Two::Divide, more, most);
    let root = w.one(One::Exp, small);
    let before = w.before(k, zero);
    let next = w.two(Two::Add, before, root);
    w.next(before, next);
    let long = w.last(before);
    let all = w.before(j, zero);
    let product = w.two(Two::Multiply, long, i);
    let next = w.two(Two::Add, all, product);
    w.next(all, next);
    let sum = w.last(all);
    let result = w.for_all(sum, &[i]);
    check("read often", &w.end().unwrap(), &[result]);
}

/// Each number of a large value is short to calculate and is read once, so a table would only cost time.
#[test]
fn a_short_value_that_is_read_once_gets_no_table() {
    let mut w = Writing::new();
    let (side, wide, zero) = (w.number(512.0), w.number(8192.0), w.number(0.0));
    let (i, j) = (w.within(side), w.within(wide));
    // A recursion of one step, because only what a recursion gives can have a table or not.
    let one = w.number(1.0);
    let step = w.within(one);
    let start = w.before(step, i);
    let next = w.two(Two::Add, start, j);
    w.next(start, next);
    let short = w.last(start);
    let before = w.before(j, zero);
    let next = w.two(Two::Add, before, short);
    w.next(before, next);
    let sum = w.last(before);
    let result = w.for_all(sum, &[i]);
    check("read once", &w.end().unwrap(), &[result]);
}
