//! Whole programs with the basic operations alone, compared with the reference (ADR 0058, ADR 0073).

use std::collections::HashMap;
use trognon::kernel_selection::basic_operations::parts::{Store, store};
use trognon::hardware::backend::Backend;
use trognon::kernel_selection::fastest_plan::planner::{Given, Stop};
use trognon::hardware::run::Sequential;
use trognon_user_program::{Format, Id, One, Program, Set, Step, Two, Writing};
use trognon_reference::{
    limit::Hardware,
    run::{Patience, Reference},
    value::Around,
};
use trognon_tests::{LONGEST, Random, bytes, machines};

const PATIENCE: Patience = Patience { bits: 2048, depth: 20_000 };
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

/// The numbers of one run.
#[derive(Default)]
struct Run {
    sizes: Vec<(Id, u32)>,
    reals: Vec<(Id, Vec<f32>)>,
    naturals: Vec<(Id, Vec<u32>)>,
}

fn numbers(p: &Program, id: Id, found: &[u8]) -> Vec<f64> {
    let wide = |x: &[u8]| f64::from_le_bytes(x.try_into().unwrap());
    match store(p, id) {
        Store::Real(Format::Real32) => found.chunks(4).map(|x| f32::from_le_bytes(x.try_into().unwrap()) as f64).collect(),
        Store::Natural => found.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as f64).collect(),
        Store::Wide => found.chunks(8).map(wide).collect(),
        other => panic!("these tests do not read {other:?}"),
    }
}

fn shown(x: &Around) -> f64 {
    match x {
        Around::Real(b) => b.low.to_f64(),
        Around::Zero(_) => 0.0,
        Around::Infinity => f64::INFINITY,
        Around::MinusInfinity => f64::NEG_INFINITY,
        Around::Nan => f64::NAN,
    }
}

/// Runs the program on this machine and with the reference, and says what differs.
fn wrong(on: Box<dyn Backend>, hardware: &'static (dyn Hardware + Sync), p: &Program, wanted: Id, runs: &[Run]) -> Option<String> {
    assert!(p.ids().all(|id| !matches!(p.step(id), Step::Constant { .. })), "these tests give everything at each run");
    let mut reference = Reference::new(p, hardware, PATIENCE, HashMap::new());
    let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
    for (k, run) in runs.iter().enumerate() {
        let (mut here, mut there) = (Given::default(), HashMap::new());
        for &(id, x) in &run.sizes {
            here.sizes.insert(id, x);
            there.insert(id, vec![x as f64]);
        }
        for (id, x) in &run.reals {
            here.tables.insert(*id, bytes(x).to_vec());
            there.insert(*id, x.iter().map(|&x| x as f64).collect());
        }
        for (id, x) in &run.naturals {
            here.tables.insert(*id, bytes(x).to_vec());
            there.insert(*id, x.iter().map(|&x| x as f64).collect());
        }
        let expected = reference.run(&there, &[wanted]).expect("the reference can answer").remove(0);
        let found = match machine.run(&here, &[wanted]) {
            Ok(found) => numbers(p, wanted, &found[0]),
            Err(stop) => return Some(format!("run {k}: {stop:?}")),
        };
        if found.len() != expected.numbers.len() {
            return Some(format!("run {k}: {} numbers instead of {}", found.len(), expected.numbers.len()));
        }
        let bad: Vec<usize> = (0..found.len()).filter(|&i| !expected.accepts(i, found[i])).collect();
        if let Some(&i) = bad.first() {
            return Some(format!("run {k}: {} of {} numbers, first at {i}: {:e} instead of {:e}", bad.len(), found.len(), found[i], shown(&expected.numbers[i])));
        }
    }
    None
}
fn check(name: &str, p: &Program, wanted: Id, runs: &[Run]) {
    let all: Vec<String> = machines().into_iter().filter_map(|(on, hardware)| wrong(on, hardware, p, wanted, runs)).collect();
    assert!(all.is_empty(), "{name}: {}", all.join("\n"));
}
fn reals(random: &mut Random, count: usize) -> Vec<f32> {
    (0..count).map(|_| random.real()).collect()
}

/// softmax(q kᵀ) v, where each row reads the rows up to its own.
#[test]
fn attention() {
    const T: usize = 7;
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
    let mut random = Random(1);
    let run = Run { reals: tables.iter().map(|&x| (x, reals(&mut random, T * N))).collect(), ..Run::default() };
    check("attention", &p, result, &[run]);
}

