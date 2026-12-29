//! Where the numbers that never change sit: on the hardware, or in the memory of the processor when there is no room. The
//! hardware reads those of the processor from there. Where it cannot, they are copied for the launches that read them, and a
//! copy leaves when its room is needed.

use crate::runtime::plan::{
    backend::{Backend, Failure, Memory},
    processor,
    worth::{Reading, Worth},
};
use std::{
    collections::{BTreeMap, HashMap},
    time::Instant,
};
use trognon_program::Id;

enum Place {
    There(Memory),
    /// In memory of the processor that the hardware reads by itself.
    Beside(Memory),
    Here(Vec<u8>),
}

struct Constant {
    place: Place,
    /// The bytes of its numbers, and those of its memory on the hardware.
    size: (usize, u64),
}

#[derive(Default)]
pub struct Constants {
    all: BTreeMap<Id, Constant>,
    /// The copies on the hardware of numbers that stay here, the oldest one first.
    copies: Vec<(Id, Memory)>,
    /// The most memory that a run asked for beside these numbers.
    most: u64,
    worth: Worth,
    /// The seconds that each one saves in a run when it is on the hardware.
    saves: HashMap<Id, f64>,
    /// How many runs there were, and how many there had been when each one last moved.
    runs: u64,
    moves: HashMap<Id, u64>,
    /// The bytes that moved until now, and how long that took.
    moved: (u64, f64),
    /// The most memory of the processor that this process had for itself, without these numbers.
    own: u64,
}

impl Constants {
    /// What this process has for itself now, without these numbers.
    fn own_now(&self) -> u64 {
        let here = self.all.values().map(|x| if let Place::Here(numbers) = &x.place { numbers.len() as u64 } else { 0 }).sum();
        processor::own_bytes().unwrap_or(0).saturating_sub(here)
    }
    /// Notes how much memory of the processor the work takes at this moment.
    pub fn look(&mut self) {
        self.own = self.own.max(self.own_now());
    }
    /// The bytes of the processor that these numbers can take. What the work needed once, it can need again, and the system
    /// ends a process that finds no memory.
    fn free_here(&self) -> u64 {
        processor::free_bytes().saturating_sub(self.own.saturating_sub(self.own_now()))
    }

    pub fn has(&self, id: Id) -> bool {
        self.all.contains_key(&id)
    }

    /// Keeps these numbers, on the hardware when there is room.
    pub fn add(&mut self, on: &mut dyn Backend, id: Id, numbers: &[u8], bytes: u64) -> Result<(), Failure> {
        let place = match sent(on, numbers, bytes) {
            Ok(memory) => Place::There(memory),
            Err(Failure::NoRoom) => beside(on, numbers, bytes)?,
            Err(failure) => return Err(failure),
        };
        self.all.insert(id, Constant { place, size: (numbers.len(), bytes) });
        Ok(())
    }

    /// Where a launch reads these numbers, once `bring` was called for it.
    pub fn at(&self, id: Id) -> Option<Memory> {
        match self.all.get(&id)?.place {
            Place::There(memory) => Some(memory),
            Place::Beside(memory) => Some(self.copy_of(id).unwrap_or(memory)),
            Place::Here(_) => self.copy_of(id),
        }
    }

    /// What a launch of this kind reads now. None when it reads no constant.
    pub fn reading(&self, kind: u64, constants: Vec<Id>) -> Option<Reading> {
        let is_beside = |id: &Id| !matches!(self.all[id].place, Place::There(_)) && self.copy_of(*id).is_none();
        (!constants.is_empty()).then(|| Reading { kind, is_beside: constants.iter().any(is_beside), constants })
    }
    pub fn took(&mut self, reading: Reading, seconds: f64) {
        self.worth.took(reading, seconds);
    }
    pub fn knows(&self, reading: &Reading) -> bool {
        self.worth.knows(reading)
    }
    pub fn read(&mut self, reading: Reading) {
        self.worth.read(reading);
    }

    /// How much a run gains for each byte of this one that is on the hardware.
    fn density(&self, id: Id) -> f64 {
        self.saves.get(&id).map_or(0.0, |x| x / self.all[&id].size.1.max(1) as f64)
    }

