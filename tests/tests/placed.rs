//! A plan with a kernel gives the right results, wherever Trognon puts it and with each of its settings (ADR 0060, 0062).

use std::{borrow::Cow, collections::HashMap, sync::Arc};
use trognon::runtime::plan::{
    backend::Failure,
    kernels::Compiled,
    sequential::{Choice, Given, Sequential, Stop, Ways},
};
use trognon_program::{Format, Id, One, Program, Set, Step, Two, Writing};
use trognon_reference::run::Reference;
use trognon_tests::{
    compiled,
    LONGEST, Random,
    author::{PATIENCE, given, numbers},
    machines,
    products::{PRODUCTS, end, product, sum, times},
    say,
};

const REAL: Set = Set::Real(Format::Real32);

/// The kernels of the tests for this kind of hardware.
fn kernels(kind: &str) -> Vec<Arc<Compiled>> {
    let Ok(folders) = std::fs::read_dir(format!("{}/kernels/{kind}", env!("OUT_DIR"))) else { return vec![] };
    let read = |folder: std::fs::DirEntry| {
        let name = folder.file_name().into_string().unwrap();
        let text = std::fs::read_to_string(folder.path().join("description.toml")).unwrap();
        let code = std::fs::read(folder.path().join(format!("code.{}", compiled(kind)))).unwrap();
        Arc::new(Compiled::new(&name, &text, Cow::Owned(code)).unwrap_or_else(|x| panic!("{x}")))
    };
    folders.map(|x| read(x.unwrap())).collect()
}

#[test]
fn a_kernel_gives_the_right_results_wherever_it_is_put() {
    for (k, (on, hardware)) in machines().into_iter().enumerate() {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
        drop(on);
        let kernels = kernels(&kind);
        if kernels.is_empty() {
            say(&format!("NOT TESTED: a plan with a kernel on {kind}, because the tests have no kernel for it"));
            continue;
        }
        for (way, (name, _)) in PRODUCTS.iter().enumerate() {
            let (p, value, indices) = product(way, [48.0, 20.0]);
            let on = machines().remove(k).0;
            let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
            machine.use_kernels(&kernels);
            let wanted = p.ids().find(|x| matches!(p.step(*x), Step::ForAll { value: v, indices: i } if *v == value && *i == indices)).unwrap();
            let (here, there) = invented(&p);
            let right = Reference::new(&p, hardware, PATIENCE, HashMap::new()).run(&there, &[wanted]).unwrap().remove(0);
            let judge = |what: &str, found: &[Vec<u8>]| {
                let found = numbers(&p, wanted, &found[0]);
                let wrong = (0..found.len()).find(|&i| !right.accepts(i, found[i]));
                assert!(found.len() == right.numbers.len() && wrong.is_none(), "{name}, {what}: the number {wrong:?} is wrong");
            };
            let first = machine.choices(&[wanted]).unwrap();
            let (mut ran, mut lacks) = (0, None);
            for (rank, (choice, _)) in first.iter().enumerate().filter(|x| matches!(x.1.0, Choice::Kernel(_))) {
                for setting in 1..=machine.settings_of(*choice) {
                    let mut ways: Ways = first.clone();
                    ways[rank].1 = setting;
                    match machine.run_with(&here, &[wanted], &ways) {
                        Ok(found) => {
                            judge(&format!("{choice:?} with its settings {setting}"), &found);
                            ran += 1;
                        }
                        Err(Stop::Unfit(_)) => {}
                        Err(Stop::Hardware(Failure::Lacks(what))) => lacks = Some(what),
                        Err(stop) => panic!("{name}, {choice:?} with its settings {setting}: {stop:?}"),
                    }
                }
            }
            match lacks {
                Some(what) if ran == 0 => say(&format!("NOT TESTED: {name}, with a kernel on {kind}, because this hardware lacks {what}")),
                _ => assert_eq!(ran > 0, *name != "divided by an exponential", "{name}: {ran} plans with a kernel ran"),
            }
            // The plan that Trognon takes by itself, with the first run that measures and the next one.
            for run in 0..2 {
                judge(&format!("run {run}"), &machine.run(&here, &[wanted]).unwrap());
            }
            println!("{name}: {ran} plans with a kernel are right, and Trognon takes {:?}", machine.taken().iter().filter(|x| x.1 > 0).collect::<Vec<_>>());
        }
    }
}

