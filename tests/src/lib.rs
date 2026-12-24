//! What the tests of all the backends share: numbers to calculate with, the references of whole
//! programs, and the list of the backends.

pub mod draw;
pub mod reference;
pub mod vulkan;

use std::{
    collections::BTreeSet,
    io::Write,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use trognon_gen::{
    kernel::Kernel,
    mistake::Mistake,
    operation::{self, Operations},
    parts::{Part, fastest},
    program::Program,
    schedule::Schedule,
};
use trognon_spec::tolerance::{F16, Format, stored};
/// Numbers of 16 bits.
pub use trognon_vulkan::half;

/// Every backend that has code. A test refuses one whose folder is missing here.
pub fn backends() -> Vec<Box<dyn Backend>> {
    vec![Box::new(vulkan::Vulkan)]
}

/// What a backend says of itself, so that the same tests judge them all.
pub trait Backend {
    /// The name of its folder in `backends`.
    fn folder(&self) -> &'static str;
    fn kernels(&self) -> Vec<Kernel>;
    /// The hardware of this machine, used as if it did not have what `without` names. The names are
    /// those that a kernel gives to what it uses.
    fn open(&self, without: &[&str]) -> Box<dyn Machine>;
}

/// The hardware of this machine, used by one backend.
pub trait Machine {
    /// The kernels of the backend that this hardware can run.
    fn kernels(&self) -> Vec<Kernel>;
    /// Whether a time measured here says something of the hardware that the backend is made for.
    fn says_times(&self) -> bool;
    /// Everything that can calculate some operations of this program on this hardware. Says what
    /// is left out because the hardware is too small for it.
    fn parts(&self, program: &Program) -> Vec<Part>;
    /// These schedules, ready to run one after the other.
    fn ready(&self, program: &Program, way: &[Schedule]) -> Box<dyn Calculation>;
    /// What Trognon chooses to calculate this program, in order, and the time of each part.
    fn chosen(&self, program: &Program) -> Vec<(Part, Duration)>;
    /// The program, used as software uses it.
    fn prepared(&self, text: &str) -> Box<dyn Prepared>;
}

/// One way to calculate a program.
pub trait Calculation {
    /// Its kernels, with their settings.
    fn what(&self) -> &str;
    /// Gives the results of the program, in their order. The numbers of 8 and 4 bits are given as
    /// codes. What is not given is filled with invalid numbers, so that a number never written
    /// shows.
    fn run(&self, given: &[(&str, &[f32])]) -> Vec<Vec<f32>>;
    /// The same calculation on the same numbers. Each call runs it and gives its time.
    fn timed(&self, given: &[(&str, &[f32])]) -> Box<dyn Fn() -> Duration>;
}

/// A program that was prepared, with the bytes of its values in the order of the text.
pub trait Prepared {
    /// A value that is not given keeps its numbers.
    fn run(&self, given: &[Option<&[u8]>]);
    /// Reads one of the results.
    fn read(&self, result: usize, bytes: &mut [u8]);
}

/// Does this on the hardware of each backend, as if it did not have what `without` names.
pub fn on_every_machine(without: &[&str], test: impl Fn(&dyn Machine)) {
    for backend in backends() {
        // Shown when the test fails.
        println!("in `{}`, without {without:?}", backend.folder());
        test(&*open(&*backend, without));
    }
}

/// Opens the hardware, and says which kernels of the backend it cannot run.
fn open(backend: &dyn Backend, without: &[&str]) -> Box<dyn Machine> {
    let machine = backend.open(without);
    // A test that leaves something out on purpose skips nothing: others use the whole hardware.
    if without.is_empty() {
        let able: Vec<String> = machine.kernels().into_iter().map(|k| k.name).collect();
        for kernel in backend.kernels() {
            if !able.contains(&kernel.name) {
                let (name, needs) = (&kernel.name, kernel.uses.join(", "));
                let folder = backend.folder();
                not_tested(&format!(
                    "the kernel `{name}` of `{folder}`: this machine does not have all of {needs}"
                ));
            }
        }
    }
    machine
}

/// Does this on the hardware of each backend whose times say something here.
pub fn on_every_machine_that_says_times(mut test: impl FnMut(&dyn Backend, &dyn Machine)) {
    for backend in backends() {
        let machine = open(&*backend, &[]);
        if machine.says_times() {
            test(&*backend, &*machine);
        } else {
            let folder = backend.folder();
            not_tested(&format!("the speed of `{folder}`: times say nothing here"));
        }
    }
}

/// Says that something was skipped, once for each test program. `cargo test` hides what the macros
/// print in a test that passes, so this writes to the terminal itself.
pub fn not_tested(what: &str) {
    static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    if SAID.lock().unwrap().insert(what.to_string()) {
        let line = "!".repeat(80);
        let text = format!("\n{line}\n!!! NOT TESTED: {what}\n{line}\n");
        std::io::stderr().write_all(text.as_bytes()).unwrap();
    }
}

/// The operations of Trognon.
pub fn operations() -> Operations {
    operation::read(&trognon_spec::OPERATIONS).unwrap_or_else(|m| panic!("an operation: {m:?}"))
}

/// Reads a whole program.
pub fn read(text: &str) -> Result<Program, Mistake> {
    Program::parse(text, &operations())
}

/// Reads a program after its first line, which is always the same.
pub fn program(lines: &str) -> Program {
    let text = format!("trognon program 1\n{lines}");
    read(&text).unwrap_or_else(|mistake| panic!("{mistake:?}\n{text}"))
}

/// Every way to calculate a program with these parts: those that hold each operation once.
pub fn every_way(program: &Program, parts: &[Part]) -> Vec<Vec<Schedule>> {
    let mut found = vec![];
    let mut open: Vec<Vec<usize>> = vec![vec![]];
    while let Some(chosen) = open.pop() {
        let done = |o: &usize| chosen.iter().any(|p| parts[*p].operations.contains(o));
        let Some(next) = (0..program.operations.len()).find(|o| !done(o)) else {
            // Nothing when two of them need each other.
            let time = |p| chosen.contains(&p).then_some(Duration::from_micros(1));
            let times: Vec<_> = (0..parts.len()).map(time).collect();
            if let Some((order, _)) = fastest(program, parts, &times) {
                found.push(order.iter().map(|p| parts[*p].schedule.clone()).collect());
            }
            continue;
        };
        let fits = |p: &usize| {
            let operations = &parts[*p].operations;
            operations.contains(&next) && !operations.iter().any(done)
        };
        let wider = (0..parts.len())
            .filter(fits)
            .map(|p| [&chosen[..], &[p]].concat());
        open.extend(wider);
    }
    assert!(!found.is_empty(), "no way to calculate {program:?}");
    found
}

/// Fails when a rule of the records found something.
pub fn refuse(record: &str, mut found: Vec<String>) {
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "{record}\n  {}\n", found.join("\n  "));
}

