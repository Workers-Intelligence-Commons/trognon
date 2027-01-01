//! What a kind of hardware has to offer.

use std::time::Duration;
use crate::kernel_selection::basic_operations::Code;
use crate::kernel_selection::requests::{Failure, Launch, Memory, Outside, Prepared};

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

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    /// How long each stage took.
    pub times: Vec<Duration>,
    pub outside: Option<Outside>,
    /// Whether every thread did all of its steps.
    pub is_finished: bool,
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
