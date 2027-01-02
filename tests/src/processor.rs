//! Hardware that does not exist: the processor runs the codes of the base one thread after the other, and notes each read and
//! write that is outside of its memory. No real hardware says it, and there it can break what other programs hold (ADR 0053).
//!
//! Only the places are looked at, so real numbers of 16 bits or less are read as 0. It has no kernels.

use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}}, time::{Duration, Instant}};
use trognon::kernel_selection::basic_operations::{Code, Given, Line, Type};
use trognon::hardware::backend::{Backend, Done, Kernel};
use trognon::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Outside, Prepared, Threads};

/// What was read or written outside of its memory.
pub type Wrong = Arc<Mutex<Vec<String>>>;

/// The place of a memory in an address, above the bytes of the largest one.
const SHIFT: u32 = 40;
const ROOM: u64 = 1 << 28;

pub struct Processor {
    room: Arc<AtomicU64>,
    memories: HashMap<u64, Vec<u8>>,
    next: u64,
    codes: Vec<Arc<Code>>,
    wrong: Wrong,
}

#[derive(Debug, Clone, Copy)]
enum Held {
    Natural(u64),
    Wide(f64),
    Real(f32),
}
impl Held {
    fn natural(self) -> u64 {
        if let Held::Natural(x) = self { x } else { unreachable!("{self:?} is not a natural") }
    }
    fn wide(self) -> f64 {
        if let Held::Wide(x) = self { x } else { unreachable!("{self:?} is not wide") }
    }
    fn real(self) -> f32 {
        if let Held::Real(x) = self { x } else { unreachable!("{self:?} is not real") }
    }
}

struct Thread<'a> {
    on: &'a mut Processor,
    launch: &'a Launch,
    number: u64,
    count: u64,
    /// The largest natural that this code can hold.
    most: u64,
    types: &'a [Type],
    held: Vec<Option<Held>>,
    outside: Option<Outside>,
    is_finished: bool,
}

impl Processor {
    /// The hardware, and what it notes.
    pub fn new() -> (Processor, Wrong) {
        Processor::with_room(Arc::new(AtomicU64::new(ROOM)))
    }
    /// The same with this many bytes, which can change between two runs.
    pub fn with_room(room: Arc<AtomicU64>) -> (Processor, Wrong) {
        let wrong = Wrong::default();
        (Processor { room, memories: HashMap::new(), next: 0, codes: vec![], wrong: wrong.clone() }, wrong)
    }
    /// These bytes of a memory. None, and a note, when they are not all there.
    fn at(&mut self, what: &str, table: u64, place: u64, bits: u64) -> Option<&mut [u8]> {
        let (memory, start) = (self.memories.get_mut(&(table >> SHIFT)).expect("a launch uses a memory that is there"), table % (1 << SHIFT));
        let first = (start as u128 * 8 + place as u128 * bits as u128) / 8;
        let bytes = bits.div_ceil(8) as u128;
        if first + bytes > memory.len() as u128 {
            self.wrong.lock().unwrap().push(format!("{what} at the place {place} of a memory of {} bytes", memory.len()));
            return None;
        }
        Some(&mut memory[first as usize..(first + bytes) as usize])
    }
}

