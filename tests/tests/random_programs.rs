//! Random programs. Each one that Trognon accepts has to run with the basic operations alone, and to give what the
//! reference gives (ADR 0053, ADR 0058, ADR 0073).

use std::{collections::HashMap, sync::Arc, time::Duration};
use trognon::kernel_selection::basic_operations::parts::{Origin, Origins, Made, Parts, Written};
use trognon::hardware::memory::{Counted, Share};
use trognon::kernel_selection::fastest_plan::planner::{Given, Stop};
use trognon::hardware::run::Sequential;
use trognon_user_program::Step;
use trognon_reference::run::{Failure, Reference};
use trognon_tests::{
    Random,
    author::{PATIENCE, asked, given, numbers, shown, written},
    machines, shared_out,
};

#[test]
fn every_program_that_is_accepted_runs_and_is_right() {
    let (first, count) = asked();
    let all = shared_out(first..first + count, |seed| {
        let mut wrong = vec![];
        // What was really compared, so that a judge that looks at nothing is seen.
        let (mut right, mut errors, mut skipped, mut refused, mut beside) = (0, 0, vec![], 0, 0);
        let Some((p, wanted, size, tables)) = written(seed) else { return (wrong, right, errors, skipped, 0, 0) };
        if count == 1 {
            p.ids().for_each(|id| println!("{} {:?} {:?}", id.0, p.step(id), p.known(id)));
        }
        // With no time at all, each launch does one step of one thread, so every thread stops everywhere it can.
        let longest = if seed % 4 == 3 { Duration::ZERO } else { Duration::from_micros(16_700) };
        for (on, hardware) in machines() {
            let mut reference = Reference::new(&p, hardware, PATIENCE, HashMap::new());
            let mut machine = match Sequential::new(p.clone(), on, longest, &HashMap::new()) {
                Ok(machine) => machine,
                Err(stop) => {
                    wrong.push(format!("program {seed}: {stop:?}"));
                    continue;
                }
            };
            // Naturals of 64 bits have to give the same as those of 32 bits.
            if seed % 5 == 4 {
                machine.use_large_naturals();
            }
            // The check refuses a plan whose tables are all at the same place, and the result stays right (ADR 0063).
            let is_wrong = seed % 7 == 6;
            if is_wrong {
                machine.make_wrong_plans();
            }
            // A code that is cut at any place gives the same too.
            if seed % 3 == 2 {
                machine.cut_codes_at(1 + (seed % 5) as usize);
            }
            let mut random = Random(seed + 1);
            for run in 0..3 {
                let n = 1 + random.below(4);
                let (mut here, mut there) = (Given::default(), HashMap::new());
                here.sizes.insert(size, n);
                there.insert(size, vec![n as f64]);
                for &id in &tables {
                    let Step::Given { set, sizes } = p.step(id) else { unreachable!("the author keeps what is given") };
                    let (bytes, numbers) = given(&mut random, *set, if sizes.len() == 2 { 9 } else { n as usize });
                    here.tables.insert(id, bytes);
                    there.insert(id, numbers);
                }
                let expected = reference.run(&there, &[wanted]);
                let found = machine.run(&here, &[wanted]);
                match (expected, found) {
                    (Ok(expected), Ok(found)) => {
                        let found = numbers(&p, wanted, &found[0]);
                        let bad = (0..found.len()).find(|&i| found.len() == expected[0].numbers.len() && !expected[0].accepts(i, found[i]));
                        if found.len() != expected[0].numbers.len() || bad.is_some() {
                            wrong.push(format!("program {seed}, run {run}: {} numbers for {}, {bad:?} {found:?} instead of {:?}", found.len(), expected[0].numbers.len(), expected[0].numbers.iter().map(shown).collect::<Vec<_>>()));
                            break;
                        }
                        right += found.len();
                    }
                    (Err(Failure::Outside(_)), Err(Stop::Outside(_))) => {
                        errors += 1;
                        break;
                    }
                    (Err(failure @ (Failure::Undecided(_) | Failure::TooDeep(_))), _) => {
                        skipped.push(format!("{failure:?}").split('(').next().unwrap().to_owned());
                        break;
                    }
                    (expected, found) => {
                        wrong.push(format!("program {seed}, run {run}: the reference says {:?}, the machine {:?}", expected.map(|x| x[0].numbers.len()), found.map(|x| x[0].len())));
                        break;
                    }
                }
            }
            refused += machine.refused();
            beside += machine.side_by_side();
        }
        (wrong, right, errors, skipped, refused, beside)
    });
    let (right, errors) = (all.iter().map(|x| x.1).sum::<usize>(), all.iter().map(|x| x.2).sum::<usize>());
    let mut skipped = HashMap::<&str, u64>::new();
    all.iter().flat_map(|x| &x.3).for_each(|x| *skipped.entry(x).or_default() += 1);
    let wrong: Vec<String> = all.iter().flat_map(|x| x.0.clone()).collect();
    println!("{right} numbers are right, {errors} runs fail as they have to, skipped: {skipped:?}");
    assert!(wrong.is_empty(), "{} programs are wrong:\n{}", wrong.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
    let refused: usize = all.iter().map(|x| x.4).sum();
    assert!(count < 1000 || refused > 50, "the check refused only {refused} plans, while many had all their tables at one place");
    let beside: usize = all.iter().map(|x| x.5).sum();
    println!("{beside} times, several parts ran together");
    assert!(count < 1000 || beside > 50, "parts ran together only {beside} times");
    assert!(count < 1000 || right > 500 && errors > 5, "the programs are not varied enough: {right} numbers, {errors} errors");
}

/// With less memory, a program gives the same results as with more, or says before it starts that there is no room
/// (ADR 0054, ADR 0062).
#[test]
fn a_program_with_little_memory_is_right_or_has_no_room() {
    let (first, count) = asked();
    let all = shared_out(first..first + count, |seed| {
        let (mut wrong, mut right, mut without) = (vec![], 0, 0);
        let Some((p, wanted, size, tables)) = written(seed) else { return (wrong, right, without) };
        let mut random = Random(seed + 3);
        let n = 1 + random.below(4);
        let (mut here, mut there) = (Given::default(), HashMap::from([(size, vec![n as f64])]));
        here.sizes.insert(size, n);
        for &id in &tables {
            let Step::Given { set, sizes } = p.step(id) else { unreachable!("the author keeps what is given") };
            let (bytes, numbers) = given(&mut random, *set, if sizes.len() == 2 { 9 } else { n as usize });
            here.tables.insert(id, bytes);
            there.insert(id, numbers);
        }
        for k in 0..machines().len() {
            let Ok(expected) = Reference::new(&p, machines()[k].1, PATIENCE, HashMap::new()).run(&there, &[wanted]) else { continue };
            // The bytes of a few numbers, then twice as many each time.
            let mut had_room = false;
            for limit in (4..13).map(|k| 1u64 << k) {
                let share = Arc::new(Share::default());
                share.set_limit(limit);
                let on = Counted::new(machines().swap_remove(k).0, share.clone());
                let mut machine = Sequential::new(p.clone(), Box::new(on), Duration::from_micros(16_700), &HashMap::new()).unwrap();
                match machine.run(&here, &[wanted]) {
                    Ok(found) => {
                        had_room = true;
                        let found = numbers(&p, wanted, &found[0]);
                        if found.len() != expected[0].numbers.len() || (0..found.len()).any(|i| !expected[0].accepts(i, found[i])) {
                            wrong.push(format!("program {seed} with {limit} bytes: {found:?} instead of {:?}", expected[0].numbers.iter().map(shown).collect::<Vec<_>>()));
                        }
                        right += found.len();
                    }
                    Err(Stop::NoRoom) if !had_room => without += 1,
                    Err(stop) => wrong.push(format!("program {seed} with {limit} bytes: {stop:?}")),
                }
            }
        }
        (wrong, right, without)
    });
    let (right, without) = (all.iter().map(|x| x.1).sum::<usize>(), all.iter().map(|x| x.2).sum::<usize>());
    let wrong: Vec<String> = all.iter().flat_map(|x| x.0.clone()).collect();
    println!("{right} numbers are right, {without} runs have no room");
    assert!(wrong.is_empty(), "{} runs are wrong:\n{}", wrong.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
    assert!(count < 100 || right > 100 && without > 10, "the limits are not varied enough: {right} numbers, {without} runs without room");
}

/// Most of a plan is taken from what was written for the plans before it. It has to be the plan that would be written alone.
#[test]
fn a_plan_does_not_depend_on_those_before_it() {
    let (first, count) = asked();
    let (mut plans, mut again) = (0, 0);
    for seed in first..first + count {
        let Some((p, wanted, ..)) = written(seed) else { continue };
        let mut random = Random(seed + 2);
        let mut kept = Written::default();
        let mut addresses = std::collections::HashSet::new();
        for _ in 0..6 {
            let ways: Vec<bool> = p.ids().map(|_| random.below(2) == 0).collect();
            let chosen = |id: trognon_user_program::Id| Some(if ways[id.at()] { Origin::Table } else { Origin::Again });
            let origins = Origins { chosen: &chosen, ..Origins::FIRST };
            let shown = |x: Result<Parts, _>| x.map(|x| {
                let mut made: Vec<String> = x.made.iter().map(|x| format!("{x:?}")).collect();
                made.sort();
                (format!("{:?} {:?}", x.items, x.choices), made, x.items)
            });
            let mut nothing = Written::default();
            let alone = shown(Parts::new(&p, &[Made::Whole(wanted)], origins, &mut nothing));
            let after = shown(Parts::new(&p, &[Made::Whole(wanted)], origins, &mut kept));
            match (alone, after) {
                (Ok(alone), Ok(after)) => {
                    assert!(alone.0 == after.0 && alone.1 == after.1, "program {seed}: the plan is not the same after others\n{}\n{}", alone.0, after.0);
                    again += after.2.iter().filter(|x| !addresses.insert(x.address())).count();
                    plans += 1;
                }
                (alone, after) => assert_eq!(alone.err(), after.err(), "program {seed}"),
            }
        }
    }
    assert!(count < 100 || again > plans / 4, "nothing is taken again: {again} items in {plans} plans");
}