/// A state where each step mixes the numbers of the step before, and that goes from one run to the next.
#[test]
fn a_state_that_mixes_its_numbers_and_is_kept() {
    const N: usize = 4;
    let mut w = Writing::new();
    let tokens = w.at_most(6);
    let width = w.number(N as f64);
    let (x, m) = (w.given(REAL, &[tokens, width]), given(&mut w, REAL, &[N, N]));
    let (runs, zero) = (w.runs(), w.number(0.0));
    let run = w.within(runs);
    let kept = w.before(run, zero);
    let (t, i, j) = (w.within(tokens), w.within(width), w.within(width));
    let start = w.read(kept, &[i]);
    let state = w.before(t, start);
    // The state at j, and not at i: it is read through a table.
    let row = w.for_all(state, &[i]);
    let (a, b) = (w.read(m, &[i, j]), w.read(row, &[j]));
    let term = w.two(Two::Multiply, a, b);
    let mixed = sum(&mut w, j, term);
    let new = w.read(x, &[t, i]);
    let next = w.two(Two::Add, mixed, new);
    w.next(state, next);
    let last = w.last(state);
    let last = w.for_all(last, &[i]);
    w.next(kept, last);
    let result = w.for_all(next, &[t, i]);
    let p = w.end().unwrap();
    let mut random = Random(2);
    let runs: Vec<Run> = [3, 1, 6]
        .iter()
        .map(|&n| Run { sizes: vec![(tokens, n)], reals: vec![(x, reals(&mut random, n as usize * N)), (m, reals(&mut random, N * N))], ..Run::default() })
        .collect();
    check("state", &p, result, &runs);
}

/// A place read in a table is outside for some rows. It is an error only where it is chosen (ADR 0053).
#[test]
fn a_place_outside_fails_only_when_it_is_read() {
    let mut w = Writing::new();
    let (x, places) = (given(&mut w, REAL, &[4]), given(&mut w, Set::Natural, &[5]));
    let i = index(&mut w, 5);
    let (place, four, zero) = (w.read(places, &[i]), w.number(4.0), w.number(0.0));
    let (is_inside, read) = (w.two(Two::Less, place, four), w.read(x, &[place]));
    let safe = w.choose(is_inside, read, zero);
    let (safe, risky) = (w.for_all(safe, &[i]), w.for_all(read, &[i]));
    let p = w.end().unwrap();
    let run = |places: Vec<u32>, all: Id| Run { reals: vec![(x, vec![1.5, 2.5, 3.5, 4.5])], naturals: vec![(all, places)], ..Run::default() };
    check("safe", &p, safe, &[run(vec![3, 9, 0, 4, 1], places)]);
    check("inside", &p, risky, &[run(vec![3, 2, 0, 0, 1], places)]);
    for (on, _) in machines() {
        let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
        let mut now = Given::default();
        now.tables.insert(x, bytes(&[1f32, 2.0, 3.0, 4.0]).to_vec());
        now.tables.insert(places, bytes(&[3u32, 2, 9, 0, 1]).to_vec());
        match machine.run(&now, &[risky]) {
            Err(Stop::Outside(found)) => assert_eq!((found.step, found.place, found.size), (read.0, 9.0, 4)),
            other => panic!("{other:?}"),
        }
        // The same program runs again at once.
        now.tables.insert(places, bytes(&[3u32, 2, 1, 0, 1]).to_vec());
        assert_eq!(machine.run(&now, &[risky]).unwrap()[0], bytes(&[4f32, 3.0, 2.0, 1.0, 2.0]));
    }
}

