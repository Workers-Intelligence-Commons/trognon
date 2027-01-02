//! Nothing is read or written outside of a memory, also in the trials and in a run that fails (ADR 0053). The processor plays the
//! hardware here, because it can look at each address.

use std::{collections::HashMap, sync::{Arc, atomic::{AtomicU64, Ordering}}, time::Duration};
use trognon::kernel_selection::basic_operations::base::PIECES;
use trognon::kernel_selection::fastest_plan::planner::{Given, Stop};
use trognon::hardware::run::Sequential;
use trognon::kernel_selection::basic_operations::parts::Origin;
use trognon_user_program::{Id, Inside, Kind, One, Program, Range, Set, Step, Two, Writing};
use trognon_tests::{
    Random,
    author::{asked, given, numbers, written},
    processor::Processor,
    shared_out,
};

/// Runs a program, and gives its numbers, or nothing when it reads outside of a table. It runs with the plan that Trognon takes,
/// then with a table for each value that can have one, then with none of these tables.
fn run(p: &Program, wanted: Id, given: &Given) -> Option<Vec<f64>> {
    let mut given = given.clone();
    let constants: HashMap<Id, Vec<u8>> = given.tables.extract_if(|id, _| matches!(p.step(*id), Step::Constant { .. })).collect();
    let constants: HashMap<Id, &[u8]> = constants.iter().map(|(id, x)| (*id, &x[..])).collect();
    let new = || {
        let (on, wrong) = Processor::new();
        (Sequential::new(p.clone(), Box::new(on), Duration::MAX, &constants).unwrap(), wrong)
    };
    // Only programs that keep nothing between two runs can be asked to take a plan.
    let keeps = p.ids().any(|id| matches!(p.step(id), Step::Before { .. }) && p.is_along_runs(id));
    let mut all = vec![];
    for way in [None, Some(Origin::Table), Some(Origin::Again)].into_iter().take(if keeps { 1 } else { 3 }) {
        let (mut machine, wrong) = new();
        let found = match way {
            None => machine.run(&given, &[wanted]),
            Some(way) => {
                let mut ways = machine.choices(&[wanted]).unwrap();
                ways.iter_mut().for_each(|x| x.1 = way);
                machine.run_with(&given, &[wanted], &ways)
            }
        };
        let wrong = wrong.lock().unwrap();
        assert!(wrong.is_empty(), "{} times outside with the way {way:?}, first: {}", wrong.len(), wrong[0]);
        all.push(match found {
            Ok(found) => Some(numbers(p, wanted, &found[0])),
            Err(Stop::Outside(_)) => None,
            Err(stop) => panic!("{stop:?} with the way {way:?}"),
        });
    }
    assert!(all.iter().all(|x| x.is_none() == all[0].is_none()), "a run fails with one plan and not with another");
    // Whole numbers are the same whatever the plan, or one of them read a wrong place of the right memory.
    if p.known(wanted).kind == Kind::Whole {
        assert!(all.iter().all(|x| *x == all[0]), "two plans give different numbers: {all:?}");
    }
    all.swap_remove(0)
}