    /// Before a run, puts on the hardware the constants that save the most time for their bytes, in place of those that save
    /// the least.
    ///
    /// Nobody knows how many runs are left. So one comes once what it would have saved since it last moved is more than what this
    /// costs, and what is lost by waiting is never more than this cost. The moves of the others do not make it wait again.
    pub fn arrange(&mut self, on: &mut dyn Backend) -> Result<(), Failure> {
        self.look();
        self.worth.begin_run();
        self.saves = self.worth.seconds(|id| self.all[&id].size.1);
        self.runs += 1;
        // Those of the trials are of no use any more.
        while self.free_copy(on, &[]) {}
        let of = |is_there: bool| {
            let mut all: Vec<(f64, Id)> = self.all.iter().filter(|x| matches!(x.1.place, Place::There(_)) == is_there).map(|x| (self.density(*x.0), *x.0)).collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            all
        };
        let (there, mut others) = (of(true), of(false));
        others.reverse();
        let bytes = |id: Id| self.all[&id].size.1;
        let saves = |id: Id| self.saves.get(&id).copied().unwrap_or(0.0);
        let waited = |id: Id| self.runs - self.moves.get(&id).copied().unwrap_or(0);
        let cost = |bytes: u64| if self.moved.0 == 0 { 0.0 } else { bytes as f64 * self.moved.1 / self.moved.0 as f64 };
        let (mut leave, mut come) = (0, vec![]);
        let mut free = on.free_bytes().saturating_sub(self.most);
        for (density, id) in others.into_iter().filter(|x| x.0 > 0.0) {
            let (mut last, mut room, mut lost) = (leave, free, 0.0);
            while room < bytes(id) && last < there.len() && there[last].0 < density {
                room += bytes(there[last].1);
                lost += saves(there[last].1);
                last += 1;
            }
            let moved: u64 = bytes(id) + there[leave..last].iter().map(|x| bytes(x.1)).sum::<u64>();
            if room >= bytes(id) && (saves(id) - lost) * waited(id) as f64 > cost(moved) {
                (leave, free) = (last, room - bytes(id));
                come.push(id);
            }
        }
        let (mut leave, mut come) = (there[..leave].iter().map(|x| x.1).peekable(), come.into_iter().peekable());
        loop {
            let free = on.free_bytes();
            let next = come.peek().copied().filter(|id| self.all[id].size.1 <= free);
            let has_room = next.is_some_and(|id| self.all[&id].size.1.saturating_add(self.most) <= free);
            let other = leave.peek().copied().filter(|id| self.all[id].size.1 <= self.free_here());
            if let (Some(other), false) = (other, has_room) {
                self.leaves(on, other)?;
                self.moves.insert(other, self.runs);
                leave.next();
            } else if let Some(id) = next
                && self.enters(on, id)?
            {
                // What the run needs is not taken yet, so its room serves when both sides are full. The next ones to leave give
                // it back.
                self.moves.insert(id, self.runs);
                come.next();
            } else {
                break;
            }
        }
        Ok(())
    }

    fn copy_of(&self, id: Id) -> Option<Memory> {
        self.copies.iter().find(|x| x.0 == id).map(|x| x.1)
    }

    /// Whether this one has exactly these bytes. One of another length is not read.
    pub fn is(&self, on: &mut dyn Backend, id: Id, bytes: &[u8]) -> bool {
        let Some(constant) = self.all.get(&id).filter(|x| x.size.0 == bytes.len()) else { return false };
        match &constant.place {
            Place::Here(numbers) => numbers == bytes,
            Place::There(memory) | Place::Beside(memory) => {
                let mut found = vec![0; bytes.len()];
                on.read(*memory, 0, &mut found).is_ok() && found == bytes
            }
        }
    }

    /// The bytes on the hardware that can leave. The processor needs room for those of which it has no copy.
    pub fn can_leave(&self) -> u64 {
        let mut only_there: Vec<(f64, u64)> = self.all.iter().filter(|x| matches!(x.1.place, Place::There(_))).map(|x| (self.density(*x.0), x.1.size.1)).collect();
        let copies: Vec<Id> = self.copies.iter().map(|x| x.0).collect();
        let mut room = if only_there.is_empty() { 0 } else { self.free_here() };
        // `free_some` takes them in this order, as long as none is enough.
        only_there.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut all = self.bytes(&copies);
        for (_, bytes) in only_there {
            if bytes <= room {
                room -= bytes;
                all = all.saturating_add(bytes);
            }
        }
        all
    }
    /// The bytes of these on the hardware.
    pub fn bytes(&self, all: &[Id]) -> u64 {
        all.iter().filter_map(|x| self.all.get(x)).map(|x| x.size.1).sum()
    }

