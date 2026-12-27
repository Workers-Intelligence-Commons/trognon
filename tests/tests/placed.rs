//! A plan with a kernel gives the right results, wherever Trognon puts it and with each of its settings (ADR 0060, 0062).

use std::{borrow::Cow, collections::HashMap, sync::Arc};
use trognon::runtime::plan::{
    backend::Failure,
    kernels::Compiled,
    sequential::{Choice, Given, Sequential, Stop, Ways},
};
use trognon_program::{Format, Id, Program, Set, Step, Two, Writing};
use trognon_reference::run::Reference;
use trognon_tests::{
    compiled,
    LONGEST, Random,
    author::{PATIENCE, given, numbers},
    machines,
    products::{PRODUCTS, end, product, sum, times},
    say,
};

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