/// y(h, i) = x(h, i) times the sum over the rows kept so far of row(r, h / 2, i), where each run adds rows to those that it keeps.
/// The kernel reads them where they are. When `is_late`, the sum also takes the row after them, where nothing is written, so it is 0 there.
fn with_kept_rows(is_late: bool) -> (Program, Id, [Id; 4]) {
    let mut w = Writing::new();
    let tokens = w.at_most(8);
    let (heads, kept, width, zero, one, two) = (w.number(4.0), w.number(2.0), w.number(70.0), w.number(0.0), w.number(1.0), w.number(2.0));
    let (x, new) = (w.given(REAL, &[heads, width]), w.given(REAL, &[tokens, kept, width]));
    let (runs, more_runs) = (w.runs(), w.runs());
    let (run, other_run) = (w.within(runs), w.within(more_runs));
    let seen = w.before(run, zero);
    let all = w.two(Two::Add, seen, tokens);
    w.next(seen, all);
    let t = w.within(tokens);
    let place = w.two(Two::Add, seen, t);
    let places = w.for_all(place, &[t]);
    let old = w.before(other_run, zero);
    let rows = w.replace(old, new, &[places]);
    w.next(old, rows);
    let count = if is_late { w.two(Two::Add, all, one) } else { all };
    let [h, i, r] = [heads, width, count].map(|x| w.within(x));
    let shared = w.two(Two::Divide, h, two);
    let shared = w.one(One::Floor, shared);
    let value = sum(&mut w, r, |w| {
        let (a, b) = (w.read(x, &[h, i]), w.read(rows, &[r, shared, i]));
        times(w, a, b)
    });
    let wanted = w.for_all(value, &[h, i]);
    (w.end().unwrap_or_else(|x| panic!("{x:?}")), wanted, [tokens, x, new, rows])
}

/// The rows that a program keeps from run to run are not copied for a kernel that can read them where they are. A sum that goes
/// farther than these rows is right too, because the kernel would read outside of the table and is not used.
#[test]
fn a_kernel_reads_the_rows_that_a_program_keeps() {
    let bytes = |x: &[f32]| x.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    for is_late in [false, true] {
        for (on, _) in machines() {
            let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
            let kernels: Vec<_> = kernels(&kind).into_iter().filter(|x| x.known.of.kernel == "sum_of_shared_rows").collect();
            if kernels.is_empty() {
                say(&format!("NOT TESTED: a kernel that reads kept rows on {kind}, because the tests have no kernel for it"));
                continue;
            }
            let (p, wanted, [tokens, x, new, rows]) = with_kept_rows(is_late);
            let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
            machine.use_kernels(&kernels);
            assert!(!machine.kernels_that_read(rows).is_empty(), "{kind}: the rows are copied for the kernel");
            // Small whole numbers, so the right result is exact.
            let mine: Vec<f32> = (0..4 * 70).map(|k| (k % 5) as f32 - 2.0).collect();
            let (mut there, mut seen) = (vec![], 0);
            for count in [3, 1, 8, 1] {
                let added: Vec<f32> = (0..count * 2 * 70).map(|k| ((k + seen * 7) % 11) as f32 - 5.0).collect();
                there.extend_from_slice(&added);
                seen += count;
                let given = Given { sizes: [(tokens, count as u32)].into(), tables: [(x, bytes(&mine)), (new, bytes(&added))].into() };
                let right: Vec<f64> = (0..4 * 70).map(|k| (0..seen).map(|r| (mine[k] * there[(r * 2 + k / 70 / 2) * 70 + k % 70]) as f64).sum()).collect();
                assert_eq!(numbers(&p, wanted, &machine.run(&given, &[wanted]).unwrap()[0]), right, "{kind}: after {seen} rows, is late {is_late}");
            }
        }
    }
}

/// No hardware has teams this large, so the program runs without the kernel (ADR 0058).
#[test]
fn a_kernel_that_the_hardware_lacks_is_not_used() {
    for (on, hardware) in machines() {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
        let mut kernels = kernels(&kind);
        for kernel in &mut kernels {
            Arc::get_mut(kernel).unwrap().how.together = Some(1 << 31);
        }
        let (p, value, indices) = product(0, [48.0, 20.0]);
        let wanted = p.ids().find(|x| matches!(p.step(*x), Step::ForAll { value: v, indices: i } if *v == value && *i == indices)).unwrap();
        let (here, there) = invented(&p);
        let right = Reference::new(&p, hardware, PATIENCE, HashMap::new()).run(&there, &[wanted]).unwrap().remove(0);
        let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
        machine.use_kernels(&kernels);
        for _ in 0..2 {
            let found = numbers(&p, wanted, &machine.run(&here, &[wanted]).unwrap()[0]);
            assert_eq!((0..found.len()).find(|&i| !right.accepts(i, found[i])), None, "a number is wrong");
        }
        let has_kernel = machine.taken().iter().any(|x| matches!(x.0, Choice::Kernel(_)) && x.1 > 0);
        assert!(!has_kernel, "{kind}: a kernel that cannot run was taken");
    }
}