    /// The bytes that a launch that reads these must find on the hardware. There are none for those that it reads from the
    /// processor. When it never read any from there, nothing says yet that it can.
    pub fn needed(&self, all: &[Id]) -> u64 {
        if self.all.values().any(|x| matches!(x.place, Place::Beside(_))) { self.copied(all) } else { self.bytes(all) }
    }

    fn copied(&self, all: &[Id]) -> u64 {
        all.iter().filter_map(|x| self.all.get(x)).filter(|x| matches!(x.place, Place::Here(_))).map(|x| x.size.1).sum()
    }

    /// Makes sure that a run finds `needed` bytes, and room to copy what each of its launches reads.
    pub fn make_room(&mut self, on: &mut dyn Backend, needed: u64, launches: &[Vec<Id>], is_trial: bool) -> Result<(), Failure> {
        self.look();
        if !is_trial {
            self.most = self.most.max(needed);
        }
        loop {
            let copies = launches.iter().map(|x| self.copied(x)).max().unwrap_or(0);
            let (free, wanted) = (on.free_bytes(), needed.saturating_add(copies));
            if wanted <= free {
                // The next trials use what is free.
                return if is_trial { Ok(()) } else { self.settle(on, free.saturating_sub(self.most.saturating_add(copies))) };
            }
            if !self.free_some(on, wanted - free, &[])? {
                return Err(Failure::NoRoom);
            }
        }
    }

