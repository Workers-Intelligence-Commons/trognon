//! Trognon takes the fastest plan that fits (ADR 0062). The hardware here is invented: each code has a speed of its own, so
//! the time of every plan is known and does not change, and the right choice can be found by trying them all.

use std::{collections::HashMap, sync::Arc, time::Duration};
use trognon::hardware::remembered_choices::Cache;
use trognon::hardware::memory::{Counted, Share};
use trognon::hardware::run::Sequential;
use trognon::kernel_selection::fastest_plan::planner::{Stop, Ways};
use trognon::kernel_selection::basic_operations::parts::Origin;
use trognon_user_program::{Id, Program, Step, Two, Writing};
use trognon_tests::{LONGEST, author::{asked, written}, invented::{Invented, largest}, shared_out};

/// The time of a run, and the most memory that it takes. None when it has no room.
fn time(p: &Program, seed: u64, limit: u64, wanted: Id, with: Option<&Ways>) -> Option<Duration> {
    let share = Arc::new(Share::default());
    share.set_limit(limit);
    let on = Invented::new(seed);
    let spent = on.spent.clone();
    let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(Box::new(on), share)), LONGEST, &HashMap::new()).unwrap();
    let given = largest(p);
    let mut run = || {
        *spent.lock().unwrap() = Duration::ZERO;
        let found = if let Some(ways) = with { machine.run_with(&given, &[wanted], ways) } else { machine.run(&given, &[wanted]) };
        match found {
            Ok(_) => Some(*spent.lock().unwrap()),
            Err(Stop::NoRoom) => None,
            Err(stop) => panic!("{stop:?}"),
        }
    };
    // The first run measures too.
    run()?;
    run()
}

#[test]
fn the_fastest_plan_that_fits_is_taken() {
    let (first, count) = asked();
    let all = shared_out(first..first + count, |seed| {
        let (mut wrong, mut compared, mut varied) = (vec![], 0, 0);
        let Some((p, wanted, ..)) = written(seed) else { return (wrong, compared, varied) };
        let along = p.ids().any(|id| p.is_along_runs(id) && matches!(p.step(id), Step::Before { .. }));
        let on = Invented::new(seed);
        if along {
            return (wrong, compared, varied);
        }
        let ways = Sequential::new(p.clone(), Box::new(on), LONGEST, &HashMap::new()).unwrap().choices(&[wanted]);
        let Ok(ways) = ways.map(|x| x.into_iter().map(|x| x.0).collect::<Vec<Id>>()) else { return (wrong, compared, varied) };
        // All of them are tried, so there cannot be many.
        if ways.is_empty() || ways.len() > 7 {
            return (wrong, compared, varied);
        }
        let every: Vec<Ways> = (0..1u32 << ways.len()).map(|x| ways.iter().enumerate().map(|(k, &id)| (id, if x >> k & 1 == 1 { Origin::Table } else { Origin::Again })).collect()).collect();
        for limit in [u64::MAX, 2048, 1024, 512, 256] {
            let times: Vec<Duration> = every.iter().filter_map(|x| time(&p, seed, limit, wanted, Some(x))).collect();
            let found = time(&p, seed, limit, wanted, None);
            let best = times.iter().min().copied();
            compared += 1;
            varied += (times.iter().max() != times.iter().min()) as usize;
            // When none of these fits, Trognon can still leave out a table that the program wrote.
            if best.is_some_and(|best| found.is_none_or(|x| x > best)) {
                wrong.push(format!("program {seed}, {limit} bytes, {} values to choose: {found:?} is taken, and the fastest of {} plans takes {best:?}", ways.len(), times.len()));
            }
        }
        (wrong, compared, varied)
    });
    let (compared, varied) = (all.iter().map(|x| x.1).sum::<usize>(), all.iter().map(|x| x.2).sum::<usize>());
    let wrong: Vec<&String> = all.iter().flat_map(|x| &x.0).collect();
    println!("{compared} choices compared, {varied} where the plans differ");
    assert!(wrong.is_empty(), "{} of {compared} are not the fastest:\n{}", wrong.len(), wrong.iter().take(25).map(|x| x.as_str()).collect::<Vec<_>>().join("\n"));
    assert!(count < 1000 || varied > 100, "the plans are not varied enough: {varied}");
}

/// Several results that share nothing. Each one has values that can have a table, of another size for each result, and that take
/// more calculations without it.
fn results_apart() -> (Program, Vec<Id>) {
    let mut w = Writing::new();
    let zero = w.number(0.0);
    let results = [4.0, 8.0, 16.0, 32.0].map(|side| {
        let (side, half) = (w.number(side), w.number(side / 2.0));
        let i = w.within(side);
        let mut value = i;
        for _ in 0..3 {
            let j = w.within(side);
            let is_low = w.two(Two::Less, j, half);
            let (more, times) = (w.two(Two::Add, value, j), w.two(Two::Multiply, value, j));
            let term = w.choose(is_low, more, times);
            let before = w.before(j, zero);
            let next = w.two(Two::Add, before, term);
            w.next(before, next);
            value = w.last(before);
        }
        w.for_all(value, &[i])
    });
    (w.end().unwrap(), results.to_vec())
}