fn sum(w: &mut Writing, i: Id, x: Id) -> Id {
    let zero = w.number(0.0);
    let before = w.before(i, zero);
    let next = w.two(Two::Add, before, x);
    w.next(before, next);
    w.last(before)
}
fn naturals(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// r(i, k) = Σ v(i, j) k for j < l(i), where v(i, j) is worth a table. `size` writes l(i).
fn with_sizes(size: impl FnOnce(&mut Writing, Id) -> Id) -> (Program, Id) {
    let mut w = Writing::new();
    let [eight, one] = [8.0, 1.0].map(|x| w.number(x));
    let (i, k, m) = (w.within(eight), w.within(eight), w.within(eight));
    let l = size(&mut w, i);
    let j = w.within(l);
    let far = w.two(Two::Multiply, i, j);
    let term = w.two(Two::Add, far, m);
    let all = sum(&mut w, m, term);
    let v = w.two(Two::Add, one, all);
    let term = w.two(Two::Multiply, v, k);
    let all = sum(&mut w, j, term);
    let r = w.for_all(all, &[i, k]);
    (w.end().unwrap(), r)
}

/// The size of a row comes from a read that fails, for every row or for some. The room of the rows follows from the sizes that are
/// known, and a thread that failed takes another size.
#[test]
fn a_size_that_fails_reads_inside() {
    let mut names = None;
    let (p, r) = with_sizes(|w, i| {
        let (four, from) = (w.number(4.0), w.at_most(8));
        let t = w.constant(Set::Natural, &[four]);
        w.holds(t, Range::new(3.0, 3.0));
        names = Some((t, from));
        let place = w.two(Two::Add, i, from);
        w.read(t, &[place])
    });
    let (t, from) = names.unwrap();
    let given = Given { sizes: [(from, 4)].into(), tables: [(t, naturals(&[3; 4]))].into(), ..Given::default() };
    assert_eq!(run(&p, r, &given), None);

    let mut table = None;
    let (p, r) = with_sizes(|w, i| {
        let [four, eight, one] = [4.0, 8.0, 1.0].map(|x| w.number(x));
        let t = w.given(Set::Natural, &[four]);
        table = Some(t);
        let there = w.read(t, &[i]);
        let is_small = w.two(Two::Less, there, eight);
        let left = w.two(Two::Subtract, eight, there);
        w.choose(is_small, left, one)
    });
    let given = Given { tables: [(table.unwrap(), naturals(&[7; 4]))].into(), ..Given::default() };
    assert_eq!(run(&p, r, &given), None);
}

/// A part is measured with tables that nobody calculated. Their numbers are still some that they can have.
#[test]
fn a_part_that_is_measured_reads_inside() {
    let mut w = Writing::new();
    let [eight, three] = [8.0, 3.0].map(|x| w.number(x));
    let a = w.given(Set::Natural, &[eight]);
    let (i, j, k) = (w.within(eight), w.within(eight), w.within(eight));
    let more = w.two(Two::Add, i, three);
    let m = w.for_all(more, &[i]);
    let place = w.read(m, &[j]);
    let place = w.two(Two::Subtract, place, three);
    let x = w.read(a, &[place]);
    let y = w.read(a, &[k]);
    let term = w.two(Two::Multiply, y, k);
    let all = sum(&mut w, k, term);
    let value = w.two(Two::Add, x, all);
    let result = w.for_all(value, &[j]);
    let p = w.end().unwrap();
    let given = Given { tables: [(a, naturals(&[1; 8]))].into(), ..Given::default() };
    assert_eq!(run(&p, result, &given), Some(vec![29.0; 8]));
}

/// Hardware rounds a whole number above 2⁵³, so what is true of the maths can be false of the place that it calculates. Each of
/// these places is inside by the maths, and the rounded one is outside: it has to be looked at.
#[test]
fn a_place_that_is_rounded_reads_inside() {
    // What is left of a large number divided by 7.
    let mut w = Writing::new();
    let [count, seven, by] = [8.0, 7.0, 2_654_435_761.0].map(|x| w.number(x));
    let (t, a) = (w.given(Set::Natural, &[count]), w.given(Set::Natural, &[seven]));
    let i = w.within(count);
    let x = w.read(t, &[i]);
    let large = w.two(Two::Multiply, x, by);
    let quotient = w.two(Two::Divide, large, seven);
    let quotient = w.one(One::Floor, quotient);
    let all = w.two(Two::Multiply, seven, quotient);
    let rest = w.two(Two::Subtract, large, all);
    let read = w.read(a, &[rest]);
    let result = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    let given = Given { tables: [(t, naturals(&[3_383_498_348; 8])), (a, naturals(&[1; 7]))].into(), ..Given::default() };
    run(&p, result, &given);

    // A number that comes and goes: 2⁶⁰.
    let mut w = Writing::new();
    let [count, far] = [200.0, 2f64.powi(60)].map(|x| w.number(x));
    let a = w.given(Set::Natural, &[count]);
    let i = w.within(count);
    let place = w.two(Two::Add, i, far);
    let place = w.two(Two::Subtract, place, far);
    let read = w.read(a, &[place]);
    let result = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    run(&p, result, &Given { tables: [(a, naturals(&[1; 200]))].into(), ..Given::default() });

    // A quotient that is rounded to 32 bits before its whole part is taken.
    let mut w = Writing::new();
    let [one, four, most, by, zero] = [1.0, 4.0, 2f64.powi(27), 2f64.powi(25), 0.0].map(|x| w.number(x));
    let (t, a) = (w.constant(Set::Natural, &[one]), w.given(Set::Natural, &[four]));
    w.holds(t, Range::new(0.0, 2f64.powi(27) - 1.0));
    let i = w.within(one);
    let x = w.read(t, &[i]);
    let quotient = w.two(Two::Divide, x, by);
    let is_there = w.two(Two::Less, x, most);
    let quotient = w.choose(is_there, quotient, zero);
    let place = w.one(One::Floor, quotient);
    let read = w.read(a, &[place]);
    let result = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    run(&p, result, &Given { tables: [(t, naturals(&[(1 << 27) - 1])), (a, naturals(&[1; 4]))].into(), ..Given::default() });
}

/// What an earlier run kept can have fewer numbers than this run reads, here directly, through a copy, and through a table where
/// a row is written. A place that the program reads in a table can be outside of what was kept too.
#[test]
fn what_an_earlier_run_kept_is_read_inside() {
    for way in 0..4 {
        let mut w = Writing::new();
        let (n, runs, zero, one) = (w.at_most(8), w.runs(), w.number(0.0), w.number(1.0));
        let (x, far) = (w.given(Set::Natural, &[n]), w.given(Set::Natural, &[n]));
        let (run, i, first) = (w.within(runs), w.within(n), w.within(one));
        let kept = w.before(run, x);
        w.next(kept, x);
        let zeros = w.for_all(zero, &[first]);
        let from = match way {
            1 => w.copy(kept, 0, false),
            2 => w.replace(kept, zeros, &[zeros]),
            _ => kept,
        };
        let place = if way == 3 { w.read(far, &[i]) } else { i };
        let read = w.read(from, &[place]);
        let result = w.for_all(read, &[i]);
        let p = w.end().unwrap();
        let (on, wrong) = Processor::new();
        let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
        let mut run = |x_now: &[u32], far_now: &[u32]| {
            let given = Given { sizes: [(n, x_now.len() as u32)].into(), tables: [(x, naturals(x_now)), (far, naturals(far_now))].into(), ..Given::default() };
            machine.run(&given, &[result]).map(|x| numbers(&p, result, &x[0]))
        };
        let first = if way == 2 { 0.0 } else { 5.0 };
        assert_eq!(run(&[5, 6], &[0, 1]), Ok(vec![first, 6.0]), "way {way}");
        let found = if way == 3 { run(&[7, 8], &[0, 7]) } else { run(&[1, 2, 3, 4], &[0, 1, 2, 3]) };
        assert!(matches!(found, Err(Stop::Outside(_))), "way {way}: {found:?}");
        assert_eq!(run(&[7, 8], &[0, 1]), Ok(vec![first, 6.0]), "way {way}: the failed run kept nothing");
        assert!(wrong.lock().unwrap().is_empty(), "way {way}: {}", wrong.lock().unwrap()[0]);
    }
}

/// The whole part of a quotient above 2⁵³ is one too far for some numbers.
#[test]
fn a_large_quotient_reads_inside() {
    let mut w = Writing::new();
    let [three, far, less] = [3.0, 3.0 * 2f64.powi(52) + 2.0, 2f64.powi(52) + 1.0].map(|x| w.number(x));
    let a = w.given(Set::Natural, &[three]);
    let i = w.within(three);
    let x = w.two(Two::Add, i, far);
    let quotient = w.two(Two::Divide, x, three);
    let quotient = w.one(One::Floor, quotient);
    let place = w.two(Two::Subtract, quotient, less);
    let read = w.read(a, &[place]);
    let result = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    assert!(p.inside(read).contains(&Inside::Unsure));
    run(&p, result, &Given { tables: [(a, naturals(&[1; 3]))].into(), ..Given::default() });
}

/// A size that goes through a real number is rounded, and not in the same way by the processor. The one of the hardware counts
/// for the room too, and each plan gives the same numbers.
#[test]
fn a_size_made_from_real_numbers_is_the_same_everywhere() {
    let mut n = None;
    let (p, r) = with_sizes(|w, _| {
        let count = w.at_most(200);
        n = Some(count);
        let part = w.number(0.29);
        let x = w.two(Two::Multiply, count, part);
        w.one(One::Floor, x)
    });
    // 100 × 0.29 is under 29 in 64 bits, and 29 in 32 bits.
    assert!(run(&p, r, &Given { sizes: [(n.unwrap(), 100)].into(), ..Given::default() }).is_some());
}

/// A run that takes more steps than the one before stops, and goes on later. What is calculated from it waits.
#[test]
fn numbers_that_are_not_there_yet_are_no_places() {
    let mut w = Writing::new();
    let [eight, three, zero, one, two] = [8.0, 3.0, 0.0, 1.0, 2.0].map(|x| w.number(x));
    let (t, a) = (w.given(Set::Natural, &[eight]), w.given(Set::Natural, &[three]));
    let (i, j) = (w.within(eight), w.within(eight));
    let count = w.read(t, &[i]);
    let k = w.within(count);
    let before = w.before(k, zero);
    let is_small = w.two(Two::Less, before, two);
    let next = w.choose(is_small, two, one);
    w.next(before, next);
    let last = w.last(before);
    let m = w.for_all(last, &[i]);
    let place = w.read(m, &[j]);
    let read = w.read(a, &[place]);
    let r = w.for_all(read, &[j]);
    let p = w.end().unwrap();
    let (on, wrong) = Processor::new();
    let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
    for steps in [1, 1, 1000] {
        let given = Given { tables: [(t, naturals(&[steps; 8])), (a, naturals(&[10, 11, 12]))].into(), ..Given::default() };
        let found = numbers(&p, r, &machine.run(&given, &[r]).unwrap()[0]);
        // 2, then 1, then 2 again.
        assert_eq!(found, vec![if steps % 2 == 0 { 11.0 } else { 12.0 }; 8]);
    }
    let wrong = wrong.lock().unwrap();
    assert!(wrong.is_empty(), "{} times outside, first: {}", wrong.len(), wrong[0]);
}

/// A code that is cut can have a table for a condition, and a trial does not know what it holds. The place that it protects is
/// then looked at.
#[test]
fn a_condition_that_has_a_table_protects_nothing_in_a_trial() {
    let mut w = Writing::new();
    let [eight, three, two, zero] = [8.0, 3.0, 2.0, 0.0].map(|x| w.number(x));
    let a = w.given(Set::Natural, &[three]);
    let (i, k) = (w.within(eight), w.within(three));
    let place = w.two(Two::Multiply, i, two);
    let is_far = w.two(Two::Less, two, place);
    let read = w.read(a, &[place]);
    let x = w.choose(is_far, zero, read);
    let y = w.read(a, &[k]);
    let term = w.two(Two::Multiply, y, k);
    let all = sum(&mut w, k, term);
    let value = w.two(Two::Add, x, all);
    let r = w.for_all(value, &[i]);
    let p = w.end().unwrap();
    for most in 1..6 {
        let (on, wrong) = Processor::new();
        let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
        machine.cut_codes_at(most);
        let found = numbers(&p, r, &machine.run(&Given { tables: [(a, naturals(&[5, 6, 7]))].into(), ..Given::default() }, &[r]).unwrap()[0]);
        assert_eq!(found, [25.0, 27.0, 20.0, 20.0, 20.0, 20.0, 20.0, 20.0]);
        let wrong = wrong.lock().unwrap();
        assert!(wrong.is_empty(), "cut at {most}: {} times outside, first: {}", wrong.len(), wrong[0]);
    }
}

/// Runs a program with the plan that Trognon takes, whole and with codes cut in several ways, and compares its numbers.
fn cut(p: &Program, wanted: Id, given: &Given, right: &[f64]) {
    // The last one is the least that a machine can choose by itself.
    for most in [None, Some(1), Some(2), Some(3), Some(4), Some(5), Some(PIECES.len())] {
        let (on, wrong) = Processor::new();
        let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
        if let Some(most) = most {
            machine.cut_codes_at(most);
        }
        let found = machine.run(given, &[wanted]).unwrap();
        assert!(!machine.taken().is_empty(), "cut at {most:?}: nothing was measured");
        let wrong = wrong.lock().unwrap();
        assert!(wrong.is_empty(), "cut at {most:?}: {} times outside, first: {}", wrong.len(), wrong[0]);
        assert_eq!(numbers(p, wanted, &found[0]), right, "cut at {most:?}");
    }
}
/// x + Σ a(k) k, so that a trial has something to choose.
fn with_a_sum(w: &mut Writing, x: Id, a: Id, count: Id) -> Id {
    let k = w.within(count);
    let y = w.read(a, &[k]);
    let term = w.two(Two::Multiply, y, k);
    let all = sum(w, k, term);
    w.two(Two::Add, x, all)
}

/// The table of a recursion made step by step holds its start too, which can be a number that no next value is.
#[test]
fn the_next_value_of_a_recursion_is_a_place_inside() {
    let mut w = Writing::new();
    let [eight, nine, one, zero] = [8.0, 9.0, 1.0, 0.0].map(|x| w.number(x));
    let (g, a) = (w.given(Set::Natural, &[one]), w.given(Set::Natural, &[eight]));
    let six = w.at_most(6);
    let k = w.within(eight);
    let start = w.read(g, &[zero]);
    let x = w.before(k, start);
    let is_small = w.two(Two::Less, x, nine);
    let next = w.choose(is_small, eight, one);
    w.next(x, next);
    let place = w.two(Two::Subtract, next, one);
    let read = w.read(a, &[place]);
    let value = with_a_sum(&mut w, read, a, six);
    let r = w.for_all(value, &[k]);
    let p = w.end().unwrap();
    let given = Given { sizes: [(six, 6)].into(), tables: [(g, naturals(&[3])), (a, naturals(&[1, 2, 3, 4, 5, 6, 7, 8]))].into(), ..Given::default() };
    // 8, and 2 + 6 + 12 + 20 + 30.
    cut(&p, r, &given, &[78.0; 8]);
}

/// A part of a place can have a table of its own, and the condition that protects the place is calculated without it.
#[test]
fn a_place_made_from_a_table_is_looked_at_in_a_trial() {
    for way in 0..3 {
        let mut w = Writing::new();
        let [eight, four, two, one, zero] = [8.0, 4.0, 2.0, 1.0, 0.0].map(|x| w.number(x));
        let (a, m) = (w.given(Set::Natural, &[eight]), w.given(Set::Natural, &[one]));
        let i = w.within(four);
        let twice = w.two(Two::Multiply, i, two);
        let x = match way {
            0 => w.two(Two::Add, twice, i),
            1 => {
                let is_small = w.two(Two::Less, i, two);
                w.choose(is_small, i, twice)
            }
            _ => {
                let more = w.read(m, &[zero]);
                let x = w.two(Two::Add, i, more);
                w.two(Two::Add, x, more)
            }
        };
        let is_there = w.two(Two::Less, zero, i);
        let place = w.two(Two::Subtract, x, one);
        let read = w.read(a, &[place]);
        let x = w.choose(is_there, read, zero);
        let value = with_a_sum(&mut w, x, a, eight);
        let r = w.for_all(value, &[i]);
        let p = w.end().unwrap();
        let given = Given { tables: [(a, naturals(&[1, 2, 3, 4, 5, 6, 7, 8])), (m, naturals(&[0]))].into(), ..Given::default() };
        let right = [[0, 3, 6, 9], [0, 1, 4, 6], [0, 1, 2, 3]][way].map(|x| x as f64 + 168.0);
        if way == 0 {
            // The last place is outside: 3 × 3 − 1.
            let (on, wrong) = Processor::new();
            let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
            machine.cut_codes_at(2);
            assert!(matches!(machine.run(&given, &[r]), Err(Stop::Outside(_))));
            assert!(wrong.lock().unwrap().is_empty());
            continue;
        }
        cut(&p, r, &given, &right);
    }
}

/// The same number can be in a place and in the size of its table, or in a place and in the number of steps that leads to it. When
/// only one of them comes from a table, they do not cancel.
#[test]
fn a_number_on_both_sides_is_looked_at_in_a_trial() {
    for way in 0..9 {
        let mut w = Writing::new();
        let [eight, four, three, two, one] = [8.0, 4.0, 3.0, 2.0, 1.0].map(|x| w.number(x));
        let (a, i, n) = (w.given(Set::Natural, &[eight]), w.within(eight), w.at_most(100));
        let x = match way {
            0..4 => {
                // A table of 8 − n mod 4 numbers, read at its last ones.
                let less = rest(&mut w, n, four);
                let size = w.two(Two::Subtract, eight, less);
                let q = w.within(size);
                let twice = w.two(Two::Multiply, q, two);
                let t = w.for_all(if way % 2 == 0 { twice } else { q }, &[q]);
                let last = w.two(Two::Subtract, size, one);
                let back = if way < 2 { rest(&mut w, i, four) } else { rest(&mut w, i, two) };
                let place = w.two(Two::Subtract, last, back);
                w.read(t, &[place])
            }
            4 | 5 => {
                // The sum of a from i mod 4 to 7, step by step.
                let first = rest(&mut w, i, if way == 4 { four } else { three });
                let limit = w.two(Two::Subtract, eight, first);
                let k = w.within(limit);
                let place = w.two(Two::Add, first, k);
                let read = w.read(a, &[place]);
                sum(&mut w, k, read)
            }
            6 => {
                // What a recursion holds is a place, and the next value does not follow from it.
                let k = w.within(four);
                let before = w.before(k, i);
                let far = w.two(Two::Multiply, i, three);
                let next = rest(&mut w, far, eight);
                w.next(before, next);
                let read = w.read(a, &[before]);
                sum(&mut w, k, read)
            }
            _ => {
                // As many steps as a table has numbers, 5, for a table of the program and for one that Trognon makes.
                let less = rest(&mut w, n, four);
                let size = w.two(Two::Subtract, eight, less);
                let (q, k) = (w.within(size), w.within(size));
                let number = |w: &mut Writing, q: Id| {
                    let m = w.within(eight);
                    let read = w.read(a, &[m]);
                    let term = w.two(Two::Multiply, read, q);
                    sum(w, m, term)
                };
                let read = if way == 7 {
                    let x = number(&mut w, q);
                    let t = w.for_all(x, &[q]);
                    w.read(t, &[k])
                } else {
                    number(&mut w, k)
                };
                let term = w.two(Two::Multiply, read, i);
                sum(&mut w, k, term)
            }
        };
        let x = w.two(Two::Add, x, i);
        let value = with_a_sum(&mut w, x, a, eight);
        let r = w.for_all(value, &[i]);
        let Ok(p) = w.end() else { panic!("way {way}") };
        let given = Given { sizes: [(n, 35)].into(), tables: [(a, naturals(&[1, 2, 3, 4, 5, 6, 7, 8]))].into(), ..Given::default() };
        println!("way {way}");
        let right = run(&p, r, &given).expect("nothing is outside");
        cut(&p, r, &given, &right);
    }
}

/// x − by ⌊x / by⌋
fn rest(w: &mut Writing, x: Id, by: Id) -> Id {
    let quotient = w.two(Two::Divide, x, by);
    let quotient = w.one(One::Floor, quotient);
    let less = w.two(Two::Multiply, quotient, by);
    w.two(Two::Subtract, x, less)
}

/// The rows of a triangle are as long as their rank, and how many there are comes from a table. A trial goes to rows that no run has.
#[test]
fn a_triangle_whose_size_comes_from_a_table_is_read_inside() {
    for way in 0..4 {
        let mut w = Writing::new();
        let [eight, ten, six, five, three, two, one] = [8.0, 10.0, 6.0, 5.0, 3.0, 2.0, 1.0].map(|x| w.number(x));
        let (a, j) = (w.given(Set::Natural, &[eight]), w.within(eight));
        let more = w.two(Two::Add, j, five);
        let m = w.for_all(more, &[j]);
        let seven = w.read(m, &[two]);
        let limit = match way {
            0 => {
                // 10 less the 8 steps of a sum whose number of steps is a sum too.
                let k = w.within(eight);
                let read = w.read(a, &[k]);
                let term = w.two(Two::Add, read, one);
                let steps = sum(&mut w, k, term);
                let k = w.within(steps);
                let term = w.two(Two::Less, j, ten);
                let steps = sum(&mut w, k, term);
                w.two(Two::Subtract, ten, steps)
            }
            1 => w.two(Two::Subtract, ten, seven),
            _ => {
                let is_small = w.two(Two::Less, seven, six);
                w.choose(is_small, ten, three)
            }
        };
        let i = w.within(limit);
        let size = if way < 3 { w.two(Two::Add, i, one) } else { w.size_of(i) };
        let q = w.within(size);
        let k = w.within(eight);
        let read = w.read(a, &[k]);
        let term = w.two(Two::Add, read, q);
        let v = sum(&mut w, k, term);
        let (x, right) = if way < 3 {
            let term = w.two(Two::Multiply, v, j);
            let row = sum(&mut w, q, term);
            (sum(&mut w, i, row), [8.0, 32.0, 32.0][way])
        } else {
            let t = w.for_all(v, &[q]);
            let last = w.two(Two::Subtract, limit, one);
            let read = w.read(t, &[last]);
            (w.two(Two::Multiply, read, j), 16.0)
        };
        let r = w.for_all(x, &[j]);
        let p = w.end().unwrap_or_else(|x| panic!("way {way}: {x:?}"));
        let given = Given { tables: [(a, naturals(&[0; 8]))].into(), ..Given::default() };
        println!("way {way}");
        cut(&p, r, &given, &(0..8).map(|j| right * j as f64).collect::<Vec<_>>());
    }
}

/// A size that the hardware calculates is asked also while a part of the program is searched alone.
#[test]
fn a_size_is_asked_while_a_part_is_searched() {
    let mut w = Writing::new();
    let [eight, five, two, one, zero] = [8.0, 5.0, 2.0, 1.0, 0.0].map(|x| w.number(x));
    let (a, i, j, z) = (w.given(Set::Natural, &[eight]), w.within(eight), w.within(eight), w.within(one));
    let more = w.two(Two::Add, i, five);
    let m = w.for_all(more, &[i]);
    let size = w.read(m, &[two]);
    let (q, k) = (w.within(size), w.within(eight));
    let read = w.read(a, &[k]);
    let term = w.two(Two::Add, read, q);
    let v = sum(&mut w, k, term);
    let all = sum(&mut w, q, v);
    let t = w.for_all(all, &[z]);
    let first = w.read(t, &[zero]);
    let k = w.within(eight);
    let read = w.read(a, &[k]);
    let term = w.two(Two::Add, read, j);
    let all = sum(&mut w, k, term);
    let x = w.two(Two::Add, first, all);
    let r = w.for_all(x, &[j]);
    let p = w.end().unwrap();
    let given = Given { tables: [(a, naturals(&[0; 8]))].into(), ..Given::default() };
    // 8 × (0 + 1 + … + 6), and 8 j.
    cut(&p, r, &given, &[168.0, 176.0, 184.0, 192.0, 200.0, 208.0, 216.0, 224.0]);
}

/// The last y numbers of a table of n, at q + (n − y), are inside because both y are the same number. How many threads there are
/// follows from the real y, and a trial calculates the place from another one.
#[test]
fn a_place_after_what_is_left_out_is_looked_at_in_a_trial() {
    for way in 0..3 {
        let mut w = Writing::new();
        let [eight, ten, six, five, three, two, one] = [8.0, 10.0, 6.0, 5.0, 3.0, 2.0, 1.0].map(|x| w.number(x));
        let (a, j) = (w.given(Set::Natural, &[eight]), w.within(eight));
        let count = [12, 10, 10][way];
        let n = w.number(count as f64);
        let b = w.given(Set::Natural, &[n]);
        let k = w.within(eight);
        let read = w.read(a, &[k]);
        let term = w.two(Two::Add, read, one);
        let steps = sum(&mut w, k, term);
        let y = match way {
            0 => {
                let more = w.two(Two::Add, j, five);
                let m = w.for_all(more, &[j]);
                w.read(m, &[two])
            }
            1 => {
                let is_small = w.two(Two::Less, steps, six);
                w.choose(is_small, three, ten)
            }
            _ => {
                let k = w.within(steps);
                let before = w.before(k, three);
                w.next(before, ten);
                w.last(before)
            }
        };
        let (q, left) = (w.within(y), w.two(Two::Subtract, n, y));
        let place = w.two(Two::Add, q, left);
        let read = w.read(b, &[place]);
        let t = w.for_all(read, &[q]);
        let read = w.read(t, &[two]);
        let x = w.two(Two::Add, read, j);
        let x = with_a_sum(&mut w, x, a, eight);
        let r = w.for_all(x, &[j]);
        let p = w.end().unwrap_or_else(|x| panic!("way {way}: {x:?}"));
        let given = Given { tables: [(a, naturals(&[0; 8])), (b, naturals(&(0..count).collect::<Vec<_>>()))].into(), ..Given::default() };
        println!("way {way}");
        let first = [7, 2, 2][way];
        cut(&p, r, &given, &(first..first + 8).map(|x| x as f64).collect::<Vec<_>>());
    }
}

/// With less memory than at the first run, the search starts again with the tables that the run was given. How many threads there
/// are follows from their numbers, so the trials read these numbers too.
#[test]
fn a_later_run_with_less_memory_is_searched_with_what_it_was_given() {
    let mut w = Writing::new();
    let [four, eight, twelve, many, one, two] = [4.0, 8.0, 12.0, 64.0, 1.0, 2.0].map(|x| w.number(x));
    let [a, b, u] = [eight, twelve, four].map(|x| w.given(Set::Natural, &[x]));
    let j = w.within(eight);
    let read = w.read(u, &[one]);
    let y = rest(&mut w, read, eight);
    let (q, left) = (w.within(y), w.two(Two::Subtract, twelve, y));
    let place = w.two(Two::Add, q, left);
    let read = w.read(b, &[place]);
    let t = w.for_all(read, &[q]);
    let read = w.read(t, &[two]);
    let mut x = w.two(Two::Add, read, j);
    for is_times_j in [false, true] {
        let (k, m) = (w.within(many), w.within(eight));
        let read = w.read(a, &[m]);
        let term = w.two(Two::Multiply, read, k);
        let v = sum(&mut w, m, term);
        let term = if is_times_j { w.two(Two::Multiply, v, j) } else { v };
        let all = sum(&mut w, k, term);
        x = w.two(Two::Add, x, all);
    }
    let r = w.for_all(x, &[j]);
    let p = w.end().unwrap();
    let given = Given { tables: [(a, naturals(&[0; 8])), (b, naturals(&(0..12).collect::<Vec<_>>())), (u, naturals(&[7; 4]))].into(), ..Given::default() };
    let right: Vec<f64> = (7..15).map(f64::from).collect();
    let mut ran = 0;
    for bytes in (100..2_000).step_by(100) {
        let room = Arc::new(AtomicU64::new(1 << 28));
        let (on, wrong) = Processor::with_room(room.clone());
        let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
        assert_eq!(numbers(&p, r, &machine.run(&given, &[r]).unwrap()[0]), right);
        room.store(bytes, Ordering::Relaxed);
        match machine.run(&given, &[r]) {
            Ok(found) => {
                assert_eq!(numbers(&p, r, &found[0]), right, "{bytes} bytes");
                ran += 1;
            }
            Err(x) => assert_eq!(x, Stop::NoRoom, "{bytes} bytes"),
        }
        let wrong = wrong.lock().unwrap();
        assert!(wrong.is_empty(), "{bytes} bytes: {} times outside, first: {}", wrong.len(), wrong[0]);
    }
    assert!(ran > 0, "no run had enough memory");
}

/// The code of the first plan is longer when each of its choices is given to it. It is not too long for that.
#[test]
fn the_first_plan_is_never_too_long_to_be_measured() {
    let mut w = Writing::new();
    let [four, six, zero] = [4.0, 6.0, 0.0].map(|x| w.number(x));
    let (u, i, n) = (w.given(Set::Natural, &[four]), w.within(six), w.at_most(20));
    let mut all = zero;
    for _ in 0..8 {
        let k = w.within(six);
        let before = w.before(k, n);
        w.next(before, four);
        let s = w.last(before);
        let k = w.within(six);
        let (b, d) = (w.before(k, n), w.before(k, s));
        let place = rest(&mut w, s, four);
        let read = w.read(u, &[place]);
        w.next(b, d);
        w.next(d, read);
        let y = w.last(b);
        let k = w.within(n);
        let before = w.before(k, i);
        w.next(before, y);
        let p = w.last(before);
        let k = w.within(six);
        let before = w.before(k, zero);
        let next = w.two(Two::Add, p, s);
        w.next(before, next);
        let x = w.last(before);
        all = w.two(Two::Add, all, x);
    }
    let r = w.for_all(all, &[i]);
    let p = w.end().unwrap();
    let given = Given { sizes: [(n, 9)].into(), tables: [(u, naturals(&[3; 4]))].into(), ..Given::default() };
    // 8 × (3 + 4)
    cut(&p, r, &given, &[56.0; 6]);
}

/// As many rows are written as their table has, and a trial can think that it has more.
#[test]
fn rows_are_written_from_inside_of_their_tables() {
    let mut w = Writing::new();
    let [eight, four] = [8.0, 4.0].map(|x| w.number(x));
    let (n, a) = (w.at_most(100), w.given(Set::Natural, &[eight]));
    let less = rest(&mut w, n, four);
    let size = w.two(Two::Subtract, eight, less);
    let (q, i) = (w.within(size), w.within(eight));
    let x = with_a_sum(&mut w, q, a, eight);
    let rows = w.for_all(x, &[q]);
    let places = w.for_all(q, &[q]);
    let t = w.replace(a, rows, &[places]);
    let x = w.read(t, &[i]);
    let x = with_a_sum(&mut w, x, a, eight);
    let r = w.for_all(x, &[i]);
    let p = w.end().unwrap();
    let given = Given { sizes: [(n, 35)].into(), tables: [(a, naturals(&[0; 8]))].into(), ..Given::default() };
    cut(&p, r, &given, &[0.0, 1.0, 2.0, 3.0, 4.0, 0.0, 0.0, 0.0]);
}

/// The steps of a recursion are in a table, and each of its steps reads the one before at another place.
#[test]
fn the_steps_of_a_recursion_are_read_inside() {
    let mut w = Writing::new();
    let [eight, four, one] = [8.0, 4.0, 1.0].map(|x| w.number(x));
    let (n, a, i) = (w.at_most(100), w.given(Set::Natural, &[eight]), w.within(eight));
    let less = rest(&mut w, n, four);
    let size = w.two(Two::Subtract, eight, less);
    let (k, j) = (w.within(four), w.within(size));
    let before = w.before(k, j);
    let all = w.for_all(before, &[j]);
    let last = w.two(Two::Subtract, size, one);
    let back = w.two(Two::Subtract, last, j);
    let there = w.read(all, &[back]);
    let next = w.two(Two::Add, there, one);
    w.next(before, next);
    let last = w.last(before);
    let x = sum(&mut w, j, last);
    let x = w.two(Two::Add, x, i);
    let x = with_a_sum(&mut w, x, a, eight);
    let r = w.for_all(x, &[i]);
    let p = w.end().unwrap();
    let given = Given { sizes: [(n, 35)].into(), tables: [(a, naturals(&[0; 8]))].into(), ..Given::default() };
    // 0 + 1 + 2 + 3 + 4, and 4 for each of the five.
    cut(&p, r, &given, &[30.0, 31.0, 32.0, 33.0, 34.0, 35.0, 36.0, 37.0]);
}

/// i − 4 ⌊i / 4⌋ is under 4 only when both i are the same number.
#[test]
fn a_remainder_whose_quotient_has_a_table_is_looked_at_in_a_trial() {
    let mut w = Writing::new();
    let [eight, four, many] = [8.0, 4.0, 16.0].map(|x| w.number(x));
    let (a, t) = (w.given(Set::Natural, &[eight]), w.given(Set::Natural, &[four]));
    let i = w.within(many);
    let quotient = w.two(Two::Divide, i, four);
    let quotient = w.one(One::Floor, quotient);
    let less = w.two(Two::Multiply, quotient, four);
    let place = w.two(Two::Subtract, i, less);
    let read = w.read(t, &[place]);
    let value = with_a_sum(&mut w, read, a, eight);
    let r = w.for_all(value, &[i]);
    let p = w.end().unwrap();
    assert!(!p.inside(read).contains(&Inside::Unsure));
    let given = Given { tables: [(a, naturals(&[0; 8])), (t, naturals(&[5, 6, 7, 8]))].into(), ..Given::default() };
    cut(&p, r, &given, &[5.0, 6.0, 7.0, 8.0].repeat(4));
}

/// The room of a table follows from the real numbers. A trial calculates its size again from numbers that nobody calculated.
#[test]
fn a_size_made_from_a_table_is_the_one_of_the_room() {
    for is_recursion in [true, false] {
        let mut w = Writing::new();
        let [eight, five, two, one, zero] = [8.0, 5.0, 2.0, 1.0, 0.0].map(|x| w.number(x));
        let (a, i) = (w.given(Set::Natural, &[eight]), w.within(eight));
        let all = w.at_most(100);
        let less = if is_recursion {
            let before = w.before(i, zero);
            let is_small = w.two(Two::Less, before, i);
            let next = w.choose(is_small, i, before);
            w.next(before, next);
            w.last(before)
        } else {
            let more = w.two(Two::Add, i, five);
            let t = w.for_all(more, &[i]);
            w.read(t, &[two])
        };
        // Both are 7.
        let size = w.two(Two::Subtract, all, less);
        let place = w.two(Two::Subtract, size, one);
        let q = w.within(size);
        let twice = w.two(Two::Multiply, q, two);
        let t = w.for_all(twice, &[q]);
        let j = w.within(eight);
        let read = w.read(t, &[place]);
        let x = w.two(Two::Add, read, j);
        let value = with_a_sum(&mut w, x, a, eight);
        let r = w.for_all(value, &[j]);
        let p = w.end().unwrap();
        let given = Given { sizes: [(all, 20)].into(), tables: [(a, naturals(&[0; 8]))].into(), ..Given::default() };
        cut(&p, r, &given, &[24.0, 25.0, 26.0, 27.0, 28.0, 29.0, 30.0, 31.0]);
    }
}

/// Above 2⁵³, the processor and the hardware can give two whole parts to one quotient. The one of the hardware counts for the room.
#[test]
fn a_size_made_from_a_large_quotient_is_the_same_everywhere() {
    let mut w = Writing::new();
    let [one, three, nine, eleven, twelve] = [1.0, 3.0, 9.0, 11.0, 12.0].map(|x| w.number(x));
    let (n, m) = (w.at_most(u32::MAX), w.at_most(u32::MAX));
    // n m + (n − 1) is under n (m + 1), but the division alone gives m + 1.
    let (all, less) = (w.two(Two::Multiply, n, m), w.two(Two::Subtract, n, one));
    let all = w.two(Two::Add, all, less);
    let quotient = w.two(Two::Divide, all, n);
    let quotient = w.one(One::Floor, quotient);
    let is_right = w.two(Two::Equal, quotient, m);
    let size = w.choose(is_right, twelve, eleven);
    let (j, k, i) = (w.within(size), w.within(three), w.within(three));
    let term = w.two(Two::Multiply, j, k);
    let value = sum(&mut w, k, term);
    let t = w.for_all(value, &[j]);
    let place = w.two(Two::Add, i, nine);
    let read = w.read(t, &[place]);
    let r = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    let given = Given { sizes: [(n, (1 << 31) + 3), (m, 1 << 22)].into(), ..Given::default() };
    assert_eq!(run(&p, r, &given), Some(vec![27.0, 30.0, 33.0]));
}

/// The same for random programs. Some of their runs fail.
#[test]
fn no_random_program_reads_outside() {
    let (first, count) = asked();
    let all = shared_out(first..first + count, |seed| {
        let Some((p, wanted, size, tables)) = written(seed) else { return (0, 0) };
        let mut random = Random(seed + 1);
        let (mut right, mut errors, mut all_given) = (0, 0, vec![]);
        for _ in 0..2 {
            let n = 1 + random.below(4);
            let mut here = Given::default();
            here.sizes.insert(size, n);
            for &id in &tables {
                let Step::Given { set, sizes } = p.step(id) else { unreachable!("the author keeps what is given") };
                here.tables.insert(id, given(&mut random, *set, if sizes.len() == 2 { 9 } else { n as usize }).0);
            }
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&p, wanted, &here)));
            match found.unwrap_or_else(|_| panic!("program {seed}")) {
                Some(_) => right += 1,
                None => errors += 1,
            }
            all_given.push(here);
        }
        // One machine that runs several times, and whose codes are cut anywhere.
        let (on, wrong) = Processor::new();
        let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
        if seed % 2 == 1 {
            machine.cut_codes_at(1 + (seed / 2 % 4) as usize);
        }
        for given in all_given.iter().cycle().take(2 * all_given.len()) {
            let _ = machine.run(given, &[wanted]);
        }
        let wrong = wrong.lock().unwrap();
        assert!(wrong.is_empty(), "program {seed}: {} times outside, first: {}", wrong.len(), wrong[0]);
        (right, errors)
    });
    let (right, errors) = all.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    println!("{right} runs end, {errors} fail as they have to");
    assert!(count < 1000 || right > 100 && errors > 5, "the programs are not varied enough");
}