impl Thread<'_> {
    fn value(&self, x: Given) -> Held {
        match x {
            // A thread can pass on what it never set, when nobody looks at it. So it is the worst that it can be.
            Given::Var(x) => self.held[x.0 as usize].unwrap_or(match self.types[x.0 as usize] {
                Type::Real => Held::Real(f32::NAN),
                Type::Natural | Type::Address => Held::Natural(self.most),
                Type::Wide => Held::Wide(f64::NAN),
            }),
            Given::Real(x) => Held::Real(x),
            Given::Natural(x) => Held::Natural(x),
            Given::Wide(x) => Held::Wide(x),
        }
    }
    fn run(&mut self, lines: &[Line]) {
        for line in lines {
            match line {
                Line::Call { piece, given, to } => {
                    let given: Vec<Held> = given.iter().map(|&x| self.value(x)).collect();
                    let found = self.call(piece, &given);
                    if let Some(to) = to {
                        self.held[to.0 as usize] = found;
                    }
                }
                Line::Set { to, from } => self.held[to.0 as usize] = Some(self.value(*from)),
                Line::Repeat { index, count, body } => {
                    let count = self.value(*count).natural();
                    self.held[index.0 as usize] = Some(Held::Natural(0));
                    // The body can move the index, to stop or to go on from where it was.
                    while let Held::Natural(k) = self.value((*index).into())
                        && k < count
                    {
                        self.run(body);
                        let k = self.value((*index).into()).natural();
                        self.held[index.0 as usize] = Some(Held::Natural(k + 1));
                    }
                }
                Line::If { condition, yes, no } => self.run(if self.value(*condition).natural() != 0 { yes } else { no }),
            }
        }
    }
    fn call(&mut self, piece: &str, x: &[Held]) -> Option<Held> {
        let natural = |k: usize| x[k].natural();
        let (wide, real) = (|k: usize| x[k].wide(), |k: usize| x[k].real());
        let most = self.most;
        // The largest one plus 1 is a power of two, so this keeps the bits that are there.
        let kept = |x: u64| Some(Held::Natural(x & most));
        let is = |x: bool| Some(Held::Natural(x as u64));
        let bits = match piece.rsplit_once('_').map(|x| x.1) {
            Some("4") => 4,
            Some("8") => 8,
            Some("16") => 16,
            Some("wide") => 64,
            Some("held") if most > u32::MAX as u64 => 64,
            _ => 32,
        };
        match piece {
            "add" => Some(Held::Real(real(0) + real(1))),
            "subtract" => Some(Held::Real(real(0) - real(1))),
            "multiply" => Some(Held::Real(real(0) * real(1))),
            "divide" => Some(Held::Real(real(0) / real(1))),
            "less" => is(real(0) < real(1)),
            "equal" => is(real(0) == real(1)),
            "exponential" => Some(Held::Real(real(0).exp())),
            "logarithm" => Some(Held::Real(real(0).ln())),
            "sine" => Some(Held::Real(real(0).sin())),
            "cosine" => Some(Held::Real(real(0).cos())),
            "is_not_zero" => is(real(0) != 0.0),
            "add_natural" => kept(natural(0).wrapping_add(natural(1))),
            "subtract_natural" => kept(natural(0).wrapping_sub(natural(1))),
            "multiply_natural" => kept(natural(0).wrapping_mul(natural(1))),
            // A size of a table that is empty divides only in threads that fail.
            "quotient_natural" => kept(natural(0).checked_div(natural(1)).unwrap_or(most)),
            "remainder_natural" => kept(natural(0).checked_rem(natural(1)).unwrap_or(most)),
            "less_natural" => is(natural(0) < natural(1)),
            "equal_natural" => is(natural(0) == natural(1)),
            "add_wide" => Some(Held::Wide(wide(0) + wide(1))),
            "subtract_wide" => Some(Held::Wide(wide(0) - wide(1))),
            "multiply_wide" => Some(Held::Wide(wide(0) * wide(1))),
            // The same as the code of the base, with its correction of a division that is not exact.
            "quotient_wide" => {
                let (x, y) = (wide(0), wide(1));
                let q = (x / y).floor();
                let left = x - q * y;
                Some(Held::Wide(if !q.is_finite() {
                    q
                } else if if y > 0.0 { left < 0.0 } else { left > 0.0 } {
                    q - 1.0
                } else if if y > 0.0 { left >= y } else { left <= y } {
                    q + 1.0
                } else {
                    q
                }))
            }
            "less_wide" => is(wide(0) < wide(1)),
            "equal_wide" => is(wide(0) == wide(1)),
            "is_not_zero_wide" => is(wide(0) != 0.0),
            "real_of_natural" => Some(Held::Real(natural(0) as f32)),
            "real_of_wide" => Some(Held::Real(wide(0) as f32)),
            "wide_of_natural" => Some(Held::Wide(natural(0) as f64)),
            "floor_of_real" => Some(Held::Wide(real(0).floor() as f64)),
            // Hardware can give anything for what is not a natural, so here it is the farthest place.
            "natural_of_wide" => Some(Held::Natural(if wide(0) >= 0.0 && wide(0) <= most as f64 { wide(0) as u64 } else { most })),
            "table" => {
                let (memory, start) = self.launch.tables[natural(0) as usize];
                Some(Held::Natural((memory.0 << SHIFT) + start))
            }
            "size" => Some(Held::Natural(self.launch.sizes[natural(0) as usize])),
            "thread" => Some(Held::Natural(self.number)),
            "count" => Some(Held::Natural(self.count)),
            "outside" => {
                self.outside.get_or_insert(Outside { step: natural(0) as u32, place: wide(1), size: natural(2) });
                None
            }
            "unfinished" => {
                self.is_finished = false;
                None
            }
            _ if piece.starts_with("read_") => {
                let found = self.on.at(piece, natural(0), natural(1), bits).map(|x| x.to_vec()).unwrap_or(vec![0; 8]);
                let whole = |x: &[u8]| x.iter().rev().fold(0u64, |all, &x| all << 8 | x as u64);
                Some(match piece {
                    "read_wide" => Held::Wide(f64::from_bits(whole(&found))),
                    "read_natural" | "read_held" => Held::Natural(whole(&found)),
                    "read_real_32" => Held::Real(f32::from_bits(whole(&found) as u32)),
                    _ => Held::Real(0.0),
                })
            }
            _ if piece.starts_with("write_") => {
                let bytes = match x[2] {
                    Held::Natural(x) => x.to_le_bytes(),
                    Held::Wide(x) => x.to_le_bytes(),
                    Held::Real(x) => (x.to_bits() as u64).to_le_bytes(),
                };
                if let Some(to) = self.on.at(piece, natural(0), natural(1), bits) {
                    let size = to.len();
                    to.copy_from_slice(&bytes[..size]);
                }
                None
            }
            _ => unreachable!("{piece} is no piece of the base"),
        }
    }
}

