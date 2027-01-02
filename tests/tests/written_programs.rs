//! Programs as people write them in C, in `programs`. Each one has to be accepted, to be right on the hardware, and to
//! keep its meaning (ADR 0051).

use std::{collections::HashMap, env, fs, path::Path};
use trognon::kernel_selection::fastest_plan::planner::Given;
use trognon::hardware::run::Sequential;
use trognon_user_program::{Id, Program, Step};
use trognon_reference::{
    run::{Patience, Reference, Table},
    value::Around,
};
use trognon_tests::{
    Random,
    author::{given, numbers, shown},
    header::{self, Let},
    machines,
};

/// Enough for the largest of these programs. The reference says so when it is not.
const PATIENCE: Patience = Patience { bits: 2048, depth: 60_000 };
const RUNS: usize = 3;
/// With this variable, the numbers of a new program are written beside it.
const WRITE: &str = "TROGNON_WRITE_WANTED";

/// What a run gives, to the hardware and to the reference.
type Both = (Given, HashMap<Id, Vec<f64>>);

/// The numbers of each run. The first one has the largest sizes.
fn runs(p: &Program) -> Vec<Both> {
    let mut random = Random(1);
    let one = |k: usize| {
        let (mut here, mut there) = (Given::default(), HashMap::new());
        for id in p.ids() {
            if let Step::AtMost(most) = p.step(id) {
                let size = if k == 0 { *most } else { 1 + random.below(*most) };
                here.sizes.insert(id, size);
                there.insert(id, vec![size as f64]);
            }
        }
        for id in p.ids() {
            let Step::Given { set, sizes } = p.step(id) else { continue };
            let size = |x: &Id| if let Step::Number(x) = p.step(*x) { *x as usize } else { here.sizes[x] as usize };
            let (bytes, exact) = given(&mut random, *set, sizes.iter().map(size).product());
            here.tables.insert(id, bytes);
            there.insert(id, exact);
        }
        (here, there)
    };
    (0..RUNS).map(one).collect()
}

/// A line for each run, with the nearest numbers of 32 bits. None when the bounds around one of them are too far apart to say
/// which one is the nearest.
fn text(all: &[Table]) -> Option<String> {
    let nearest = |x: &Around| match x {
        Around::Real(b) => (b.low.to_f64() as f32 == b.high.to_f64() as f32).then_some(b.low.to_f64() as f32),
        other => Some(shown(other) as f32),
    };
    let line = |x: &Table| Some(x.numbers.iter().map(|x| Some(format!("{:e}", nearest(x)?))).collect::<Option<Vec<_>>>()?.join(" ") + "\n");
    all.iter().map(line).collect()
}

fn check(name: &str, write: unsafe extern "C" fn() -> Let) {
    let (p, wanted) = unsafe {
        let program = header::trognon_begin();
        let result = write();
        let error = header::trognon_end(program);
        assert!(error.code == header::NO_ERROR, "Trognon refuses {name}: {}", error.text());
        let found = trognon::understood(program.cast(), result.0).unwrap();
        header::trognon_free_program(program);
        found
    };
    let (runs, file) = (runs(&p), Path::new("programs").join(name).with_extension("wanted"));
    for (on, hardware) in machines() {
        let mut bits = 128;
        let (exact, now) = loop {
            let mut reference = Reference::new(&p, hardware, PATIENCE, HashMap::new()).with_bits(bits);
            let exact: Vec<Table> = runs.iter().map(|x| reference.run(&x.1, &[wanted]).unwrap_or_else(|x| panic!("the reference cannot answer: {x:?}")).remove(0)).collect();
            if let Some(now) = text(&exact) {
                break (exact, now);
            }
            bits *= 2;
            assert!(bits <= PATIENCE.bits, "the reference does not know the nearest numbers of 32 bits");
        };
        if env::var_os(WRITE).is_some() && !file.exists() {
            fs::write(&file, &now).unwrap();
        }
        let before = fs::read_to_string(&file).unwrap_or_else(|_| panic!("{name} is new: run its test once with {WRITE}=1, then read the numbers that it wrote in {}", file.display()));
        assert!(before.replace('\r', "") == now, "the meaning of {name} changed. It gave\n{before}and it gives\n{now}");
        let mut machine = Sequential::new(p.clone(), on, trognon_tests::LONGEST, &HashMap::new()).unwrap();
        for (k, (given, _)) in runs.iter().enumerate() {
            let found = numbers(&p, wanted, &machine.run(given, &[wanted]).unwrap_or_else(|x| panic!("run {k}: {x:?}"))[0]);
            assert_eq!(found.len(), exact[k].numbers.len(), "run {k}");
            for (i, &x) in found.iter().enumerate() {
                assert!(exact[k].accepts(i, x), "run {k}, number {i}: {x:e} instead of {:e}", shown(&exact[k].numbers[i]));
            }
        }
    }
}

macro_rules! programs {
    ($($name:ident $write:ident)*) => {
        unsafe extern "C" { $(fn $write() -> Let;)* }
        $(#[test] fn $name() { check(stringify!($name), $write) })*
    };
}
include!(concat!(env!("OUT_DIR"), "/programs.rs"));