/// This sum has more equal ways to be written than the search can see, and its results stay right (ADR 0060).
#[test]
fn a_program_with_too_many_equal_ways_is_right() {
    for (on, hardware) in machines() {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
        let mut w = Writing::new();
        let (rows, terms) = (w.number(24.0), w.number(20.0));
        let [a, b] = [(); 2].map(|_| w.given(Set::Real(Format::Real32), &[rows, terms]));
        let (i, j, k) = (w.within(rows), w.within(rows), w.within(terms));
        let mut value = sum(&mut w, k, |w| {
            let (x, y) = (w.read(a, &[i, k]), w.read(b, &[j, k]));
            times(w, x, y)
        });
        for n in 0..60 {
            let place = w.number((n % 20) as f64);
            let (x, y) = (w.read(a, &[i, place]), w.read(b, &[j, place]));
            let more = if n % 3 == 0 { times(&mut w, x, y) } else { w.two(Two::Add, y, x) };
            value = w.two(Two::Add, more, value);
        }
        let p = end(w, value, &[i, j]);
        let wanted = p.ids().last().unwrap();
        let (here, there) = invented(&p);
        let right = Reference::new(&p, hardware, PATIENCE, HashMap::new()).run(&there, &[wanted]).unwrap().remove(0);
        let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
        machine.use_kernels(&kernels(&kind));
        for _ in 0..2 {
            let found = numbers(&p, wanted, &machine.run(&here, &[wanted]).unwrap()[0]);
            assert_eq!((0..found.len()).find(|&i| !right.accepts(i, found[i])), None, "a number is wrong");
        }
    }
}

fn invented(p: &Program) -> (Given, HashMap<Id, Vec<f64>>) {
    let (mut random, mut here, mut there) = (Random(3), Given::default(), HashMap::new());
    for id in p.ids() {
        if let Step::Given { set, sizes } = p.step(id) {
            let count = sizes.iter().map(|x| if let Step::Number(x) = p.step(*x) { *x as usize } else { unreachable!("these programs have fixed sizes") }).product();
            let (bytes, all) = given(&mut random, *set, count);
            here.tables.insert(id, bytes);
            there.insert(id, all);
        }
    }
    (here, there)
}

/// y(i, j) = the sum over k of a(i + 3, k) b(j, k) where i + 3 is inside of a, and 0 elsewhere. A kernel has to know a(i + 3, k) for
/// every i, so its table has faults that nobody else reads. This is no mistake, and only the first run can lose time with it.
#[test]
fn a_fault_that_nobody_reads_does_not_slow_down_each_run() {
    const SIDE: usize = 256;
    const RUNS: usize = 5;
    let mut w = Writing::new();
    let [side, three, zero] = [SIDE as f64, 3.0, 0.0].map(|x| w.number(x));
    let real = Set::Real(Format::Real32);
    let (a, b) = (w.given(real, &[side, side]), w.given(real, &[side, side]));
    let (i, j, k) = (w.within(side), w.within(side), w.within(side));
    let place = w.two(Two::Add, i, three);
    let is_inside = w.two(Two::Less, place, side);
    let (x, y) = (w.read(a, &[place, k]), w.read(b, &[j, k]));
    let term = w.two(Two::Multiply, x, y);
    let sum = w.before(k, zero);
    let more = w.two(Two::Add, sum, term);
    w.next(sum, more);
    let sum = w.last(sum);
    let value = w.choose(is_inside, sum, zero);
    let result = w.for_all(value, &[i, j]);
    let p = w.end().unwrap();
    // a(i, k) = i, and b is 1 everywhere.
    let table = |of: &dyn Fn(usize) -> f32| (0..SIDE * SIDE).flat_map(|at| of(at).to_le_bytes()).collect::<Vec<u8>>();
    let given = Given { tables: [(a, table(&|at| (at / SIDE) as f32)), (b, table(&|_| 1.0))].into(), ..Given::default() };
    for (on, _) in machines() {
        let (longest, kind) = (on.longest(), on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone());
        let kernels = kernels(&kind);
        if kernels.is_empty() {
            say(&format!("NOT TESTED: a fault that only a kernel reads on {kind}, because the tests have no kernel for it"));
            continue;
        }
        let mut machine = Sequential::new(p.clone(), on, longest, &HashMap::new()).unwrap();
        machine.use_kernels(&kernels);
        let mut restarts = vec![];
        for run in 0..RUNS {
            let found = numbers(&p, result, &machine.run(&given, &[result]).unwrap()[0]);
            for (at, x) in found.into_iter().enumerate() {
                let row = at / SIDE + 3;
                assert_eq!(x, if row < SIDE { (row * SIDE) as f64 } else { 0.0 }, "number {at}, run {run}");
            }
            restarts.push(machine.restarts());
        }
        say(&format!("the runs started again {restarts:?} times"));
        // Without this, no kernel met the fault, and the test says nothing.
        assert!(restarts[0] > 0, "no kernel was tried");
        assert_eq!(restarts[0], restarts[RUNS - 1], "each run starts again: {restarts:?}");
    }
}