/// A program with too many values to try every plan is searched part by part. When its fastest plan does not fit, what is taken
/// is still the fastest one that does, with the ways in between of each part.
#[test]
fn the_parts_of_a_large_program_share_the_memory() {
    let (p, wanted) = results_apart();
    let all = shared_out(0..12, |seed| {
        let ready = |limit: u64| {
            let share = Arc::new(Share::default());
            share.set_limit(limit);
            let on = Invented::new(seed);
            let spent = on.spent.clone();
            (Sequential::new(p.clone(), Box::new(Counted::new(Box::new(on), share)), LONGEST, &HashMap::new()).unwrap(), spent)
        };
        let given = largest(&p);
        let ways: Vec<Id> = ready(u64::MAX).0.choices(&wanted).unwrap().into_iter().map(|x| x.0).collect();
        let mut found = vec![];
        for limit in [u64::MAX, 4000, 2500, 2000, 1800, 1700, 1600] {
            let (mut machine, spent) = ready(limit);
            let mut best: Option<Duration> = None;
            for x in 0..1u32 << ways.len() {
                let ways: Ways = ways.iter().enumerate().map(|(k, &id)| (id, if x >> k & 1 == 1 { Origin::Table } else { Origin::Again })).collect();
                *spent.lock().unwrap() = Duration::ZERO;
                match machine.run_with(&given, &wanted, &ways) {
                    Ok(_) => {
                        let time = *spent.lock().unwrap();
                        best = Some(best.map_or(time, |x| x.min(time)));
                    }
                    Err(Stop::NoRoom) => {}
                    Err(stop) => panic!("{stop:?}"),
                }
            }
            let (mut machine, spent) = ready(limit);
            let mut mine = None;
            for _ in 0..2 {
                *spent.lock().unwrap() = Duration::ZERO;
                mine = machine.run(&given, &wanted).ok().map(|_| *spent.lock().unwrap());
            }
            found.push((seed, limit, ways.len(), best, mine));
        }
        found
    });
    let all: Vec<_> = all.into_iter().flatten().collect();
    let wrong: Vec<_> = all.iter().filter(|x| x.3.is_some_and(|best| x.4.is_none_or(|mine| mine > best))).collect();
    let changed = all.iter().filter(|x| x.3 != all.iter().find(|y| y.0 == x.0 && y.1 == u64::MAX).unwrap().3).count();
    // Where no plan fits, there is nothing to compare.
    assert!(changed * 2 > all.len() && all.iter().all(|x| x.3.is_some()), "the memory is never short, or nothing fits");
    println!("{} choices, {changed} where the memory changes the fastest plan", all.len());
    assert!(wrong.is_empty(), "{} are not the fastest (program, limit, values, best, taken):\n{}", wrong.len(), wrong.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join("\n"));
}

/// A search prepares many more codes than the plan that it takes, and the memory of a machine cannot keep them all. So
/// a machine that searched keeps no more of them than one that finds the plan in a file.
#[test]
fn a_search_keeps_only_the_codes_of_its_plans() {
    let (first, count) = asked();
    let all = shared_out(first..first + count, |seed| {
        let (p, wanted, ..) = written(seed)?;
        let file = std::env::temp_dir().join(format!("trognon-codes-{}-{seed}", std::process::id()));
        let given = largest(&p);
        let kept = [(); 2].map(|_| {
            let on = Invented::new(seed);
            let (ready, spent) = (on.ready.clone(), on.spent.clone());
            let mut machine = Sequential::new(p.clone(), Box::new(on), LONGEST, &HashMap::new()).unwrap();
            let cache = Cache::new(|warning| panic!("{warning}"));
            cache.set(Some(file.clone()));
            machine.remember_in(Arc::new(cache));
            let mut run = || {
                *spent.lock().unwrap() = Duration::ZERO;
                machine.run(&given, &[wanted]).map(|_| (*spent.lock().unwrap(), ready.lock().unwrap().len()))
            };
            // The second run has to find every code that it needs.
            run().and_then(|(first, _)| run().map(|(_, kept)| (first, kept)))
        });
        let _ = std::fs::remove_file(&file);
        let [Ok((long, searched)), Ok((short, found))] = kept else { return None };
        Some((seed, searched, found, long > short))
    });
    let all: Vec<_> = all.into_iter().flatten().collect();
    let wrong: Vec<_> = all.iter().filter(|x| x.1 > x.2).collect();
    let searches = all.iter().filter(|x| x.3).count();
    println!("{} programs, {searches} with a search", all.len());
    assert!(wrong.is_empty(), "{} programs keep more codes after a search (program, codes, codes without a search): {:?}", wrong.len(), &wrong[..wrong.len().min(10)]);
    assert!(count < 1000 || searches > 100, "too few searches: {searches}");
}

/// Each value serves twice for the next one, so without any table the code of the last one holds the first one 2ⁿ times.
/// A search tries to leave tables out, and it has to give up such a code before the memory is full.
#[test]
fn a_search_gives_up_a_code_that_grows_without_end() {
    const VALUES: u32 = 16;
    let mut w = Writing::new();
    let (side, half, zero) = (w.number(64.0), w.number(32.0), w.number(0.0));
    let i = w.within(side);
    let mut value = i;
    for _ in 0..VALUES {
        let j = w.within(side);
        let is_low = w.two(Two::Less, j, half);
        let (more, times) = (w.two(Two::Add, value, j), w.two(Two::Multiply, value, j));
        let term = w.choose(is_low, more, times);
        let before = w.before(j, zero);
        let next = w.two(Two::Add, before, term);
        w.next(before, next);
        value = w.last(before);
    }
    let result = w.for_all(value, &[i]);
    let p = w.end().unwrap();
    for seed in 0..20 {
        let on = Invented::new(seed);
        let longest = on.longest.clone();
        let mut machine = Sequential::new(p.clone(), Box::new(on), LONGEST, &HashMap::new()).unwrap();
        machine.run(&largest(&p), &[result]).unwrap();
        let longest = *longest.lock().unwrap();
        println!("the longest code holds {longest} values");
        assert!(longest < 1 << VALUES, "a code holds {longest} values");
    }
}
