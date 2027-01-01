//! A program is always in one state, and only the written passages change it (ADR 0074). Here the hardware fails at each thing
//! that it is asked for, one after the other, so every passage is taken with every end that it can have. The passages that are not
//! written do not compile, and `scripts/verify` tries them.

use std::{
    collections::HashMap,
    panic,
    sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}},
    time::Duration,
};
use trognon::kernel_selection::basic_operations::Code;
use trognon::hardware::backend::{Backend, Done, Kernel};
use trognon::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Prepared};
use trognon::kernel_selection::fastest_plan::planner::{Given, Stop};
use trognon::hardware::run::Sequential;
use trognon_user_program::{Format, Id, Program, Set, Two, Writing};
use trognon_tests::{LONGEST, bytes, processor::Processor};

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    /// The driver says no.
    Refuses,
    /// Trognon itself has a mistake.
    Breaks,
}

/// The processor, which fails once when `left` comes to 0. It counts what it is asked for.
struct Failing {
    on: Processor,
    left: Arc<AtomicU64>,
    fault: Fault,
}
impl Failing {
    fn asked(&mut self) -> Result<&mut Processor, Failure> {
        if self.left.fetch_sub(1, Relaxed) == 1 {
            match self.fault {
                Fault::Refuses => return Err(Failure::Refused),
                Fault::Breaks => panic::resume_unwind(Box::new("a mistake made on purpose")),
            }
        }
        Ok(&mut self.on)
    }
}
impl Backend for Failing {
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.on.facts()
    }
    fn longest(&self) -> Duration {
        self.on.longest()
    }
    fn free_bytes(&self) -> u64 {
        self.on.free_bytes()
    }
    fn largest_memory(&self) -> u64 {
        self.on.largest_memory()
    }
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        self.on.pieces(of)
    }
    fn at_once(&self, of: &KernelWork, first: u64, most: u64) -> u64 {
        self.on.at_once(of, first, most)
    }
    fn free_memory(&mut self, memory: Memory) {
        self.on.free_memory(memory);
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.on.free_prepared(code);
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        self.asked()?.new_memory(bytes)
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        self.asked()?.write(to, start, bytes)
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        self.asked()?.read(from, start, bytes)
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        self.asked()?.prepare(code)
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        self.asked()?.prepare_kernel(kernel)
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        self.asked()?.run(stages)
    }
}

const N: usize = 5;

/// Each run adds the squares of what it gets to what the runs before left.
fn adding() -> (Program, Id, Id) {
    let mut w = Writing::new();
    let n = w.number(N as f64);
    let x = w.given(Set::Real(Format::Real32), &[n]);
    let (runs, zero) = (w.runs(), w.number(0.0));
    let run = w.within(runs);
    let kept = w.before(run, zero);
    let (i, j) = (w.within(n), w.within(n));
    let a = w.read(x, &[i]);
    let square = w.two(Two::Multiply, a, a);
    // A table that could be left out, so there is something to choose.
    let squares = w.for_all(square, &[i]);
    let (old, new) = (w.read(kept, &[j]), w.read(squares, &[j]));
    let total = w.two(Two::Add, old, new);
    let result = w.for_all(total, &[j]);
    w.next(kept, result);
    (w.end().unwrap(), x, result)
}

struct Tried {
    machine: Sequential,
    left: Arc<AtomicU64>,
    given: Given,
    wanted: Id,
    runs: usize,
}
impl Tried {
    fn new(fault: Fault) -> Tried {
        let (program, x, wanted) = adding();
        let left = Arc::new(AtomicU64::new(u64::MAX));
        let on = Failing { on: Processor::new().0, left: left.clone(), fault };
        let machine = Sequential::new(program, Box::new(on), LONGEST, &HashMap::new()).unwrap();
        let numbers: [f32; N] = std::array::from_fn(|k| k as f32);
        let given = Given { tables: HashMap::from([(x, bytes(&numbers).to_vec())]), ..Given::default() };
        Tried { machine, left, given, wanted, runs: 0 }
    }
    /// A run gives exactly what the runs that ended well add up to.
    fn run(&mut self) -> Result<(), Stop> {
        let found = self.machine.run(&self.given, &[self.wanted])?;
        self.runs += 1;
        let right: [f32; N] = std::array::from_fn(|k| (self.runs * k * k) as f32);
        assert_eq!(found, [bytes(&right)], "after {} runs", self.runs);
        Ok(())
    }
}

/// Every state after a failure at each thing that the hardware is asked for, in the run that chooses and in one that only runs.
fn at_each(fault: Fault, after: impl Fn(&mut Tried, Result<(), Stop>)) {
    for before in [0, 1] {
        let mut failed = 0;
        for k in 1.. {
            let mut tried = Tried::new(fault);
            (0..before).for_each(|_| tried.run().unwrap());
            tried.left.store(k, Relaxed);
            let found = tried.run();
            // It did not come to 0, so everything that a run asks for was tried.
            if (1..=k).contains(&tried.left.swap(u64::MAX, Relaxed)) {
                found.unwrap();
                break;
            }
            failed += 1;
            after(&mut tried, found);
        }
        assert!(failed > 3, "a run asks the hardware for more than this: {failed}");
    }
}

#[test]
fn a_program_is_ready_after_a_run() {
    let mut tried = Tried::new(Fault::Refuses);
    assert_eq!(tried.machine.state(), "search");
    for _ in 0..3 {
        tried.run().unwrap();
        assert_eq!(tried.machine.state(), "ready");
    }
}

/// The program can be used again at once, and what it keeps is that of the last run that ended well (ADR 0053).
#[test]
fn a_program_is_ready_after_a_run_that_fails() {
    at_each(Fault::Refuses, |tried, _| {
        for _ in 0..2 {
            assert_eq!(tried.machine.state(), "ready");
            tried.run().unwrap();
        }
    });
    // The same after a mistake of the person.
    let mut tried = Tried::new(Fault::Refuses);
    assert!(matches!(tried.machine.run(&Given::default(), &[tried.wanted]), Err(Stop::NotGiven(_))));
    assert_eq!(tried.machine.state(), "ready");
    tried.run().unwrap();
}

/// Nobody knows what such a program holds, so nothing is asked of the hardware for it any more.
#[test]
fn nothing_leaves_the_state_of_a_program_that_cannot_run() {
    at_each(Fault::Breaks, |tried, found| {
        assert_eq!(found, Err(Stop::Broken));
        for _ in 0..2 {
            assert_eq!((tried.machine.state(), tried.run()), ("unusable", Err(Stop::Broken)));
        }
        assert_eq!(tried.left.load(Relaxed), u64::MAX, "the hardware was asked for something");
    });
    let mut never = Sequential::unusable(Stop::Hardware(Failure::NoDevice));
    for _ in 0..2 {
        assert_eq!(never.run(&Given::default(), &[]), Err(Stop::Hardware(Failure::NoDevice)));
        assert_eq!(never.state(), "unusable");
    }
}