    /// Moves to the hardware what fits in these bytes, and first what saves the most.
    fn settle(&mut self, on: &mut dyn Backend, mut free: u64) -> Result<(), Failure> {
        let mut all: Vec<(f64, Id, u64)> = self.all.iter().filter(|x| !matches!(x.1.place, Place::There(_)) && self.copy_of(*x.0).is_none()).map(|x| (self.density(*x.0), *x.0, x.1.size.1)).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, id, bytes) in all {
            if bytes <= free {
                if !self.enters(on, id)? {
                    return Ok(());
                }
                free -= bytes;
            }
        }
        Ok(())
    }

    /// Moves this one to the hardware. Says whether there was room.
    fn enters(&mut self, on: &mut dyn Backend, id: Id) -> Result<bool, Failure> {
        let constant = self.all.get_mut(&id).expect("it is one of them");
        let start = Instant::now();
        let found = match &constant.place {
            Place::Here(numbers) => sent(on, numbers, constant.size.1),
            Place::There(memory) | Place::Beside(memory) => copied(on, *memory, constant.size),
        };
        match found {
            Ok(memory) => {
                if let Place::Beside(old) = std::mem::replace(&mut constant.place, Place::There(memory)) {
                    on.free_memory(old);
                }
                self.moved = (self.moved.0 + constant.size.1, self.moved.1 + start.elapsed().as_secs_f64());
                Ok(true)
            }
            Err(Failure::NoRoom) => Ok(false),
            Err(failure) => Err(failure),
        }
    }

    /// Moves this one from the hardware to the memory of the processor.
    fn leaves(&mut self, on: &mut dyn Backend, id: Id) -> Result<(), Failure> {
        let constant = self.all.get_mut(&id).expect("it is one of them");
        let Place::There(memory) = constant.place else { return Ok(()) };
        let start = Instant::now();
        constant.place = match on.new_memory_beside(constant.size.1) {
            Ok(new) => {
                on.copy(memory, new, whole(constant.size)).inspect_err(|_| on.free_memory(new))?;
                Place::Beside(new)
            }
            Err(Failure::NoRoom) => {
                let mut numbers = here(constant.size.0)?;
                numbers.resize(constant.size.0, 0);
                on.read(memory, 0, &mut numbers)?;
                Place::Here(numbers)
            }
            Err(failure) => return Err(failure),
        };
        on.free_memory(memory);
        self.moved = (self.moved.0 + constant.size.1, self.moved.1 + start.elapsed().as_secs_f64());
        Ok(())
    }

    fn free_copy(&mut self, on: &mut dyn Backend, but: &[Id]) -> bool {
        let Some(k) = self.copies.iter().position(|x| !but.contains(&x.0)) else { return false };
        on.free_memory(self.copies.remove(k).1);
        true
    }

    /// Gives memory of the hardware back, but not what these need. Says whether there was some.
    pub fn free_some(&mut self, on: &mut dyn Backend, missing: u64, but: &[Id]) -> Result<bool, Failure> {
        if self.free_copy(on, but) {
            return Ok(true);
        }
        // Nothing leaves for a memory that would still have no room.
        if missing > self.can_leave() {
            return Ok(false);
        }
        // Each run reads from the processor what does not stay there. So those that save the least time leave, and as few bytes as
        // possible.
        let room = self.free_here();
        let there = self.all.iter().filter(|x| matches!(x.1.place, Place::There(_)) && x.1.size.1 <= room && !but.contains(x.0));
        let order = |id: Id, bytes: u64| (self.density(id), if bytes >= missing { (0, bytes) } else { (1, u64::MAX - bytes) });
        let first = there.map(|x| (order(*x.0, x.1.size.1), *x.0)).min_by(|(a, _), (b, _)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let Some((_, id)) = first else { return Ok(false) };
        self.leaves(on, id)?;
        Ok(true)
    }

    /// Copies to the hardware what a launch reads and that is not there. With `is_trial`, also what it can read from the
    /// processor, as far as others can leave for it: a trial says how fast a part is, and not where its constants happen to be.
    /// All the parts with the same code and the same sizes take this time.
    pub fn bring(&mut self, on: &mut dyn Backend, all: &[Id], is_trial: bool) -> Result<(), Failure> {
        for &id in all {
            let is_beside = matches!(self.all[&id].place, Place::Beside(_));
            if matches!(self.all[&id].place, Place::There(_)) || self.copy_of(id).is_some() || (is_beside && !is_trial) {
                continue;
            }
            let memory = loop {
                let Constant { place, size } = &self.all[&id];
                let missing = size.1.saturating_sub(on.free_bytes());
                let found = match place {
                    Place::Here(numbers) => sent(on, numbers, size.1),
                    Place::There(memory) | Place::Beside(memory) => copied(on, *memory, *size),
                };
                match found {
                    Err(Failure::NoRoom) if self.free_some(on, missing, all)? => {}
                    // Nothing can leave for it, and it can be read where it is.
                    Err(Failure::NoRoom) if is_beside => break None,
                    found => break Some(found?),
                }
            };
            self.copies.extend(memory.map(|x| (id, x)));
        }
        Ok(())
    }
}

/// The bytes that are copied from a memory to another one. The last word is whole.
fn whole((numbers, bytes): (usize, u64)) -> u64 {
    bytes.min((numbers as u64).next_multiple_of(8))
}

/// New memory of the hardware with the numbers of another memory in it.
fn copied(on: &mut dyn Backend, from: Memory, size: (usize, u64)) -> Result<Memory, Failure> {
    let memory = on.new_memory(size.1)?;
    on.copy(from, memory, whole(size)).inspect_err(|_| on.free_memory(memory))?;
    Ok(memory)
}

/// These numbers in the memory of the processor, where the hardware reads them when it can.
fn beside(on: &mut dyn Backend, numbers: &[u8], bytes: u64) -> Result<Place, Failure> {
    // A system can promise more than it has, and end the process later.
    if bytes <= processor::free_bytes() {
        match on.new_memory_beside(bytes) {
            Ok(memory) => {
                return on.write(memory, 0, numbers).map(|()| Place::Beside(memory)).inspect_err(|_| on.free_memory(memory));
            }
            Err(Failure::NoRoom) => {}
            Err(failure) => return Err(failure),
        }
    }
    let mut all = here(numbers.len())?;
    all.extend_from_slice(numbers);
    Ok(Place::Here(all))
}

/// Memory of the processor.
fn here(bytes: usize) -> Result<Vec<u8>, Failure> {
    // A system can promise more than it has, and end the process later.
    if bytes as u64 > processor::free_bytes() {
        return Err(Failure::NoRoom);
    }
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
