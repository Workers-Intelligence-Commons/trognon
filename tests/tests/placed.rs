//! A plan with a kernel gives the right results, wherever Trognon puts it and with each of its settings (ADR 0060, 0062).

use std::{borrow::Cow, collections::HashMap, sync::Arc};
use trognon::kernel_selection::plan::{
    backend::Failure,
    kernels::Compiled,
    sequential::{Choice, Given, Sequential, Stop, Ways},
};
use trognon_user_program::{Format, Id, One, Program, Set, Step, Two, Writing};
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
        let joined = std::fs::read(folder.path().join(format!("joined.{}", compiled(kind)))).ok().map(Cow::Owned);
        Arc::new(Compiled::new(&name, &text, Cow::Owned(code)).unwrap_or_else(|x| panic!("{x}")).with_joined(joined))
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

/// What reads the table of the kernel.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reader {
    /// Each number at its own place, with a table that the kernel does not have.
    Same,
    /// Each number at its own place, and only where a condition holds.
    Sometimes,
    Turned,
    /// Each number at its own place, and the one before it.
    Twice,
    /// Two tables, each number at its own place.
    Two,
}

/// The number that a kernel gives can go to the part that reads it without a table (ADR 0061). The results are right, also where
/// this part reads other places, or where another part reads the table too.
#[test]
fn a_kernel_joined_with_what_reads_it_gives_the_right_results() {
    for (k, (on, hardware)) in machines().into_iter().enumerate() {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
        drop(on);
        let kernels = kernels(&kind);
        if !kernels.iter().any(|x| x.joined.is_some()) {
            say(&format!("NOT TESTED: a kernel joined with what reads it on {kind}, because the tests have no such kernel for it"));
            continue;
        }
        for reader in [Reader::Same, Reader::Sometimes, Reader::Turned, Reader::Twice, Reader::Two] {
            let mut w = Writing::new();
            let [rows, columns, terms, zero, small] = [48.0, 48.0, 20.0, 0.0, 0.125].map(|x| w.number(x));
            let [a, b] = [rows, columns].map(|x| w.given(REAL, &[x, terms]));
            let more = w.given(REAL, &[columns]);
            let [i, j, t] = [rows, columns, terms].map(|x| w.within(x));
            let value = sum(&mut w, t, |w| {
                let (x, y) = (w.read(a, &[i, t]), w.read(b, &[j, t]));
                times(w, x, y)
            });
            let products = w.for_all(value, &[i, j]);
            let [r, c] = [rows, columns].map(|x| w.within(x));
            let here = w.read(products, &[r, c]);
            let scaled = w.two(Two::Multiply, here, small);
            let other = w.read(more, &[c]);
            let result = match reader {
                Reader::Same | Reader::Two => w.two(Two::Add, scaled, other),
                Reader::Sometimes => {
                    let is_less = w.two(Two::Less, r, c);
                    w.choose(is_less, scaled, other)
                }
                Reader::Turned => {
                    let there = w.read(products, &[c, r]);
                    w.two(Two::Add, there, other)
                }
                Reader::Twice => {
                    let one = w.number(1.0);
                    let before = w.two(Two::Subtract, c, one);
                    let is_first = w.two(Two::Equal, c, zero);
                    let there = w.read(products, &[r, before]);
                    let there = w.choose(is_first, zero, there);
                    w.two(Two::Add, scaled, there)
                }
            };
            let mut wanted = vec![w.for_all(result, &[r, c])];
            if reader == Reader::Two {
                let [r, c] = [rows, columns].map(|x| w.within(x));
                let here = w.read(products, &[r, c]);
                let other = w.read(more, &[r]);
                let result = w.two(Two::Multiply, here, other);
                wanted.push(w.for_all(result, &[r, c]));
            }
            let p = w.end().unwrap_or_else(|x| panic!("{x:?}"));
            let mut machine = Sequential::new(p.clone(), machines().remove(k).0, LONGEST, &HashMap::new()).unwrap();
            machine.use_kernels(&kernels);
            let (given, there) = invented(&p);
            let right = Reference::new(&p, hardware, PATIENCE, HashMap::new()).run(&there, &wanted).unwrap();
            let first = machine.choices(&wanted).unwrap();
            let has_to_join = matches!(reader, Reader::Same | Reader::Sometimes);
            let (mut ran, mut lacks) = (0, None);
            for (at, (choice, _)) in first.iter().enumerate() {
                let Choice::Kernel(rank) = *choice else { continue };
                let together = first.iter().position(|x| x.0 == Choice::Joined(rank)).expect("each kernel of the tests can be joined");
                for setting in 1..=machine.settings_of(*choice) {
                    let mut found = vec![];
                    for is_joined in [0, 1] {
                        let mut ways = first.clone();
                        (ways[at].1, ways[together].1) = (setting, is_joined);
                        let before = machine.joined();
                        match machine.run_with(&given, &wanted, &ways) {
                            Ok(x) => found.push(x),
                            Err(Stop::Unfit(_)) => break,
                            Err(Stop::Hardware(Failure::Lacks(what))) => {
                                lacks = Some(what);
                                break;
                            }
                            Err(stop) => panic!("{reader:?}, {choice:?} with its settings {setting}, joined: {is_joined}: {stop:?}"),
                        }
                        // Not every place of a kernel can be joined, for example when it writes its table in another order.
                        let is_open = machine.joined() > before;
                        assert!(!is_open || is_joined == 1, "{reader:?}, {choice:?}: joined when nobody asked for it");
                        for (k, right) in right.iter().enumerate() {
                            let found = numbers(&p, wanted[k], &found[is_joined as usize][k]);
                            let wrong = (0..found.len()).find(|&i| !right.accepts(i, found[i]));
                            assert!(found.len() == right.numbers.len() && wrong.is_none(), "{reader:?}, {choice:?} with its settings {setting}, joined: {is_joined}: the number {wrong:?} is wrong");
                        }
                        ran += is_open as usize;
                    }
                }
            }
            match lacks {
                Some(what) if ran == 0 => say(&format!("NOT TESTED: a kernel joined with what reads it on {kind}, because this hardware lacks {what}")),
                _ => assert!(ran > 0 || !has_to_join, "{reader:?}: no kernel was joined"),
            }
            // The plan that Trognon takes by itself, once it has measured.
            for run in 0..2 {
                let found = machine.run(&given, &wanted).unwrap();
                for (k, right) in right.iter().enumerate() {
                    let found = numbers(&p, wanted[k], &found[k]);
                    assert_eq!((0..found.len()).find(|&i| !right.accepts(i, found[i])), None, "{reader:?}, run {run}: a number is wrong");
                }
            }
            println!("{reader:?}: {ran} plans with a joined kernel are right, and Trognon takes {:?}", machine.taken().iter().filter(|x| x.1 > 0).collect::<Vec<_>>());
        }
    }
}

/// y(h, i) = x(h, i) times the sum over the rows kept so far of row(r, h / 2, i), where each run adds rows to those that it keeps.
/// When `is_late`, the sum also takes the row after them, where nothing is written, so it is 0 there.
fn with_kept_rows(is_late: bool) -> (Program, Id, [Id; 3]) {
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
    (w.end().unwrap_or_else(|x| panic!("{x:?}")), wanted, [tokens, x, new])
}

/// The sum over the rows that a program keeps from run to run is right, also when it goes farther than these rows.
#[test]
fn a_sum_over_the_rows_that_a_program_keeps_is_right() {
    let bytes = |x: &[f32]| x.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    for is_late in [false, true] {
        for (on, _) in machines() {
            let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
            let kernels: Vec<_> = kernels(&kind).into_iter().filter(|x| x.known.of.kernel == "sum_of_shared_rows").collect();
            if kernels.is_empty() {
                say(&format!("NOT TESTED: a kernel that reads kept rows on {kind}, because the tests have no kernel for it"));
                continue;
            }
            let (p, wanted, [tokens, x, new]) = with_kept_rows(is_late);
            let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
            machine.use_kernels(&kernels);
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
