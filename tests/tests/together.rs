//! Parts that do not need each other are sent to the hardware together, and the others are not (ADR 0063).

use std::collections::HashMap;
use trognon::runtime::plan::sequential::{Given, Sequential};
use trognon_program::{Id, Program, Two, Writing};
use trognon_tests::{author::numbers, machines};

const COUNT: usize = 1000;
const RUNS: usize = 5;

/// Runs it several times, because the first run is what says how long each part takes. Gives how many times several parts
/// were sent at once, on each hardware.
fn sent_together(p: &Program, wanted: &[Id], right: impl Fn(usize, usize) -> f64) -> Vec<usize> {
    let mut all = vec![];
    for (on, _) in machines() {
        let longest = on.longest();
        let mut machine = Sequential::new(p.clone(), on, longest, &HashMap::new()).unwrap();
        for run in 0..RUNS {
            let found = machine.run(&Given::default(), wanted).unwrap();
            for (k, (&id, bytes)) in wanted.iter().zip(&found).enumerate() {
                for (i, x) in numbers(p, id, bytes).into_iter().enumerate() {
                    assert_eq!(x, right(k, i), "result {k}, number {i}, run {run}");
                }
            }
        }
        all.push(machine.side_by_side());
    }
    all
}

#[test]
fn parts_that_do_not_need_each_other_run_together() {
    let mut w = Writing::new();
    let count = w.number(COUNT as f64);
    let wanted: Vec<Id> = (0..4)
        .map(|k| {
            let (i, more) = (w.within(count), w.number(k as f64));
            let x = w.two(Two::Add, i, more);
            w.for_all(x, &[i])
        })
        .collect();
    for times in sent_together(&w.end().unwrap(), &wanted, |k, i| (i + k) as f64) {
        // Only the first run has to send them one by one.
        assert_eq!(times, RUNS - 1);
    }
}

#[test]
fn a_part_never_runs_beside_the_one_it_needs() {
    let mut w = Writing::new();
    let (count, one) = (w.number(COUNT as f64), w.number(1.0));
    let mut wanted = vec![];
    for k in 0..4 {
        let i = w.within(count);
        let x = if k == 0 { i } else { w.read(wanted[k - 1], &[i]) };
        let x = w.two(Two::Add, x, one);
        wanted.push(w.for_all(x, &[i]));
    }
    for times in sent_together(&w.end().unwrap(), &wanted, |k, i| (i + k + 1) as f64) {
        assert_eq!(times, 0);
    }
}
