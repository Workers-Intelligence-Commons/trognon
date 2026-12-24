//! What the tests of all the backends share: numbers to calculate with, the references of whole
//! programs, and the list of the backends.

pub mod draw;
pub mod reference;
pub mod vulkan;

use std::{path::Path, time::Duration};
use trognon_gen::{
    kernel::Kernel,
    operation::{self, Operations},
    program::Program,
    schedule::Schedule,
};
use trognon_vulkan::half;

/// Every backend that has code. A test refuses one whose folder is missing here.
pub fn backends() -> Vec<Box<dyn Backend>> {
    vec![Box::new(vulkan::Vulkan)]
}

/// What a backend says of itself, so that the same tests judge them all.
pub trait Backend {
    /// The name of its folder in `backends`.
    fn folder(&self) -> &'static str;
    fn kernels(&self) -> Vec<Kernel>;
    /// The hardware of this machine, which keeps what it measures in `memory`. Nothing when times
    /// would say nothing here.
    fn open(&self, memory: &Path) -> Option<Box<dyn Machine>>;
}

/// The hardware of this machine, used by one backend.
pub trait Machine {
    /// Whether the hardware has what this kernel uses.
    fn has_what_it_uses(&self, kernel: &Kernel) -> bool;
    /// What Trognon chooses to calculate this program.
    fn chosen(&self, program: &Program) -> Vec<Schedule>;
    /// The chosen calculation, ready to run on these numbers. Each call runs it and gives its time.
    fn ready(&self, program: &Program, given: &[Vec<f32>]) -> Box<dyn Fn() -> Duration>;
}

/// The operations of Trognon.
pub fn operations() -> Operations {
    operation::read(&trognon_spec::OPERATIONS).unwrap_or_else(|m| panic!("an operation: {m:?}"))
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
