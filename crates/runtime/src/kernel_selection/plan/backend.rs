//! What a kind of hardware has to offer.

use std::time::Duration;
use crate::kernel_selection::assembler::Code;

/// Some memory of the hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Memory(pub u64);

/// A code that is ready to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Prepared(pub usize);

/// Which threads work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Threads {
    /// One thread for each number from `first` to `end` − 1 of a table. At most 2³² − 1 threads.
    Each { first: u64, end: u64 },
    /// This many groups of a kernel in each direction, from the group `first`.
    Groups { first: [u32; 3], count: [u32; 3] },
}

/// A code that a person wrote and compiled whole. It is given to the driver as it is, unless something comes after it (ADR 0061).
///
/// It receives the address of each table, in 64 bits, then each size, in 32 bits, in the order of its description. On Vulkan
/// they are its push constants, its function is `main`, and its settings are the specialization constants from 0. On CUDA
/// they are one structure, which ends with the first group in each of the three directions, and there is one function for
/// each choice of the settings: the name of the kernel, then each value after a `_`.
///
/// When something comes `next`, the code is the one that its author compiled to be joined: it calls what comes next with the
/// address that it receives in place of its result, a place in 32 bits and the number there.
#[derive(Debug, Clone, Copy)]
pub struct Kernel<'a> {
    pub name: &'a str,
    pub code: &'a [u8],
    pub settings: &'a [u32],
    pub tables: usize,
    pub sizes: usize,
    /// How many threads each group has.
    pub threads: u32,
    /// The bytes that the threads of a group share.
    pub shared: u64,
    /// How many threads the hardware has to run as one, when the kernel needs it.
    pub together: Option<u32>,
    /// What is calculated from each number that it gives.
    pub next: Option<&'a Code>,
}

#[derive(Debug, Clone)]
pub struct Launch {
    pub code: Prepared,
    /// Where each table is: a memory, and how many bytes come before the table.
    pub tables: Vec<(Memory, u64)>,
    pub sizes: Vec<u64>,
    pub threads: Threads,
    /// What the code that comes after a kernel reads and writes.
    pub next: Option<After>,
}

#[derive(Debug, Clone)]
pub struct After {
    /// The rank, among the tables of the kernel, of the result that it does not write. The kernel receives there the address of
    /// what this code needs, and `tables` of the launch does not have it.
    pub place: usize,
    pub tables: Vec<(Memory, u64)>,
    pub sizes: Vec<u64>,
}

/// A place that is outside of a table (ADR 0053).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outside {
    pub step: u32,
    pub place: f64,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    /// How long each stage took.
    pub times: Vec<Duration>,
    pub outside: Option<Outside>,
    /// Whether every thread did all of its steps.
    pub is_finished: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NoDevice,
    /// The hardware, or its driver, lacks this.
    Lacks(&'static str),
    NoRoom,
    /// The driver refused a code.
    Refused,
    /// The code of a kernel has no function with this name, and its description needs it.
    NoFunction(String),
    /// The driver gave up. Nothing on this device can be used any more.
    Lost,
    /// Another failure of the driver, with its number.
    Driver(i32),
}

pub trait Backend: Send {
    /// Everything that the hardware and its driver say of themselves and that can change a choice, as names and values. Two
    /// machines with the same hardware and the same driver say the same.
    fn facts(&self) -> Vec<(&'static str, String)>;
    /// How long one piece of work can keep it busy (ADR 0064). The largest duration when nothing limits it.
    fn longest(&self) -> std::time::Duration;
    /// The bytes that are free now.
    fn free_bytes(&self) -> u64;
    /// The most bytes that one memory can have.
    fn largest_memory(&self) -> u64;
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure>;
    fn free_memory(&mut self, memory: Memory);
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure>;
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure>;
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure>;
    /// It fails with [`Failure::Lacks`] when this hardware does not have what the kernel needs.
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure>;
    fn free_prepared(&mut self, code: Prepared);
    /// The most groups that one launch can have in each direction.
    fn most_groups(&self) -> [u32; 3];
    /// Runs the stages one after the other, and returns when all are done. The launches of a stage can run at
    /// the same time.
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure>;
}