impl Backend for Processor {
    fn facts(&self) -> Vec<(&'static str, String)> {
        vec![("gpu.interface", "processor".into())]
    }
    fn longest(&self) -> Duration {
        Duration::MAX
    }
    fn free_bytes(&self) -> u64 {
        self.room.load(Ordering::Relaxed).saturating_sub(self.memories.values().map(|x| x.len() as u64).sum())
    }
    fn largest_memory(&self) -> u64 {
        ROOM
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        if bytes > self.free_bytes() {
            return Err(Failure::NoRoom);
        }
        self.next += 1;
        // Nobody can count on what a new memory holds.
        self.memories.insert(self.next, vec![0xA5; bytes as usize]);
        Ok(Memory(self.next))
    }
    fn free_memory(&mut self, memory: Memory) {
        self.memories.remove(&memory.0);
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        self.memories.get_mut(&to.0).expect("it is there")[start as usize..][..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        bytes.copy_from_slice(&self.memories[&from.0][start as usize..][..bytes.len()]);
        Ok(())
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        self.codes.push(Arc::new(code.clone()));
        Ok(Prepared(self.codes.len() - 1))
    }
    fn prepare_kernel(&mut self, _: &Kernel) -> Result<Prepared, Failure> {
        Err(Failure::Lacks("kernels"))
    }
    fn free_prepared(&mut self, _: Prepared) {}
    fn pieces(&self, _: &KernelWork) -> Option<u64> {
        None
    }
    fn at_once(&self, _: &KernelWork, _: u64, most: u64) -> u64 {
        most
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        let mut done = Done { times: vec![], outside: None, is_finished: true };
        for stage in stages {
            let from = Instant::now();
            for launch in stage {
                let Threads::Each { first, end } = launch.threads else { unreachable!("there are no kernels") };
                let code = self.codes[launch.code.0].clone();
                let most = if code.is_large { u64::MAX } else { u32::MAX as u64 };
                // Real hardware can start more threads than there are numbers.
                for number in first..=end {
                    let mut thread = Thread { on: self, launch, number, count: end, most, types: &code.types, held: vec![None; code.types.len()], outside: None, is_finished: true };
                    thread.run(&code.lines);
                    let (outside, is_finished) = (thread.outside, thread.is_finished);
                    done.outside = done.outside.or(outside);
                    done.is_finished &= is_finished;
                }
            }
            done.times.push(from.elapsed());
        }
        Ok(done)
    }
}