/// Writes whole numbers that are never negative, from others.
struct Numbers {
    w: Writing,
    random: Random,
    /// Those that no index changes, then those that change with one.
    all: [Vec<Id>; 2],
    /// Four small numbers.
    small: Id,
}
impl Numbers {
    fn number(&mut self, x: u32) -> Id {
        self.w.number(x as f64)
    }
    fn some(&mut self, kind: usize) -> Id {
        let from = if kind == 1 && self.random.below(4) == 0 { 0 } else { kind };
        self.all[from][self.random.below(self.all[from].len() as u32) as usize]
    }
    /// x − by ⌊x / by⌋
    fn rest(&mut self, x: Id, by: Id) -> Id {
        let quotient = self.w.two(Two::Divide, x, by);
        let quotient = self.w.one(One::Floor, quotient);
        let less = self.w.two(Two::Multiply, quotient, by);
        self.w.two(Two::Subtract, x, less)
    }
    fn add(&mut self, kind: usize) {
        let (a, b) = (self.some(kind), self.some(kind));
        let few = 2 + self.random.below(5);
        let few = self.number(few);
        let new = match self.random.below(8) {
            0 => self.w.two(Two::Add, a, b),
            1 => {
                let quotient = self.w.two(Two::Divide, a, few);
                self.w.one(One::Floor, quotient)
            }
            2 => self.rest(a, few),
            3 => {
                let a = self.rest(a, few);
                self.w.two(Two::Multiply, a, few)
            }
            4 => {
                let is_small = self.w.two(Two::Less, a, few);
                self.w.choose(is_small, b, a)
            }
            5 => {
                let four = self.number(4);
                let place = self.rest(a, four);
                self.w.read(self.small, &[place])
            }
            6 => {
                // One of the numbers of a table that Trognon makes.
                let [eight, six] = [8, 6].map(|x| self.number(x));
                let i = self.w.within(eight);
                let more = self.w.two(Two::Add, i, few);
                let made = self.w.for_all(more, &[i]);
                let place = self.rest(a, eight);
                let read = self.w.read(made, &[place]);
                let is_small = self.w.two(Two::Less, read, six);
                self.w.choose(is_small, few, read)
            }
            _ => {
                let limit = self.rest(a, few);
                let k = self.w.within(limit);
                let start = self.rest(b, few);
                let before = self.w.before(k, start);
                let next = self.w.two(Two::Add, before, k);
                let next = if self.random.below(2) == 0 { self.rest(next, few) } else { next };
                self.w.next(before, next);
                self.w.last(before)
            }
        };
        self.all[kind].push(new);
    }
    /// A number that `t`, a table of `count`, holds at a place that is always inside, or 0.
    fn read(&mut self, t: Id, count: u32) -> Id {
        let [zero, one, all] = [0, 1, count].map(|x| self.number(x));
        let (x, y) = (self.some(1), self.some(0));
        match self.random.below(8) {
            0 => {
                let place = self.rest(x, all);
                self.w.read(t, &[place])
            }
            1 => {
                let is_inside = self.w.two(Two::Less, x, all);
                let read = self.w.read(t, &[x]);
                self.w.choose(is_inside, read, zero)
            }
            2 => {
                // The one before, when there is one.
                let (is_inside, is_there) = (self.w.two(Two::Less, x, all), self.w.two(Two::Less, zero, x));
                let place = self.w.two(Two::Subtract, x, one);
                let read = self.w.read(t, &[place]);
                let read = self.w.choose(is_there, read, zero);
                self.w.choose(is_inside, read, zero)
            }
            3 => {
                // The last number of a table that has count − y numbers.
                let less = self.rest(y, all);
                let (size, last) = (self.w.two(Two::Subtract, all, less), self.w.two(Two::Subtract, all, one));
                let q = self.w.within(size);
                let there = self.w.for_all(q, &[q]);
                let place = self.w.two(Two::Subtract, last, less);
                self.w.read(there, &[place])
            }
            6 => {
                // The last numbers of t, in a table that has as many as there are.
                let left = self.rest(y, all);
                let size = self.w.two(Two::Subtract, all, left);
                let part = self.w.two(Two::Subtract, all, size);
                let q = self.w.within(size);
                let place = self.w.two(Two::Add, q, part);
                let read = self.w.read(t, &[place]);
                let made = self.w.for_all(read, &[q]);
                let place = self.rest(x, size);
                self.w.read(made, &[place])
            }
            5 => {
                // Σ over a triangle of numbers that are worth a table.
                let (less, one) = (self.rest(y, all), self.number(1));
                let limit = self.w.two(Two::Subtract, all, less);
                let row = self.w.within(limit);
                let size = if self.random.below(2) == 0 { self.w.two(Two::Add, row, one) } else { self.w.size_of(row) };
                let (q, m) = (self.w.within(size), self.w.within(all));
                let read = self.w.read(t, &[m]);
                let far = self.w.two(Two::Multiply, read, q);
                let v = sum(&mut self.w, m, far);
                let term = self.w.two(Two::Multiply, v, x);
                let term = sum(&mut self.w, q, term);
                sum(&mut self.w, row, term)
            }
            4 => {
                // Rows written over the first ones, or over some of them.
                let (less, two) = (self.rest(y, all), self.number(2));
                let size = self.w.two(Two::Subtract, all, less);
                let (q, m) = (self.w.within(size), self.w.within(two));
                let far = self.w.two(Two::Multiply, q, m);
                let row = sum(&mut self.w, m, far);
                let rows = self.w.for_all(row, &[q]);
                let far = self.w.two(Two::Add, q, y);
                let place = if self.random.below(2) == 0 { q } else { self.rest(far, all) };
                let places = self.w.for_all(place, &[q]);
                let new = self.w.replace(t, rows, &[places]);
                let place = self.rest(x, all);
                self.w.read(new, &[place])
            }
            _ => {
                // The last numbers, from the first of them.
                let less = self.rest(x, all);
                let limit = self.w.two(Two::Subtract, all, less);
                let k = self.w.within(limit);
                let place = self.w.two(Two::Add, less, k);
                let read = self.w.read(t, &[place]);
                sum(&mut self.w, k, read)
            }
        }
    }
}