/// A folder of its own for what a machine remembers, so that it measures again each time.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("trognon-test-{}-{count}", std::process::id());
        Folder(std::env::temp_dir().join(name))
    }
}

impl Default for Folder {
    fn default() -> Folder {
        Folder::new()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Random(pub u64);

impl Random {
    /// A whole number from 0, below this one.
    pub fn below(&mut self, below: usize) -> usize {
        (self.next() >> 20) as usize % below
    }
    pub fn one<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// From 0 to 1.
    pub fn share(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Between -scale and scale, exact in 16 bits.
    pub fn halves(&mut self, n: usize, scale: f32) -> Vec<f32> {
        (0..n)
            .map(|_| half::to(half::from((self.share() * 2.0 - 1.0) * scale)))
            .collect()
    }
    /// Numbers of one kind, exact in 16 bits.
    pub fn of_kind(&mut self, n: usize, kind: Numbers) -> Vec<f32> {
        match kind {
            Numbers::Ordinary => self.halves(n, 1.0),
            Numbers::Huge => self.halves(n, 65504.0),
            Numbers::Tiny => self.halves(n, 1e-4),
            Numbers::Spread => (0..n)
                .map(|_| {
                    let size = 2f32.powf(self.share() * 40.0 - 24.0).min(65504.0);
                    half::to(half::from(if self.next() % 2 == 0 { size } else { -size }))
                })
                .collect(),
            Numbers::Zero => vec![0.0; n],
            Numbers::Whole => self.whole(n, 3),
        }
    }
    pub fn whole(&mut self, n: usize, largest: u64) -> Vec<f32> {
        (0..n)
            .map(|_| (self.next() % (2 * largest + 1)) as f32 - largest as f32)
            .collect()
    }
}

/// What a kernel may meet. Every test of an operation tries them all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Numbers {
    Ordinary,
    /// Up to the largest number of 16 bits.
    Huge,
    /// Around the smallest number of 16 bits that keeps its full precision, and below.
    Tiny,
    /// Of every size a number of 16 bits can have.
    Spread,
    Zero,
    /// From -3 to 3. A few sums and products of these are exact in 16 bits.
    Whole,
}

/// The result of the reference, and how far a kernel may be from it. Where an operation does not say
/// what the result is, nothing can be asked: the result is not valid, with an infinite tolerance.
#[derive(Debug, Clone, Copy)]
pub struct Expected {
    pub result: f64,
    pub tolerance: f64,
    /// The smallest and the largest number accepted, for a number stored in 8 or 4 bits. One can be
    /// further from the result than the other.
    pub between: Option<(f64, f64)>,
}

impl Expected {
    pub fn new(result: f64, tolerance: f64) -> Expected {
        Expected {
            result,
            tolerance,
            between: None,
        }
    }

    /// Whether this number is accepted, or is at most `more` away from an accepted one.
    pub fn accepts(&self, got: f64, more: f64) -> bool {
        let tolerance = self.tolerance.max(0.0);
        let around = (self.result - tolerance, self.result + tolerance);
        let (low, high) = self.between.unwrap_or(around);
        got >= low - more && got <= high + more
    }
}

/// The tolerance of a number that is only copied, or that says a place.
pub const EXACT: f64 = -1.0;

pub fn wide(x: &[f32]) -> Vec<f64> {
    x.iter().map(|x| *x as f64).collect()
}

pub const NUMBERS: [Numbers; 6] = [
    Numbers::Whole,
    Numbers::Ordinary,
    Numbers::Huge,
    Numbers::Tiny,
    Numbers::Spread,
    Numbers::Zero,
];

/// Judges results stored in 16 bits. One too large for them has to be infinite,
/// with the right sign. An invalid number is always refused.
pub fn judge(what: &str, got: &[f32], expected: impl IntoIterator<Item = Expected>) {
    judge_as(F16, what, got, expected)
}

pub fn judge_as(
    format: Format,
    what: &str,
    got: &[f32],
    expected: impl IntoIterator<Item = Expected>,
) {
    // From here on, a number is rounded to an infinite one.
    let too_large = format.largest * (1.0 + format.unit / 2.0);
    let mut count = 0;
    for (i, expected) in expected.into_iter().enumerate() {
        let Expected {
            result, tolerance, ..
        } = expected;
        count += 1;
        if result.is_nan() && tolerance == f64::INFINITY {
            continue;
        }
        let good = if tolerance == EXACT {
            got[i] as f64 == result
        } else if got[i].is_infinite() {
            result.abs() + tolerance >= too_large && got[i].is_sign_positive() == (result > 0.0)
        } else {
            expected.accepts(got[i] as f64, stored(format, result))
        };
        assert!(
            good,
            "{what}, result {i}: {} for {result}, {tolerance:e} accepted",
            got[i]
        );
    }
    assert_eq!(count, got.len(), "{what}: some results were not judged");
}

/// Added to the mean of the squares of a row before its root is taken.
pub const FLOOR: &str = "0.000001";

/// A program: some streams are mixed, then normalized, as before each layer of a model.
#[derive(Debug, Clone, Copy)]
pub struct Streams {
    pub rows: u32,
    pub width: u32,
    pub streams: u32,
}

impl Streams {
    fn program(&self, values: &[&str], lines: &str) -> Program {
        let Streams {
            rows,
            width,
            streams: count,
        } = *self;
        let give = |name: &&str| match *name {
            "streams" => format!("give streams half {width} x {}\n", rows * count),
            "weights" => format!("give weights single {count} x {rows}\n"),
            "gains" => format!("give gains single 1 x {rows}\n"),
            "scale" => format!("give scale half {width} x 1\n"),
            name => format!("give {name} half {width} x {rows}\n"),
        };
        program(&(values.iter().map(give).collect::<String>() + lines))
    }

    pub fn mix(&self) -> Program {
        self.program(
            &["streams", "weights"],
            "want mixed = mix(streams, weights)",
        )
    }

    pub fn norm(&self) -> Program {
        self.program(
            &["mixed", "scale"],
            &format!("want result = rms_norm(mixed, scale, floor = {FLOOR})"),
        )
    }

    pub fn both(&self) -> Program {
        let line = format!("want result = rms_norm(mix(streams, weights), scale, floor = {FLOOR})");
        self.program(&["streams", "weights", "scale"], &line)
    }

    /// The same, then each row is multiplied by its own number: a mix of one stream.
    pub fn three(&self) -> Program {
        let lines = format!(
            "mixed = mix(streams, weights)\nresult = rms_norm(mixed, scale, floor = {FLOOR})\nwant last = mix(result, gains)"
        );
        self.program(&["streams", "weights", "scale", "gains"], &lines)
    }
}
