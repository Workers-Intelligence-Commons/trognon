//! The memory of a piece of hardware: what all the programs take there (ADR 0054), and where the numbers that never change sit.

use crate::hardware::backend::{Backend, Done, Kernel};
use crate::kernel_selection::basic_operations::Code;
use crate::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Prepared};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};
use trognon_user_program::Id;

/// What Trognon takes on one piece of hardware, and the most that it can take.
#[derive(Debug)]
pub struct Share {
    limit: AtomicU64,
    used: AtomicU64,
}

impl Default for Share {
    fn default() -> Share {
        Share { limit: AtomicU64::new(u64::MAX), used: AtomicU64::new(0) }
    }
}

impl Share {
    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Relaxed);
    }
    pub fn used(&self) -> u64 {
        self.used.load(Relaxed)
    }
}

/// Hardware whose tables are counted in a share.
pub struct Counted {
    on: Box<dyn Backend>,
    share: Arc<Share>,
    bytes: HashMap<Memory, u64>,
}

impl Counted {
    pub fn new(on: Box<dyn Backend>, share: Arc<Share>) -> Counted {
        Counted { on, share, bytes: HashMap::new() }
    }
}

impl Backend for Counted {
    fn longest(&self) -> std::time::Duration {
        self.on.longest()
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.on.facts()
    }
    fn free_bytes(&self) -> u64 {
        self.on.free_bytes().min(self.share.limit.load(Relaxed).saturating_sub(self.share.used()))
    }
    fn largest_memory(&self) -> u64 {
        self.on.largest_memory()
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        if bytes > self.on.free_bytes() {
            return Err(Failure::NoRoom);
        }
        // Another program can take memory at the same time.
        let limit = self.share.limit.load(Relaxed);
        let more = |used: u64| used.checked_add(bytes).filter(|&x| x <= limit);
        self.share.used.try_update(Relaxed, Relaxed, more).map_err(|_| Failure::NoRoom)?;
        let memory = self.on.new_memory(bytes).inspect_err(|_| {
            self.share.used.fetch_sub(bytes, Relaxed);
        })?;
        self.bytes.insert(memory, bytes);
        Ok(memory)
    }
    fn free_memory(&mut self, memory: Memory) {
        self.on.free_memory(memory);
        self.share.used.fetch_sub(self.bytes.remove(&memory).unwrap_or(0), Relaxed);
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        self.on.write(to, start, bytes)
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        self.on.read(from, start, bytes)
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        self.on.prepare(code)
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        self.on.prepare_kernel(kernel)
    }
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        self.on.pieces(of)
    }
    fn at_once(&self, of: &KernelWork, first: u64, most: u64) -> u64 {
        self.on.at_once(of, first, most)
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.on.free_prepared(code);
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        self.on.run(stages)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        // The hardware takes back all the memory of a program that goes away.
        self.share.used.fetch_sub(self.bytes.values().sum(), Relaxed);
    }
}

enum Place {
    There(Memory),
    Here(Vec<u8>),
}

struct Constant {
    place: Place,
    /// The bytes of its numbers, and those of its memory on the hardware.
    size: (usize, u64),
}

/// Where the numbers that never change sit: on the hardware, or in the memory of the processor when there is no room. Those of
/// the processor are copied for the launches that read them, and a copy leaves when its room is needed.
#[derive(Default)]
pub struct Constants {
    all: BTreeMap<Id, Constant>,
    /// The copies on the hardware of numbers that stay here, the oldest one first.
    copies: Vec<(Id, Memory)>,
    /// The most memory that a run asked for beside these numbers.
    most: u64,
}

impl Constants {
    /// Keeps these numbers, on the hardware when there is room.
    pub fn add(&mut self, on: &mut dyn Backend, id: Id, numbers: &[u8], bytes: u64) -> Result<(), Failure> {
        let place = match sent(on, numbers, bytes) {
            Ok(memory) => Place::There(memory),
            Err(Failure::NoRoom) => {
                let mut here = room(numbers.len())?;
                here.extend_from_slice(numbers);
                Place::Here(here)
            }
            Err(failure) => return Err(failure),
        };
        self.all.insert(id, Constant { place, size: (numbers.len(), bytes) });
        Ok(())
    }

    /// Where a launch reads these numbers, once `bring` was called for it.
    pub fn at(&self, id: Id) -> Option<Memory> {
        match self.all.get(&id)?.place {
            Place::There(memory) => Some(memory),
            Place::Here(_) => self.copies.iter().find(|x| x.0 == id).map(|x| x.1),
        }
    }

