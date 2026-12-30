//! Parts that do not need each other are sent to the hardware together, and the others are not (ADR 0063).

use std::{collections::HashMap, sync::atomic::Ordering, time::Duration};
use trognon::runtime::plan::{backend::Backend, sequential::{Given, Sequential}};
use trognon_program::{Format, Id, Program, Set, Two, Writing};
use trognon_tests::{author::numbers, machines, timed::Timed};

const COUNT: usize = 1000;
const RUNS: usize = 5;

/// Runs it several times, because the first run is what says how long each part takes. Gives how many times several parts
/// were sent at once, on each hardware. The machine counts as one without a limit, because a part that took long once, on a busy
/// machine, would cut the next run in more pieces (ADR 0064).
fn sent_together(p: &Program, wanted: &[Id], right: impl Fn(usize, usize) -> f64) -> Vec<usize> {
    let mut all = vec![];
    for (on, _) in machines() {
        let mut machine = Sequential::new(p.clone(), on, Duration::MAX, &HashMap::new()).unwrap();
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

/// Each part reads backwards what the one before it wrote, and all of them do not fit in one piece of work. So several pieces
/// are sent, and one that would begin too early would read numbers that are not there yet.
#[test]
fn a_piece_that_is_sent_early_still_runs_after_the_one_it_needs() {
    const PARTS: usize = 24;
    const LONG: usize = 1 << 20;
    let mut w = Writing::new();
    let (count, one, last) = (w.number(LONG as f64), w.number(1.0), w.number(LONG as f64 - 1.0));
    let mut wanted = vec![];
    for k in 0..PARTS {
        let i = w.within(count);
        let back = w.two(Two::Subtract, last, i);
        let x = if k == 0 { i } else { w.read(wanted[k - 1], &[back]) };
        let x = w.two(Two::Add, x, one);
        wanted.push(w.for_all(x, &[i]));
    }
    let p = w.end().unwrap();
    let right = |k: usize, i: usize| (if k % 2 == 0 { i } else { LONG - 1 - i } + k + 1) as f64;
    for k in 0..machines().len() {
        let take = || machines().into_iter().nth(k).unwrap().0;
        // The time of all the parts, from a run where each one goes alone or is known.
        let (on, times) = Timed::new(take());
        let limit = on.longest();
        let mut machine = Sequential::new(p.clone(), Box::new(on), limit, &HashMap::new()).unwrap();
        machine.run(&Given::default(), &wanted).unwrap();
        times.lock().unwrap().clear();
        machine.run(&Given::default(), &wanted).unwrap();
        let all: Duration = times.lock().unwrap().iter().sum();
        drop(machine);
        // A piece takes half of the limit at most, so there are at least four.
        let (on, _) = Timed::new(take());
        let interface = on.facts().iter().find(|x| x.0 == "gpu.interface").map(|x| x.1.clone());
        let most = on.most();
        let mut machine = Sequential::new(p.clone(), Box::new(on), limit.min(all / 2), &HashMap::new()).unwrap();
        for run in 0..RUNS {
            let found = machine.run(&Given::default(), &wanted).unwrap();
            for (k, (&id, bytes)) in wanted.iter().zip(&found).enumerate() {
                let wrong = numbers(&p, id, bytes).into_iter().enumerate().find(|(i, x)| *x != right(k, *i));
                assert_eq!(wrong, None, "result {k}, run {run}");
            }
        }
        let most = most.load(Ordering::Relaxed);
        if interface.as_deref() == Some("cuda") {
            assert_eq!(most, 2, "no piece was sent while another one ran, so this test saw nothing");
        } else {
            // The others wait for each piece before they send the next one, so only the results are looked at.
            assert!(most < 2, "pieces are sent while another one runs on {interface:?} too, so this test has to ask for it");
        }
    }
}

/// Each step of a recursion adds as many numbers as a table says. The last step has a thousand times more of them than the ones
/// before, so what these took says nothing of it, and the run still has to end.
#[test]
fn a_step_that_is_longer_than_the_one_before_is_done() {
    const ROWS: usize = 4;
    const COUNTS: [u32; 6] = [1, 1, 1, 1, 1, 1000];
    let mut w = Writing::new();
    let [rows, steps, zero, one, end] = [ROWS as f64, COUNTS.len() as f64, 0.0, 1.0, ROWS as f64 - 1.0].map(|x| w.number(x));
    let counts = w.given(Set::Natural, &[steps]);
    let first = w.given(Set::Real(Format::Real32), &[rows]);
    let (t, i) = (w.within(steps), w.within(rows));
    let start = w.read(first, &[i]);
    let state = w.before(t, start);
    let row = w.for_all(state, &[i]);
    let count = w.read(counts, &[t]);
    let k = w.within(count);
    let (next, is_before_end) = (w.two(Two::Add, i, one), w.two(Two::Less, i, end));
    let place = w.choose(is_before_end, next, zero);
    let term = w.read(row, &[place]);
    let sum = w.before(k, zero);
    let more = w.two(Two::Add, sum, term);
    w.next(sum, more);
    let new = w.last(sum);
    w.next(state, new);
    let last = w.last(state);
    let result = w.for_all(last, &[i]);
    let p = w.end().unwrap();
    let bytes = |all: &[[u8; 4]]| all.concat();
    let given = Given {
        tables: [(counts, bytes(&COUNTS.map(u32::to_le_bytes))), (first, bytes(&[1.0, 2.0, 3.0, 4.0].map(f32::to_le_bytes)))].into(),
        ..Given::default()
    };
    for k in 0..machines().len() {
        let (p, given, (say, hear)) = (p.clone(), given.clone(), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let on = machines().into_iter().nth(k).unwrap().0;
            let longest = on.longest();
            let mut machine = Sequential::new(p.clone(), on, longest, &HashMap::new()).unwrap();
            for _ in 0..RUNS {
                let found = machine.run(&given, &[result]).unwrap();
                say.send(numbers(&p, result, &found[0])).unwrap();
            }
        });
        for run in 0..RUNS {
            let found = hear.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|x| panic!("run {run} does not end: {x}"));
            for (i, x) in found.into_iter().enumerate() {
                assert_eq!(x, 1000.0 * ((i + COUNTS.len()) % ROWS + 1) as f64, "number {i}, run {run}");
            }
        }
    }
}