/// At each step of a state, a few corrections come one after the other, and each one mixes the numbers of the one before.
#[test]
fn a_recursion_that_mixes_its_numbers_inside_another_one() {
    const T: usize = 5;
    const C: usize = 3;
    const N: usize = 4;
    let mut w = Writing::new();
    let (key, x) = (given(&mut w, REAL, &[T, C, N]), given(&mut w, REAL, &[T, N]));
    let (t, c, n, m) = (index(&mut w, T), index(&mut w, C), index(&mut w, N), index(&mut w, N));
    let zero = w.number(0.0);
    let state = w.before(t, zero);
    let new = w.read(x, &[t, n]);
    let start = w.two(Two::Add, state, new);
    let inner = w.before(c, start);
    let row = w.for_all(inner, &[n]);
    let (a, b) = (w.read(row, &[m]), w.read(key, &[t, c, m]));
    let term = w.two(Two::Multiply, a, b);
    let product = sum(&mut w, m, term);
    let k = w.read(key, &[t, c, n]);
    let change = w.two(Two::Multiply, product, k);
    let next = w.two(Two::Subtract, inner, change);
    w.next(inner, next);
    let after = w.last(inner);
    w.next(state, after);
    let result = w.for_all(after, &[t, n]);
    let p = w.end().unwrap();
    let mut random = Random(3);
    let run = Run { reals: vec![(key, reals(&mut random, T * C * N)), (x, reals(&mut random, T * N))], ..Run::default() };
    check("inside", &p, result, &[run]);
}

/// What each person says is kept, and grows at another speed for each one. The last row written at a place wins.
#[test]
fn a_table_that_grows_from_one_run_to_the_next() {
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
    let mut random = Random(4);
    // Each pair is a person and a position. One is written twice, one is far from the others.
    let runs: [&[(u32, u32)]; 4] = [&[(0, 0), (0, 1), (1, 0)], &[(1, 1), (2, 0), (1, 1)], &[(2, 3), (0, 2), (5, 0)], &[(1, 2)]];
    let runs: Vec<Run> = runs
        .iter()
        .map(|all| Run {
            sizes: vec![(tokens, all.len() as u32)],
            reals: vec![(x, reals(&mut random, all.len()))],
            naturals: vec![(person, all.iter().map(|x| x.0).collect()), (position, all.iter().map(|x| x.1).collect())],
        })
        .collect();
    check("grows", &p, result, &runs);
}

/// Rows that come in any order, for persons who say more or less, some of them nothing. Where nobody wrote, there is the
/// start (ADR 0054).
#[test]
fn what_is_kept_for_each_person_is_right() {
    const MOST: usize = 9;
    for seed in 0..60 {
        let mut random = Random(seed);
        // One or two places before the last one, for example a person, or a person and a layer.
        let (count, is_wide, is_twice) = (2 + seed as usize % 2, seed / 2 % 2 == 0, seed / 4 % 2 == 0);
        let mut w = Writing::new();
        let (most, width) = (w.at_most(MOST as u32), w.number(3.0));
        let (t, i) = (w.within(most), w.within(width));
        let (runs, start) = (w.runs(), w.number(0.5));
        let run = w.within(runs);
        let old = w.before(run, start);
        let (mut places, mut rows) = (vec![], vec![]);
        let mut all = old;
        for _ in 0..1 + is_twice as usize {
            let mine: Vec<Id> = (0..count).map(|_| w.given(Set::Natural, &[most])).collect();
            let sizes = [most, width];
            let x = w.given(REAL, &sizes[..1 + is_wide as usize]);
            all = w.replace(all, x, &mine);
            places.extend(mine);
            rows.push(x);
        }
        w.next(old, all);
        let asked: Vec<Id> = (0..count).map(|_| w.given(Set::Natural, &[most])).collect();
        let mut at: Vec<Id> = asked.iter().map(|&x| w.read(x, &[t])).collect();
        let mut indices = vec![t];
        if is_wide {
            at.push(i);
            indices.push(i);
        }
        let (new, before, two) = (w.read(all, &at), w.read(old, &at), w.number(2.0));
        let twice = w.two(Two::Multiply, before, two);
        let both = w.two(Two::Add, new, twice);
        let result = w.for_all(both, &indices);
        let p = w.end().unwrap();
        let runs: Vec<Run> = (0..4)
            .map(|_| {
                let n = 1 + random.below(MOST as u32) as usize;
                // The first places are few, so that rows are written again, and the last one can leave holes.
                let mut place = |k: usize| if k % count == count - 1 { random.below(12) } else { random.below(4) };
                let naturals = places.iter().chain(&asked).enumerate().map(|(k, &id)| (id, (0..n).map(|_| place(k)).collect())).collect();
                Run { sizes: vec![(most, n as u32)], reals: rows.iter().map(|&x| (x, reals(&mut random, if is_wide { n * 3 } else { n }))).collect(), naturals }
            })
            .collect();
        check(&format!("program {seed}"), &p, result, &runs);
    }
}