    /// Whether this one has exactly these bytes. One of another length is not read.
    pub fn is(&self, on: &mut dyn Backend, id: Id, bytes: &[u8]) -> bool {
        let Some(constant) = self.all.get(&id).filter(|x| x.size.0 == bytes.len()) else { return false };
        match &constant.place {
            Place::Here(numbers) => numbers == bytes,
            Place::There(memory) => {
                let mut found = vec![0; bytes.len()];
                on.read(*memory, 0, &mut found).is_ok() && found == bytes
            }
        }
    }

    /// The bytes on the hardware, which can all leave.
    pub fn there(&self) -> u64 {
        self.all.iter().filter(|(id, x)| matches!(x.place, Place::There(_)) || self.copies.iter().any(|y| y.0 == **id)).map(|x| x.1.size.1).sum()
    }

    fn copied(&self, all: &[Id]) -> u64 {
        all.iter().filter_map(|x| self.all.get(x)).filter(|x| matches!(x.place, Place::Here(_))).map(|x| x.size.1).sum()
    }

    /// Makes sure that a run finds `needed` bytes, and room to copy what each of its launches reads.
    pub fn make_room(&mut self, on: &mut dyn Backend, needed: u64, launches: &[Vec<Id>]) -> Result<(), Failure> {
        self.most = self.most.max(needed);
        loop {
            let copies = launches.iter().map(|x| self.copied(x)).max().unwrap_or(0);
            let (free, wanted) = (on.free_bytes(), needed.saturating_add(copies));
            if wanted <= free {
                return self.settle(on, free.saturating_sub(self.most.saturating_add(copies)));
            }
            if !self.free_some(on, wanted - free, &[])? {
                return Err(Failure::NoRoom);
            }
        }
    }

    /// Moves to the hardware what fits in these bytes.
    fn settle(&mut self, on: &mut dyn Backend, mut free: u64) -> Result<(), Failure> {
        let copies = &self.copies;
        for (_, constant) in self.all.iter_mut().filter(|x| copies.iter().all(|y| y.0 != *x.0)) {
            let Place::Here(numbers) = &constant.place else { continue };
            if constant.size.1 <= free {
                match sent(on, numbers, constant.size.1) {
                    Ok(memory) => constant.place = Place::There(memory),
                    Err(Failure::NoRoom) => return Ok(()),
                    Err(failure) => return Err(failure),
                }
                free -= constant.size.1;
            }
        }
        Ok(())
    }

    /// Gives memory of the hardware back, but not what these need. Says whether there was some.
    pub fn free_some(&mut self, on: &mut dyn Backend, missing: u64, but: &[Id]) -> Result<bool, Failure> {
        if let Some(k) = self.copies.iter().position(|x| !but.contains(&x.0)) {
            on.free_memory(self.copies.remove(k).1);
            return Ok(true);
        }
        // Each run copies what does not stay there, so as few bytes as possible leave.
        let there = self.all.iter().filter(|x| matches!(x.1.place, Place::There(_)) && !but.contains(x.0));
        let Some((&id, _)) = there.min_by_key(|x| if x.1.size.1 >= missing { (0, x.1.size.1) } else { (1, u64::MAX - x.1.size.1) }) else { return Ok(false) };
        let constant = self.all.get_mut(&id).expect("it was just found");
        let Place::There(memory) = constant.place else { unreachable!("only these were looked at") };
        let mut numbers = room(constant.size.0)?;
        numbers.resize(constant.size.0, 0);
        on.read(memory, 0, &mut numbers)?;
        on.free_memory(memory);
        constant.place = Place::Here(numbers);
        Ok(true)
    }

    /// Copies to the hardware what a launch reads and that is not there.
    pub fn bring(&mut self, on: &mut dyn Backend, all: &[Id]) -> Result<(), Failure> {
        for &id in all {
            if self.at(id).is_some() {
                continue;
            }
            let memory = loop {
                let Constant { place: Place::Here(numbers), size } = &self.all[&id] else { unreachable!("it is not there") };
                let bytes = size.1;
                let missing = bytes.saturating_sub(on.free_bytes());
                match sent(on, numbers, bytes) {
                    Err(Failure::NoRoom) if self.free_some(on, missing, all)? => {}
                    found => break found?,
                }
            };
            self.copies.push((id, memory));
        }
        Ok(())
    }
}

/// Memory of the processor.
fn room(bytes: usize) -> Result<Vec<u8>, Failure> {
    let mut all = vec![];
    all.try_reserve_exact(bytes).map_err(|_| Failure::NoRoom)?;
    Ok(all)
}

/// New memory of the hardware with these numbers in it.
pub fn sent(on: &mut dyn Backend, numbers: &[u8], bytes: u64) -> Result<Memory, Failure> {
    let memory = on.new_memory(bytes)?;
    if let Err(failure) = on.write(memory, 0, numbers) {
        on.free_memory(memory);
        return Err(failure);
    }
    Ok(memory)
}