/// Random programs whose places follow from each other in the ways that a person writes them. No run fails, and the numbers are the
/// same wherever the codes are cut.
#[test]
fn no_random_place_is_outside() {
    let (first, count) = asked();
    let all = shared_out(first..first + count, |seed| {
        let mut w = Writing::new();
        let [eight, four, ten] = [8.0, 4.0, 10.0].map(|x| w.number(x));
        let (a, small, i) = (w.given(Set::Natural, &[eight]), w.given(Set::Natural, &[four]), w.within(ten));
        let n = w.at_most(50);
        let mut all = Numbers { w, random: Random(seed), all: [vec![n, four], vec![i]], small };
        for _ in 0..2 + all.random.below(3) {
            all.add(0);
        }
        for _ in 0..3 + all.random.below(5) {
            all.add(1);
        }
        let mut value = i;
        for _ in 0..1 + all.random.below(3) {
            let read = all.read(a, 8);
            value = all.w.two(Two::Add, value, read);
        }
        let Numbers { mut w, mut random, .. } = all;
        let value = with_a_sum(&mut w, value, a, eight);
        let r = w.for_all(value, &[i]);
        // A place that no number makes right is refused, for example the one before 0.
        let Ok(p) = w.end() else { return false };
        let mut few = |count: usize| naturals(&(0..count).map(|_| random.below(12)).collect::<Vec<_>>());
        let given = Given { tables: [(a, few(8)), (small, few(4))].into(), sizes: [(n, 1 + (seed % 50) as u32)].into(), ..Given::default() };
        let mut right = None;
        for most in 0..6 {
            let (on, wrong) = Processor::new();
            let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::MAX, &HashMap::new()).unwrap();
            if most > 0 {
                machine.cut_codes_at(most);
            }
            let found = machine.run(&given, &[r]);
            let wrong = wrong.lock().unwrap();
            assert!(wrong.is_empty(), "program {seed} cut at {most}: {} times outside, first: {}", wrong.len(), wrong[0]);
            let found = numbers(&p, r, &found.unwrap_or_else(|x| panic!("program {seed} cut at {most}: {x:?}"))[0]);
            assert_eq!(*right.get_or_insert_with(|| found.clone()), found, "program {seed} cut at {most}");
        }
        true
    });
    assert!(all.iter().filter(|x| **x).count() as u64 >= count / 2, "too few programs are accepted");
}
