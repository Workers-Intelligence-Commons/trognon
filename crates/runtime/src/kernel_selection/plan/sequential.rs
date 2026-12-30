//! Runs the parts of a program one after the other. It is what runs when no plan is accepted (ADR 0063).

mod forced;
mod kernels;
mod length;
mod rows;
mod trial;

use crate::kernel_selection::plan::{
    backend::{self, After, Backend, Failure, Launch, Memory, Outside, Prepared, Threads},
    cache::Cache,
    check::{self, accepts},
    chosen::Chosen,
    constants::{Constants, sent},
    groups::{groups, one_by_one},
    moments::Moments,
    places::{Life, places},
};
pub use crate::kernel_selection::plan::chosen::{Choice, Ways};
use kernels::{Used, next_groups};
use rows::Rows;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use crate::kernel_selection::assembler::{
    Code, Given as Value, Line, Type, after,
    base::PIECES,
    cut::cut,
    parts::{self, Counts, Does, Extent, Item, Kernels, Made, NotYet, Part, Parts, Placed, Store, Table, Written},
};
use trognon_user_program::{Id, Program, Step};

#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// The run lacks the numbers of this step, or does not have as many as its sizes say.
    NotGiven(Id),
    /// This size is larger than its maximum.
    TooLarge(Id),
    Outside(Outside),
    /// The memory is too small. Nothing has changed.
    NoRoom,
    /// The check refused the plan, so Trognon has a mistake (ADR 0063).
    WrongPlan,
    /// The kernel with this rank does not serve for the sizes of this run. A run never ends with it.
    Unfit(usize),
    /// What a kernel would read has a fault, and only the base can say whether somebody needs this number. A run never ends
    /// with it.
    Faulty,
    NotYet(NotYet),
    /// Trognon itself failed in the middle of its work, so nobody knows what this program holds.
    Broken,
    Hardware(Failure),
}
impl From<Failure> for Stop {
    fn from(failure: Failure) -> Stop {
        if failure == Failure::NoRoom { Stop::NoRoom } else { Stop::Hardware(failure) }
    }
}
impl From<NotYet> for Stop {
    fn from(x: NotYet) -> Stop {
        Stop::NotYet(x)
    }
}

/// What a run gives: its sizes, and the bytes of its tables.
#[derive(Debug, Clone, Default)]
pub struct Given {
    pub sizes: HashMap<Id, u32>,
    pub tables: HashMap<Id, Vec<u8>>,
}

/// A part whose code is ready.
struct Ready {
    part: Arc<Part>,
    /// Its rank in the codes of the program.
    code: usize,
    /// What each thread holds between two launches, when it can stop.
    held: Vec<Type>,
    pace: Pace,
    /// How many threads the last run had, and the seconds that they took.
    last: Option<(u64, f64)>,
}

/// How large a launch is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pace {
    threads: u32,
    /// The most steps of each thread.
    steps: u32,
}
/// What is looked for to do more steps in the same time.
#[derive(Clone, Copy, PartialEq)]
enum Search {
    FewerThreads,
    MoreThreads,
    Done,
}
const FIRST: Pace = Pace { threads: 1, steps: 1 };
enum Work {
    Part(Ready),
    Steps { along: Id, count: Extent, starts: List, nexts: List },
}
/// Pieces of the work, and the groups of those that can run together, by their ranks.
struct List {
    all: Vec<Work>,
    groups: Vec<Vec<usize>>,
}
/// Everything that gives some results.
struct Plan {
    /// One for each item.
    work: List,
    items: Vec<Item>,
    made: HashMap<Made, bool>,
    /// The sizes that the hardware has to calculate first, and the tables of places that say how far others grow.
    asked: Vec<Made>,
    /// The sizes that the parts use.
    extents: Vec<Extent>,
    /// The first and the last group that use each table, then the first and the last piece when they run one by one.
    lives: [HashMap<Table, (usize, usize)>; 2],
    /// Whether there is no room to run parts together.
    is_apart: bool,
    /// The values that could have a table of their own, and whether they need one before anything is measured.
    choices: Ways,
    /// Where the tables were in the last run, and what they needed.
    places: (Vec<Life>, Vec<u64>, u64),
    /// Whether the check accepted these places.
    accepted: Option<(Vec<u64>, bool, bool)>,
}

struct Kept {
    memory: Memory,
    sizes: Vec<u64>,
    /// How many numbers it has.
    count: u64,
    rows: Option<Arc<Rows>>,
}

/// The memory that a run needs beside what never changes.
struct Needed {
    /// What is given back or kept has a memory of its own. The others share some with those of other moments.
    own: Vec<(u64, Table)>,
    others: Vec<Table>,
    /// The memories that those share.
    shared: Vec<u64>,
    /// The most bytes that one memory can have.
    largest: u64,
    /// What the run gives.
    numbers: Vec<(Table, u64)>,
    held: u64,
    /// What never changes and that each part reads.
    constants: Vec<Vec<Id>>,
    all: u64,
}

/// The memory of one run.
#[derive(Default)]
struct Room {
    /// Where each table is: a memory, and how many bytes come before it.
    tables: HashMap<Table, (Memory, u64)>,
    all: Vec<Memory>,
    /// What the threads hold between two launches. One part runs at a time, so all use the same.
    held: Option<Memory>,
    /// The current step of each recursion that is made step by step.
    steps: HashMap<Id, u64>,
    /// The largest number of each step that was asked for first. None when it has no numbers.
    largest: HashMap<Made, Option<f64>>,
    /// The places that were asked for first.
    places: HashMap<Id, Vec<f64>>,
    /// The rows of the tables where they follow each other.
    rows: RefCell<HashMap<Id, Arc<Rows>>>,
    /// Whether 32 bits are not enough for a size or a table.
    is_large: bool,
}

/// What the driver is given.
enum Source {
    Code(Arc<Code>),
    /// The kernel, and what comes after it.
    Kernel { rank: usize, setting: u32, next: Option<Arc<Code>> },
}

pub struct Sequential {
    program: Program,
    backend: Box<dyn Backend>,
    /// How long the hardware can be kept busy at once (ADR 0064).
    longest: Duration,
    constants: Constants,
    kept: HashMap<Id, Kept>,
    /// Each place where a kernel fits, and what has to be true for it to serve.
    placed: Vec<Placed>,
    used: Vec<Used>,
    /// Whether the program is what the only kernel calculates, which is then compared with the base.
    is_alone: bool,
    /// The settings of a kernel for the runs of this size, where those that were chosen do not serve.
    others: HashMap<(usize, u64), u32>,
    /// By what they give, and by the ways that were chosen.
    plans: HashMap<(Vec<Made>, Ways), Plan>,
    /// What was written for the plans, until a run is done.
    written: Written,
    /// The code of each part in `written` by its address, and what its threads hold.
    cuts: HashMap<usize, (usize, Vec<Type>)>,
    /// What the trials found, by what a run gives (ADR 0062).
    found: HashMap<Vec<Made>, Chosen>,
    /// The ways for the runs that did not fit with those, by the size of the run, and the bytes that there were.
    smallest: HashMap<(Vec<Made>, u64), (Ways, u64)>,
    /// Where it is remembered for the next time.
    cache: Option<Arc<Cache>>,
    /// Set while a part runs only to be measured: past this time, it is of no use.
    trial: Option<Duration>,
    /// How many runs came before.
    runs: u64,
    /// Each code, and what is ready of it: with naturals of 32 bits, then with those of 64 bits. None once no plan uses it.
    codes: Vec<Option<(Source, [Option<Prepared>; 2])>>,
    /// The rank of each code, and of each kernel with its settings.
    ranks: HashMap<Arc<Code>, usize>,
    ranks_of_kernels: HashMap<(String, u32, Option<Arc<Code>>), usize>,
    /// Whether naturals of 64 bits always serve.
    is_always_large: bool,
    /// Whether the places where the codes are cut were chosen, and how many steps this machine prepares at once.
    is_cut: bool,
    at_once: usize,
    /// Whether a test asked for wrong plans, and how many the check refused.
    is_wrong: bool,
    refused: usize,
    /// How many times several parts were sent at once.
    side_by_side: usize,
    /// How many launches had a kernel joined with what comes next.
    joined: usize,
    /// The kernels that read a table with a fault that nobody else reads. They would give wrong numbers at each run.
    wary: HashSet<usize>,
    /// How many times a run had to start again.
    restarts: usize,
}

/// The value whose numbers this table holds.
fn value_of(made: &Made) -> Option<Id> {
    if let Made::Whole(id) | Made::Once { value: id, .. } = made { Some(*id) } else { None }
}

/// Which values get a table of their own before anything is measured: the tables that the program wrote, and the values
/// that would otherwise be calculated more times than they have numbers.
fn first_choice(_: Id, counts: Counts) -> bool {
    counts.is_written || counts.cells < counts.times
}

/// Says the first fault that three tables of faults hold.
fn look() -> Code {
    let mut code = Code::default();
    let mut call = |lines: &mut Vec<Line>, piece: &str, given: &[Value], of: Option<Type>| {
        let to = of.map(|of| code.var(of));
        lines.push(Line::Call { piece: piece.into(), given: given.to_vec(), to });
        to.map_or(Value::Natural(0), Value::Var)
    };
    let (natural, wide, address) = (Some(Type::Natural), Some(Type::Wide), Some(Type::Address));
    let (mut lines, mut inside, mut found) = (vec![], vec![], vec![]);
    let thread = call(&mut lines, "thread", &[], natural);
    let count = call(&mut lines, "count", &[], natural);
    let is_inside = call(&mut lines, "less_natural", &[thread, count], natural);
    let table = [0, 1, 2].map(|k| call(&mut inside, "table", &[Value::Natural(k)], address));
    let step = call(&mut inside, "read_wide", &[table[0], thread], wide);
    let is_fault = call(&mut inside, "is_not_zero_wide", &[step], natural);
    let step = call(&mut found, "natural_of_wide", &[step], natural);
    let step = call(&mut found, "subtract_natural", &[step, Value::Natural(1)], natural);
    let place = call(&mut found, "read_wide", &[table[1], thread], wide);
    let size = call(&mut found, "read_wide", &[table[2], thread], wide);
    let size = call(&mut found, "natural_of_wide", &[size], natural);
    call(&mut found, "outside", &[step, place, size], None);
    inside.push(Line::If { condition: is_fault, yes: found, no: vec![] });
    lines.push(Line::If { condition: is_inside, yes: inside, no: vec![] });
    code.lines = lines;
    code
}

/// Does this with each table that a piece of the work uses.
fn used(item: &Item, with: &mut impl FnMut(&Table)) {
    match item {
        Item::Part(part) => part.tables.iter().for_each(with),
        Item::Steps(steps) => steps.starts.iter().chain(&steps.nexts).for_each(|x| used(x, &mut *with)),
    }
}

/// The kernels that read a table that can have faults.
fn readers_of_faults(items: &[Item]) -> Vec<usize> {
    items.iter().flat_map(|item| match item {
        Item::Part(part) => match part.does {
            Does::Kernel { rank, .. } if part.of_kernel().iter().any(|x| matches!(x, Table::Faults(..))) => vec![rank],
            _ => vec![],
        },
        Item::Steps(steps) => [&steps.starts, &steps.nexts].into_iter().flat_map(|x| readers_of_faults(x)).collect(),
    }).collect()
}

/// The sizes that these parts use.
fn extents(items: &[Item], all: &mut Vec<Extent>) {
    for item in items {
        match item {
            Item::Part(part) => all.extend(part.sizes.iter().chain(&part.threads)),
            Item::Steps(steps) => {
                all.push(steps.count);
                extents(&steps.starts, all);
                extents(&steps.nexts, all);
            }
        }
    }
}

/// The sizes of what a recursion starts from.
fn start_of(p: &Program, id: Id) -> Vec<Extent> {
    let Step::Before { start, .. } = p.step(id) else { unreachable!("only recursions keep something") };
    parts::sizes(p, *start)
}

/// Every value of a size that changes from one place to another.
fn largest(size: Id) -> Made {
    Made::Once { value: size, conditions: vec![], fixed: vec![], order: vec![] }
}

/// The numbers that never change and that a part reads.
fn constants_of(part: &Part, all: &Constants) -> Vec<Id> {
    part.tables.iter().filter_map(|x| if let Table::Numbers(id) = x { Some(*id) } else { None }).filter(|&id| all.has(id)).collect()
}
/// The same, for each group of parts that run together.
fn read_by(list: &List, is_apart: bool, all: &Constants, to: &mut Vec<Vec<Id>>) {
    let apart = is_apart.then(|| one_by_one(list.all.len()));
    for group in apart.as_ref().unwrap_or(&list.groups) {
        let mut read = vec![];
        for &rank in group {
            match &list.all[rank] {
                Work::Part(ready) => read.extend(constants_of(&ready.part, all)),
                Work::Steps { starts, nexts, .. } => [starts, nexts].into_iter().for_each(|x| read_by(x, is_apart, all, to)),
            }
        }
        // Two parts can read the same numbers.
        read.sort_unstable();
        read.dedup();
        to.push(read);
    }
}

/// Whether the threads of each part hold something between two launches.
fn holding(work: &[Work], all: &mut HashMap<*const Part, bool>) {
    for work in work {
        match work {
            Work::Part(ready) => drop(all.insert(Arc::as_ptr(&ready.part), !ready.held.is_empty())),
            Work::Steps { starts, nexts, .. } => [starts, nexts].into_iter().for_each(|x| holding(&x.all, all)),
        }
    }
}

/// How many values the threads of the longest of these codes hold.
fn longest_of(items: &[Item]) -> usize {
    let of = |item: &Item| match item {
        Item::Part(part) => if let Does::Code(code) = &part.does { code.types.len() } else { 0 },
        Item::Steps(x) => longest_of(&x.starts).max(longest_of(&x.nexts)),
    };
    items.iter().map(of).max().unwrap_or(0)
}

/// The codes of these pieces of work.
fn codes_of(work: &[Work], all: &mut HashSet<usize>) {
    for work in work {
        match work {
            Work::Part(ready) => drop(all.insert(ready.code)),
            Work::Steps { starts, nexts, .. } => [starts, nexts].into_iter().for_each(|x| codes_of(&x.all, all)),
        }
    }
}

/// The bytes of a table. Its last word is whole, because a thread can read all of it.
fn bytes(numbers: u64, bits: u64) -> u64 {
    (numbers.saturating_mul(bits)).div_ceil(64).max(1) * 8
}

impl Sequential {
    pub fn new(program: Program, backend: Box<dyn Backend>, longest: Duration, constants: &HashMap<Id, &[u8]>) -> Result<Sequential, Stop> {
        let mut new = Sequential { program, backend, longest, constants: Constants::default(), kept: HashMap::new(), placed: vec![], used: vec![], is_alone: false, others: HashMap::new(), plans: HashMap::new(), written: Written::default(), cuts: HashMap::new(), found: HashMap::new(), cache: None, trial: None, runs: 0, codes: vec![], ranks: HashMap::new(), ranks_of_kernels: HashMap::new(), is_always_large: false, smallest: HashMap::new(), is_cut: false, at_once: PIECES.len(), is_wrong: false, refused: 0, side_by_side: 0, joined: 0, wary: HashSet::new(), restarts: 0 };
        let none = Given::default();
        for id in new.program.ids().filter(|&id| matches!(new.program.step(id), Step::Constant { .. })).collect::<Vec<_>>() {
            let numbers = constants.get(&id).ok_or(Stop::NotGiven(id))?;
            let bytes = new.room_for(id, numbers, &Room::default(), &none)?;
            new.constants.add(&mut *new.backend, id, numbers, bytes)?;
        }
        Ok(new)
    }

    /// Remembers there what the trials find, and looks there before them.
    pub fn remember_in(&mut self, cache: Arc<Cache>) {
        self.cache = Some(cache);
    }

    /// Uses naturals of 64 bits also where 32 are enough, so that tests can try them on small tables.
    pub fn use_large_naturals(&mut self) {
        self.is_always_large = true;
    }

    /// The bytes that a table with these numbers takes.
    fn room_for(&self, id: Id, numbers: &[u8], room: &Room, given: &Given) -> Result<u64, Stop> {
        let count = self.count(&parts::sizes(&self.program, id), room, given)?;
        let bits = parts::store_of(&self.program, &Table::Numbers(id)).bits();
        if numbers.len() as u64 != count.saturating_mul(bits).div_ceil(8) {
            return Err(Stop::NotGiven(id));
        }
        Ok(bytes(count, bits))
    }

    /// Does this again with less on the hardware, as long as there is no room and something can leave.
    fn with_room(&mut self, bytes: u64, take: impl Fn(&mut dyn Backend) -> Result<Memory, Failure>) -> Result<Memory, Stop> {
        loop {
            match take(&mut *self.backend) {
                Err(Failure::NoRoom) => {
                    let missing = bytes.saturating_sub(self.backend.free_bytes());
                    if !self.constants.free_some(&mut *self.backend, missing, &[])? {
                        return Err(Stop::NoRoom);
                    }
                }
                found => return Ok(found?),
            }
        }
    }

    fn extent(&self, extent: Extent, room: &Room, given: &Given) -> Result<u64, Stop> {
        Ok(match extent {
            Extent::Step(along) => room.steps[&along],
            Extent::Rank(id) => id.0 as u64 + 1,
            // A wide number is exact up to 2⁵³.
            Extent::Most => if room.is_large { 1 << 53 } else { u32::MAX as u64 },
            Extent::IsKept(id) => self.kept.contains_key(&id) as u64,
            Extent::Kept(id, k) => match self.kept.get(&id) {
                Some(kept) => kept.sizes[k as usize],
                // Before a run kept something, the table is its start. A number is a table where nothing is written.
                None => match start_of(&self.program, id).get(k as usize) {
                    Some(&size) => self.extent(size, room, given)?,
                    None => 0,
                },
            },
            Extent::Grown(id, k) => {
                let Step::Replace { table, places, .. } = self.program.step(id) else { unreachable!("only written rows make a table grow") };
                let old = self.extent(parts::sizes(&self.program, *table)[k as usize], room, given)?;
                match places.get(k as usize).and_then(|x| room.largest[&Made::Whole(*x)]) {
                    Some(place) => old.max((place as u64).saturating_add(1)),
                    None => old,
                }
            }
            Extent::Rows(id) => self.rows(id, room).total,
            Extent::Halvings(id) => {
                let count = self.firsts(id, room, given)?;
                count.max(1).checked_next_power_of_two().map_or(64, |x| x.trailing_zeros() as u64)
            }
            Extent::Run => self.runs,
            Extent::Of(id) | Extent::Largest(id) => {
                let asked = if let Extent::Of(_) = extent { Made::Whole(id) } else { largest(id) };
                let size = match room.largest.get(&asked) {
                    // No size is smaller than its range, also when nobody knows it because each thread failed.
                    Some(size) => size.unwrap_or(0.0).max(self.program.known(id).range.low),
                    None => parts::size(&self.program, id, &given.sizes).ok_or(Stop::NotGiven(id))?,
                };
                size.max(0.0) as u64
            }
        })
    }
    /// The rows of a table where they follow each other: those that were kept, then those that this run writes.
    fn rows(&self, table: Id, room: &Room) -> Arc<Rows> {
        if let Some(known) = room.rows.borrow().get(&table) {
            return known.clone();
        }
        let found = match self.program.step(table) {
            Step::Copy { of, .. } => self.rows(*of, room),
            Step::Replace { table: old, places, .. } => {
                let old = self.rows(*old, room);
                Arc::new(old.with(&places.iter().map(|x| &room.places[x][..]).collect::<Vec<_>>()))
            }
            _ => self.kept.get(&table).and_then(|x| x.rows.clone()).unwrap_or_default(),
        };
        room.rows.borrow_mut().insert(table, found.clone());
        found
    }
    /// How many first places such a table has.
    fn firsts(&self, table: Id, room: &Room, given: &Given) -> Result<u64, Stop> {
        let count = parts::firsts(&self.program, table).expect("its rows follow each other");
        self.count(&parts::sizes(&self.program, table)[..count], room, given)
    }
    /// The bytes of what a run reads and that the hardware does not make.
    fn read_first(&self, table: &Table, room: &Room, given: &Given) -> Result<Vec<u8>, Stop> {
        let Table::Starts(id) = table else { unreachable!("only the starts of rows are calculated here") };
        let count = parts::firsts(&self.program, *id).expect("its rows follow each other");
        let sizes = parts::sizes(&self.program, *id)[..count].iter().map(|&x| self.extent(x, room, given)).collect::<Result<Vec<u64>, Stop>>()?;
        Ok(self.rows(*id, room).starts(&sizes).into_iter().flat_map(|x| (x as f64).to_le_bytes()).collect())
    }
    fn count(&self, all: &[Extent], room: &Room, given: &Given) -> Result<u64, Stop> {
        all.iter().try_fold(1u64, |count, &x| Ok(count.saturating_mul(self.extent(x, room, given)?)))
    }

    /// The layers of a model often have the same codes, and a driver takes long to prepare one.
    fn rank_of(&mut self, code: &Code) -> usize {
        self.is_always_large |= code.has_large_naturals();
        if let Some(rank) = self.ranks.get(code) {
            return *rank;
        }
        let code = Arc::new(code.clone());
        self.codes.push(Some((Source::Code(code.clone()), [None; 2])));
        self.ranks.insert(code, self.codes.len() - 1);
        self.codes.len() - 1
    }
    /// Two places can have the same kernel with the same settings, and the same code after it.
    fn rank_of_kernel(&mut self, rank: usize, setting: u32, next: Option<Arc<Code>>) -> usize {
        self.is_always_large |= next.as_ref().is_some_and(|x| x.has_large_naturals());
        *self.ranks_of_kernels.entry((self.used[rank].kernel.content.clone(), setting, next.clone())).or_insert_with(|| {
            self.codes.push(Some((Source::Kernel { rank, setting, next }, [None; 2])));
            self.codes.len() - 1
        })
    }
    /// Frees the codes that no plan uses. A search tries many more of them than the plan that it takes.
    fn forget_codes(&mut self) {
        let mut used = HashSet::new();
        self.plans.values().for_each(|x| codes_of(&x.work.all, &mut used));
        self.ranks.retain(|_, rank| used.contains(rank));
        self.ranks_of_kernels.retain(|_, rank| used.contains(rank));
        for (_, code) in self.codes.iter_mut().enumerate().filter(|x| !used.contains(&x.0)) {
            let ready = code.take().map(|x| x.1).unwrap_or_default();
            ready.into_iter().flatten().for_each(|x| self.backend.free_prepared(x));
        }
    }
    fn prepared(&mut self, rank: usize, is_large: bool) -> Result<Prepared, Stop> {
        let (source, ready) = self.codes[rank].as_mut().expect("a code stays while a plan uses it");
        let is_large = is_large && !matches!(source, Source::Kernel { next: None, .. });
        if let Some(prepared) = ready[is_large as usize] {
            return Ok(prepared);
        }
        let prepared = match source {
            Source::Code(code) => {
                self.backend.prepare(&Code { is_large, ..Code::clone(code) })?
            }
            Source::Kernel { rank, setting, next } => {
                let next = next.as_ref().map(|x| Code { is_large, ..Code::clone(x) });
                let kernel = &self.used[*rank].kernel;
                let (of, k) = (&kernel.known.of, *setting as usize - 1);
                let settings: Vec<u32> = kernel.settings[k].values().map(|x| *x as u32).collect();
                self.backend.prepare_kernel(&backend::Kernel {
                    name: &of.kernel,
                    code: if next.is_some() { kernel.joined.as_ref().expect("only a kernel that can be joined is") } else { &kernel.code },
                    settings: &settings,
                    tables: of.order.len(),
                    sizes: of.sizes.len(),
                    threads: kernel.how.threads,
                    shared: kernel.shared[k],
                    together: kernel.how.together,
                    next: next.as_ref(),
                })?
            }
        };
        Ok(*ready[is_large as usize].insert(prepared))
    }
    fn ready(&mut self, all: &[Item]) -> List {
        let mut work = vec![];
        for item in all {
            work.push(match item {
                Item::Part(part) => {
                    let known = self.cuts.get(&item.address()).cloned();
                    let (code, held) = known.unwrap_or_else(|| {
                        let whole = match &part.does {
                            Does::Code(code) => code,
                            Does::Kernel { rank, setting, next } => return (self.rank_of_kernel(*rank, *setting, next.as_ref().map(|x| x.code.clone())), vec![]),
                        };
                        let cut = cut(whole, part.tables.len(), part.sizes.len());
                        let (code, held) = cut.as_ref().map_or((whole, &[][..]), |x| (&x.code, &x.held));
                        let found = (self.rank_of(code), held.to_vec());
                        self.cuts.insert(item.address(), found.clone());
                        found
                    });
                    Work::Part(Ready { code, held, part: part.clone(), pace: FIRST, last: None })
                }
                Item::Steps(x) => Work::Steps { along: x.along, count: x.count, starts: self.ready(&x.starts), nexts: self.ready(&x.nexts) },
            });
        }
        let mut are_held = HashMap::new();
        holding(&work, &mut are_held);
        let groups = groups(all, &|part| are_held[&(part as *const Part)]);
        List { all: work, groups }
    }
    /// Has every code of a plan ready, so that a run does not find in the middle that the driver refuses one.
    fn prepare(&mut self, work: &[Work]) -> Result<(), Stop> {
        for work in work {
            match work {
                Work::Part(ready) => {
                    self.prepared(ready.code, self.is_always_large)?;
                }
                Work::Steps { starts, nexts, .. } => {
                    self.prepare(&starts.all)?;
                    self.prepare(&nexts.all)?;
                }
            }
        }
        Ok(())
    }

    /// The items of a plan, the tables that they make, and the values that can have one.
    fn write(&mut self, wanted: &[Made], ways: &[(Choice, u32)]) -> Result<(Vec<Item>, HashMap<Made, bool>, Ways), Stop> {
        // When two kernels could make the same table, the first one that is used does.
        let mut kernels: HashMap<&Made, (usize, u32)> = HashMap::new();
        for (choice, way) in ways {
            if let Choice::Kernel(rank) = choice
                && *way > 0
            {
                let first = kernels.entry(&self.placed[*rank].gives).or_insert((*rank, *way));
                *first = (*rank, *way).min(*first);
            }
        }
        let ways: HashMap<Choice, u32> = ways.iter().copied().collect();
        // A kernel writes a table, so its value has one.
        let made_by: HashSet<Id> = kernels.keys().filter_map(|x| value_of(x)).collect();
        let is_stored = |id, counts| made_by.contains(&id) || ways.get(&Choice::Table(id)).map_or_else(|| first_choice(id, counts), |x| *x > 0);
        let kernels = Kernels { all: &self.placed, of: &|made| kernels.get(made).copied() };
        let Parts { mut items, mut made, choices, .. } = Parts::new(&self.program, wanted, &is_stored, kernels, &mut self.written)?;
        let is_joined = |rank: usize| self.used[rank].kernel.joined.is_some() && ways.get(&Choice::Joined(rank)).is_some_and(|x| *x > 0);
        for table in after::join(&self.program, &mut items, wanted, &is_joined, &mut self.written.joined) {
            made.remove(&table);
        }
        if self.is_alone && is_joined(0) {
            for item in &mut items {
                if let Item::Part(part) = item
                    && let Some(open) = after::only_written(&self.program, part)
                {
                    *item = Item::Part(Arc::new(open));
                }
            }
        }
        let there: HashSet<Made> = made.keys().map(Made::in_any_order).collect();
        let kernels = self.placed.iter().enumerate().filter(|x| there.contains(&x.1.gives) || value_of(&x.1.gives).is_some_and(|x| choices.contains_key(&x)));
        let kernels: Vec<usize> = kernels.map(|x| x.0).collect();
        let joined = kernels.iter().filter(|x| self.used[**x].kernel.joined.is_some()).map(|x| (Choice::Joined(*x), 0));
        let kernels: Ways = kernels.iter().map(|x| (Choice::Kernel(*x), 0)).chain(joined).collect();
        // The tables that the program wrote leave only when there is no room. Without several of them, a value is calculated
        // again for each number of each one, and measures of one at a time do not show it.
        let choices = choices.into_iter().filter(|x| !x.1.is_written);
        Ok((items, made, choices.map(|(id, counts)| (Choice::Table(id), first_choice(id, counts) as u32)).chain(kernels).collect()))
    }

    /// The sizes that these items use, and the tables whose numbers say some of them.
    fn sizes_of<'a>(&self, items: &[Item], made: impl Iterator<Item = &'a Made>) -> (Vec<Extent>, Vec<Made>) {
        let mut all: Vec<Extent> = made.flat_map(|made| parts::directions(&self.program, made)).collect();
        extents(items, &mut all);
        // A step is never more than how many there are, which is there too.
        let sizes = all.iter().copied().filter(|x| !matches!(x, Extent::Step(_) | Extent::Rank(_) | Extent::Most)).collect::<HashSet<_>>().into_iter().collect();
        let mut asked: Vec<Made> = vec![];
        while let Some(extent) = all.pop() {
            let more = match extent {
                Extent::Of(id) if !parts::is_given(&self.program, id) => vec![Made::Whole(id)],
                Extent::Largest(id) => vec![largest(id)],
                Extent::Kept(id, _) => {
                    all.extend(start_of(&self.program, id));
                    vec![]
                }
                Extent::Grown(id, _) | Extent::Rows(id) | Extent::Halvings(id) if let Step::Replace { table, places, .. } = self.program.step(id) => {
                    all.extend(parts::sizes(&self.program, *table));
                    places.iter().map(|&x| Made::Whole(x)).collect()
                }
                _ => vec![],
            };
            for made in more {
                if !asked.contains(&made) {
                    asked.push(made);
                }
            }
        }
        (sizes, asked)
    }

    fn plan(&mut self, wanted: &[Made], ways: &[(Choice, u32)]) -> Result<Plan, Stop> {
        let (items, made, choices) = self.write(wanted, ways)?;
        let (extents, asked) = self.sizes_of(&items, made.keys());
        let work = self.ready(&items);
        let lives = [&work.groups, &one_by_one(items.len())].map(|groups| {
            let mut lives = HashMap::new();
            for (k, group) in groups.iter().enumerate() {
                group.iter().for_each(|&rank| used(&items[rank], &mut |table| lives.entry(table.clone()).or_insert((k, k)).1 = k));
            }
            lives
        });
        Ok(Plan { choices, work, items, made, asked, extents, lives, is_apart: false, places: Default::default(), accepted: None })
    }

    /// Calculates one run, and gives the bytes of what is wanted. A run that fails leaves what is kept as it was.
    pub fn run(&mut self, given: &Given, wanted: &[Id]) -> Result<Vec<Vec<u8>>, Stop> {
        let p = &self.program;
        for id in p.ids() {
            match p.step(id) {
                Step::AtMost(most) => match given.sizes.get(&id) {
                    None => return Err(Stop::NotGiven(id)),
                    Some(size) if size > most => return Err(Stop::TooLarge(id)),
                    _ => {}
                },
                Step::Given { .. } if !given.tables.contains_key(&id) => return Err(Stop::NotGiven(id)),
                _ => {}
            }
        }
        self.cut_long_codes()?;
        let p = &self.program;
        // What the next run needs is calculated too.
        let kept: Vec<(Id, Id)> = p.ids().filter(|&id| matches!(p.step(id), Step::Before { .. }) && p.is_along_runs(id)).map(|id| (id, parts::next(p, id))).collect();
        // It comes first, so that what it is calculated from can leave before the end of the program.
        let all: Vec<Made> = kept.iter().map(|x| x.1).chain(wanted.iter().copied()).map(Made::Whole).collect();
        let known = self.known_smallest(given, &all);
        let found = known.map_or_else(|| self.fastest(given, &all), Ok).and_then(|ways| {
            let mut found = self.run_so(given, &all, ways, &kept);
            // There can be less room than when the ways were chosen, or they were not chosen for a run this large.
            if found == Err(Stop::NoRoom) {
                match self.tried(&all, |x| x.smallest(given, &all)) {
                    // Whatever the search met, a plan with fewer tables can still serve (ADR 0064).
                    Err(Stop::NotYet(_)) => {}
                    ways => found = self.run_so(given, &all, ways?, &kept),
                }
            }
            if found == Err(Stop::NoRoom)
                && let Some(ways) = self.tried(&all, |x| x.leaner(given, &all))?
            {
                found = self.run_so(given, &all, ways, &kept);
            }
            found
        });
        // The addresses in `cuts` are those of what is written.
        if !self.cuts.is_empty() {
            self.forget_codes();
        }
        self.written.forget();
        self.cuts.clear();
        let mut found = found?;
        self.runs += 1;
        Ok(found.split_off(kept.len()))
    }

    /// Runs these ways. A kernel that does not serve for the sizes of this run has its other settings, or is not used.
    fn run_so(&mut self, given: &Given, all: &[Made], mut ways: Ways, kept: &[(Id, Id)]) -> Result<Vec<Vec<u8>>, Stop> {
        let mut off = self.wary.clone();
        let without = |ways: &mut Ways, off: &HashSet<usize>| ways.iter_mut().filter(|x| matches!(x.0, Choice::Kernel(rank) if off.contains(&rank))).for_each(|x| x.1 = 0);
        without(&mut ways, &off);
        loop {
            match self.run_all(given, all, &ways, kept, true) {
                Err(Stop::Unfit(rank)) => {
                    let other = self.other_settings(rank, given)?;
                    let way = ways.iter_mut().find(|x| x.0 == Choice::Kernel(rank)).expect("only a way uses a kernel");
                    way.1 = if way.1 == other { 0 } else { other };
                }
                Err(Stop::Faulty) => {
                    let items = self.write(all, &ways)?.0;
                    off.extend(readers_of_faults(&items));
                    without(&mut ways, &off);
                }
                found => {
                    // After a mistake of the person, the next run can be right with these kernels.
                    if found.is_ok() {
                        self.wary = off;
                    }
                    return found;
                }
            }
            self.restarts += 1;
        }
    }

    /// Calculates these tables. When `is_strict` is not, a number that could not be calculated is not one of the results,
    /// because perhaps nobody reads it.
    fn run_all(&mut self, given: &Given, all: &[Made], ways: &[(Choice, u32)], kept: &[(Id, Id)], is_strict: bool) -> Result<Vec<Vec<u8>>, Stop> {
        let key = (all.to_vec(), ways.to_vec());
        let mut plan = match self.plans.remove(&key) {
            Some(plan) => plan,
            None => {
                let plan = self.plan(all, ways)?;
                self.prepare(&plan.work.all)?;
                plan
            }
        };
        let before = self.is_always_large;
        let found = loop {
            let mut room = Room::default();
            let found = self.run_in(&mut plan, &mut room, given, all, kept, is_strict);
            for memory in room.all {
                self.backend.free_memory(memory);
            }
            match &found {
                // Only the hardware met a number of steps that 32 bits cannot hold. Nothing was kept, so the run starts again.
                Err(Stop::Outside(x)) if !room.is_large && x.size == u32::MAX as u64 && x.place >= x.size as f64 => self.is_always_large = true,
                _ => break found,
            }
        };
        self.is_always_large = before;
        self.plans.insert(key, plan);
        found
    }

    /// Has the hardware calculate what says how large the tables are. It changes nothing of what is kept.
    fn ask(&mut self, all: &[Made], room: &mut Room, given: &Given) -> Result<(), Stop> {
        for asked in all {
            if room.largest.contains_key(asked) {
                continue;
            }
            // Everybody reads the places that make a table grow, and a size without index.
            let is_whole = matches!(asked, Made::Whole(_));
            let (&Made::Whole(id) | &Made::Once { value: id, .. } | &Made::Steps { before: id, .. }) = asked;
            let is_table = !self.program.known(id).sizes.is_empty();
            let found = self.run_all(given, std::slice::from_ref(asked), &[], &[], is_whole && is_table)?;
            let numbers = self.numbers(id, &found[0]);
            if is_whole
                && is_table
                && let Some(&place) = numbers.iter().find(|x| **x < 0.0)
            {
                return Err(Stop::Outside(Outside { step: id.0, place, size: 0 }));
            }
            let largest = numbers.iter().copied().filter(|x| !x.is_nan()).reduce(f64::max);
            if is_whole && is_table {
                room.places.insert(id, numbers);
            }
            room.largest.insert(asked.clone(), largest);
        }
        Ok(())
    }

    /// How many numbers a table has, and its bytes.
    fn size_of(&self, table: &Table, room: &Room, given: &Given) -> Result<(u64, u64), Stop> {
        let count = match table {
            Table::Numbers(id) => self.count(&parts::sizes(&self.program, *id), room, given)?,
            Table::Kept(id) => self.kept.get(id).map_or(0, |x| x.count),
            Table::Starts(id) => self.firsts(*id, room, given)?.saturating_add(1),
            Table::Made(made) | Table::Faults(made, _) => {
                let count = self.count(&parts::directions(&self.program, made), room, given)?;
                match made {
                    Made::Steps { before, .. } => {
                        let steps = self.extent(parts::room(&self.program, parts::limit(&self.program, parts::index(&self.program, *before))), room, given)?;
                        count.saturating_mul(steps.saturating_add(1))
                    }
                    _ => count,
                }
            }
        };
        Ok((count, bytes(count, parts::store_of(&self.program, table).bits())))
    }

    /// The memory that this plan needs, found before anything runs (ADR 0054).
    ///
    /// Parts that run together need all their tables at once. When there is no room for that, they run one by one.
    fn needed(&self, plan: &mut Plan, room: &mut Room, given: &Given, all: &[Made]) -> Result<Needed, Stop> {
        plan.is_apart = false;
        let needed = self.needed_so(plan, room, given, all)?;
        let constants = needed.constants.iter().map(|x| self.constants.bytes(x)).max().unwrap_or(0);
        if needed.all.saturating_add(constants) <= self.available() {
            return Ok(needed);
        }
        plan.is_apart = true;
        self.needed_so(plan, room, given, all)
    }
    fn needed_so(&self, plan: &mut Plan, room: &mut Room, given: &Given, all: &[Made]) -> Result<Needed, Stop> {
        let largest = self.backend.largest_memory() / 8 * 8;
        room.is_large = self.is_always_large;
        for &extent in &plan.extents {
            room.is_large |= self.extent(extent, room, given)? > u32::MAX as u64;
        }
        for table in plan.lives[0].keys().filter(|x| !matches!(x, Table::Faults(..))) {
            room.is_large |= self.size_of(table, room, given)?.0 > u32::MAX as u64;
        }
        let mut needed = vec![];
        for (made, &can_fail) in &plan.made {
            let table = Table::Made(made.clone());
            let (count, size) = self.size_of(&table, room, given)?;
            room.is_large |= count > u32::MAX as u64;
            needed.push((size, table));
            if can_fail {
                needed.extend([0, 1, 2].map(|k| (bytes(count, 64), Table::Faults(made.clone(), k))));
            }
        }
        let held = self.held(&plan.work.all, room, given)?;
        let mut numbers = given.tables.iter().map(|(&id, x)| Ok((Table::Numbers(id), self.room_for(id, x, room, given)?))).collect::<Result<Vec<_>, Stop>>()?;
        for table in plan.lives[0].keys().filter(|x| matches!(x, Table::Starts(_))) {
            numbers.push((table.clone(), self.size_of(table, room, given)?.1));
        }
        let mut constants = vec![];
        read_by(&plan.work, plan.is_apart, &self.constants, &mut constants);
        let is_own = |table: &Table| matches!(table, Table::Made(made) | Table::Faults(made, _) if all.contains(made));
        let (own, others): (Vec<_>, Vec<_>) = needed.into_iter().partition(|x| is_own(&x.1));
        let lives: Vec<Life> = others.iter().map(|(bytes, table)| plan.lives[plan.is_apart as usize].get(table).map_or(Life { bytes: *bytes, first: 0, last: 0 }, |&(first, last)| Life { bytes: *bytes, first, last })).collect();
        if plan.places.0 != lives {
            let (mut found, end) = places(&lives, largest);
            if self.is_wrong {
                found.fill(0);
            }
            plan.places = (lives, found, end);
        }
        let shared: Vec<u64> = (0..plan.places.2.div_ceil(largest)).map(|k| largest.min(plan.places.2 - k * largest)).collect();
        let all = own.iter().map(|x| x.0).chain(shared.iter().copied()).chain(numbers.iter().map(|x| x.1)).chain([held]).fold(0, u64::saturating_add);
        Ok(Needed { own, others: others.into_iter().map(|x| x.1).collect(), shared, largest, numbers, held, constants, all })
    }

    /// Whether the check accepts this plan. The memories of the run do not overlap, so only the places in those that are
    /// shared can change the answer.
    fn is_accepted(&self, plan: &mut Plan, needed: &Needed, room: &Room, given: &Given, all: &[Made]) -> Result<bool, Stop> {
        if let Some((places, is_apart, is_accepted)) = &plan.accepted
            && *places == plan.places.1
            && *is_apart == plan.is_apart
        {
            return Ok(*is_accepted);
        }
        let is_accepted = self.accepts(plan, needed, room, given, all)?;
        plan.accepted = Some((plan.places.1.clone(), plan.is_apart, is_accepted));
        Ok(is_accepted)
    }
    fn accepts(&self, plan: &Plan, needed: &Needed, room: &Room, given: &Given, all: &[Made]) -> Result<bool, Stop> {
        // The first memories are the shared ones, then there is that of what threads hold.
        let held = needed.shared.len();
        let mut at: HashMap<&Table, (usize, u64, u64)> = HashMap::new();
        for ((table, place), life) in needed.others.iter().zip(&plan.places.1).zip(&plan.places.0) {
            let start = place % needed.largest;
            at.insert(table, ((place / needed.largest) as usize, start, start + life.bytes));
        }
        for (k, table) in needed.own.iter().map(|x| &x.1).chain(plan.lives[0].keys().filter(|x| matches!(x, Table::Numbers(_) | Table::Kept(_) | Table::Starts(_)))).enumerate() {
            at.insert(table, (held + 1 + k, 0, self.size_of(table, room, given)?.1));
        }
        let mut threads: HashMap<*const Part, bool> = HashMap::new();
        holding(&plan.work.all, &mut threads);
        let places = |table: &Table| at[table];
        let of_threads = |part: &Part| threads[&(part as *const Part)].then_some(check::Table { name: 0, memory: held, start: 0, end: needed.held });
        let mut moments = Moments::new(&places, &of_threads);
        moments.is_together = !plan.is_apart;
        moments.tell(&plan.items);
        let results: Vec<Table> = all.iter().flat_map(|made| [Table::Made(made.clone())].into_iter().chain((0..3).filter(|_| plan.made[made]).map(|k| Table::Faults(made.clone(), k)))).collect();
        moments.end(&results);
        Ok(accepts(&moments.all, &moments.given, &moments.claims()))
    }

    fn run_in(&mut self, plan: &mut Plan, room: &mut Room, given: &Given, all: &[Made], kept: &[(Id, Id)], is_strict: bool) -> Result<Vec<Vec<u8>>, Stop> {
        self.ask(&plan.asked, room, given)?;
        if let Some(rank) = self.unfit(plan, room, given)? {
            return Err(Stop::Unfit(rank));
        }
        // A table that is wanted needs its sizes.
        for made in all.iter().filter(|_| is_strict) {
            for extent in parts::directions(&self.program, made) {
                if let Extent::Of(id) = extent
                    && room.largest.get(&Made::Whole(id)) == Some(&None)
                {
                    self.run_all(given, &[Made::Whole(id)], &[], &[], true)?;
                    return Err(Stop::Outside(Outside { step: id.0, place: f64::NAN, size: 0 }));
                }
            }
        }
        let mut needed = self.needed(plan, room, given, all)?;
        if !self.is_accepted(plan, &needed, room, given, all)? {
            self.refused += 1;
            // Without shared memory, no part can write over what another one needs.
            let apart = plan.places.0.iter().map(|x| x.bytes).zip(needed.others.drain(..));
            needed.own.extend(apart);
            needed.all = needed.own.iter().map(|x| x.0).chain(needed.numbers.iter().map(|x| x.1)).chain([needed.held]).fold(0, u64::saturating_add);
            needed.shared.clear();
            // Nor can one of them be wrong because it runs beside another one.
            plan.is_apart = true;
            if !self.accepts(plan, &needed, room, given, all)? {
                return Err(Stop::WrongPlan);
            }
        }
        let Needed { own, others, shared, largest, numbers, held, constants, all: bytes } = needed;
        self.constants.make_room(&mut *self.backend, bytes, &constants)?;
        for (bytes, table) in own {
            let memory = self.with_room(bytes, |on| on.new_memory(bytes))?;
            room.all.push(memory);
            room.tables.insert(table, (memory, 0));
        }
        let mut memories = vec![];
        for bytes in shared {
            memories.push(self.with_room(bytes, |on| on.new_memory(bytes))?);
            room.all.extend(memories.last());
        }
        for (table, place) in others.into_iter().zip(&plan.places.1) {
            room.tables.insert(table, (memories[(place / largest) as usize], place % largest));
        }
        if held > 0 {
            let memory = self.with_room(held, |on| on.new_memory(held))?;
            room.all.push(memory);
            room.held = Some(memory);
        }
        for (table, bytes) in numbers {
            let memory = if let Table::Numbers(id) = table {
                self.with_room(bytes, |on| sent(on, &given.tables[&id], bytes))?
            } else {
                let starts = self.read_first(&table, room, given)?;
                self.with_room(bytes, |on| sent(on, &starts, bytes))?
            };
            room.all.push(memory);
            room.tables.insert(table, (memory, 0));
        }

        self.work(&mut plan.work, plan.is_apart, room, given)?;

        let mut results = vec![];
        for made in all {
            let count = self.count(&parts::directions(&self.program, made), room, given)?;
            let table = Table::Made(made.clone());
            let bits = parts::store_of(&self.program, &table).bits();
            let mut bytes = vec![0; if results.len() < kept.len() { 0 } else { (count * bits).div_ceil(8) as usize }];
            if plan.made[made] {
                if is_strict {
                    self.look_in(made, room, given)?;
                } else {
                    let mut faults = vec![0; count as usize * 8];
                    self.backend.read(room.tables[&Table::Faults(made.clone(), 0)].0, 0, &mut faults)?;
                    self.backend.read(room.tables[&table].0, 0, &mut bytes)?;
                    // Only whole numbers are asked in this way, so each one has whole bytes.
                    let size = bits as usize / 8;
                    results.push(bytes.chunks(size).zip(faults.chunks(8)).filter(|(_, fault)| fault.iter().all(|&x| x == 0)).flat_map(|x| x.0).copied().collect());
                    continue;
                }
            }
            // What is kept stays on the hardware.
            if results.len() < kept.len() {
                results.push(vec![]);
                continue;
            }
            self.backend.read(room.tables[&table].0, 0, &mut bytes)?;
            results.push(bytes);
        }
        if !kept.is_empty() {
            self.keep(room, given, kept)?;
        }
        Ok(results)
    }

    fn work(&mut self, list: &mut List, is_apart: bool, room: &mut Room, given: &Given) -> Result<(), Stop> {
        let List { all, groups } = list;
        let apart = is_apart.then(|| one_by_one(all.len()));
        for group in apart.as_ref().unwrap_or(groups) {
            if group.len() > 1 {
                self.run_group(all, group, room, given)?;
                continue;
            }
            match &mut all[group[0]] {
                Work::Part(ready) => {
                    self.launch(ready, room, given)?;
                }
                Work::Steps { along, count, starts, nexts } => {
                    self.work(starts, is_apart, room, given)?;
                    for step in 1..=self.extent(*count, room, given)? {
                        room.steps.insert(*along, step);
                        self.work(nexts, is_apart, room, given)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The whole numbers of a result.
    fn numbers(&self, id: Id, bytes: &[u8]) -> Vec<f64> {
        match parts::store(&self.program, id) {
            Store::Wide => bytes.chunks_exact(8).map(|x| f64::from_le_bytes(std::array::from_fn(|i| x[i]))).collect(),
            _ => bytes.chunks_exact(4).map(|x| u32::from_le_bytes(std::array::from_fn(|i| x[i])) as f64).collect(),
        }
    }

    /// Keeps what the next run needs, in place of what this one read.
    fn keep(&mut self, room: &mut Room, given: &Given, kept: &[(Id, Id)]) -> Result<(), Stop> {
        let mut new = HashMap::new();
        for &(id, next) in kept {
            let sizes = parts::sizes(&self.program, next).into_iter().map(|x| self.extent(x, room, given)).collect::<Result<Vec<u64>, Stop>>()?;
            let table = Table::Made(Made::Whole(next));
            let rows = parts::firsts(&self.program, next).map(|_| self.rows(parts::written(&self.program, next), room));
            new.insert(id, Kept { memory: room.tables[&table].0, sizes, count: self.size_of(&table, room, given)?.0, rows });
        }
        // Two recursions can keep the same table.
        let held: HashSet<Memory> = new.values().map(|x| x.memory).collect();
        room.all.retain(|x| !held.contains(x));
        let old: HashSet<Memory> = std::mem::replace(&mut self.kept, new).into_values().map(|x| x.memory).collect();
        room.all.extend(old);
        Ok(())
    }

    /// Runs parts that do not need each other. Those that are short enough together are sent at once, by what they took in
    /// the last run. The others, and those that never ran, go alone.
    fn run_group(&mut self, all: &mut [Work], group: &[usize], room: &Room, given: &Given) -> Result<(), Stop> {
        let most = self.longest.as_secs_f64() / 2.0;
        // The parts to send at once, with their threads and their seconds.
        let mut next: Vec<(usize, u64, f64)> = vec![];
        for (k, &rank) in group.iter().enumerate() {
            let Work::Part(ready) = &mut all[rank] else { unreachable!("a recursion is alone") };
            let (count, groups) = self.size_of_work(&ready.part, room, given)?;
            let is_one = groups.map_or(count <= u32::MAX as u64, |x| x.iter().zip(self.backend.most_groups()).all(|(x, most)| *x <= most));
            let expected = ready.last.filter(|x| x.0 > 0 && is_one).map(|(threads, time)| time * count as f64 / threads as f64);
            match expected {
                Some(time) if time < most => {
                    if next.iter().map(|x| x.2).sum::<f64>() + time >= most {
                        self.at_once(all, &std::mem::take(&mut next), room, given)?;
                    }
                    next.push((rank, count, time));
                }
                _ => drop(self.launch(ready, room, given)?),
            }
            if k + 1 == group.len() {
                self.at_once(all, &std::mem::take(&mut next), room, given)?;
            }
        }
        Ok(())
    }
    fn at_once(&mut self, all: &mut [Work], parts: &[(usize, u64, f64)], room: &Room, given: &Given) -> Result<(), Stop> {
        let ready = |all: &[Work], rank: usize| if let Work::Part(ready) = &all[rank] { (ready.part.clone(), ready.code) } else { unreachable!("a recursion is alone") };
        if let [(rank, ..)] = parts {
            let Work::Part(ready) = &mut all[*rank] else { unreachable!("a recursion is alone") };
            return self.launch(ready, room, given).map(drop);
        }
        if parts.is_empty() {
            return Ok(());
        }
        let constants: Vec<Id> = parts.iter().flat_map(|x| constants_of(&ready(all, x.0).0, &self.constants)).collect();
        self.constants.bring(&mut *self.backend, &constants)?;
        for (rank, ..) in parts {
            self.look_at(&ready(all, *rank).0, room, given)?;
        }
        let mut launches = vec![];
        for &(rank, count, _) in parts {
            let (part, code) = ready(all, rank);
            let mut launch = self.launched(&part, code, room, given)?;
            launch.threads = match self.size_of_work(&part, room, given)?.1 {
                Some(count) => Threads::Groups { first: [0; 3], count },
                None => Threads::Each { first: 0, end: count },
            };
            launches.push(launch);
        }
        self.side_by_side += 1;
        let (time, _) = self.sent(launches)?;
        let expected: f64 = parts.iter().map(|x| x.2).sum();
        for &(rank, count, part) in parts {
            let Work::Part(ready) = &mut all[rank] else { unreachable!("a recursion is alone") };
            // The hardware gives one time for all, so each one takes its share.
            let share = if expected > 0.0 { part / expected } else { 1.0 / parts.len() as f64 };
            ready.last = Some((count, time.as_secs_f64() * share));
        }
        Ok(())
    }

    /// A launch of this part, when the numbers that never change are there. Its threads are said later.
    fn launched(&mut self, part: &Part, code: usize, room: &Room, given: &Given) -> Result<Launch, Stop> {
        // The first tables and sizes are for the code. After those of a kernel are the tables of faults, which are for `look_at`,
        // and the sizes that only say whether it serves. Then come those of what follows it.
        let (tables, sizes, next) = match &part.does {
            Does::Code(_) => (part.tables.len(), part.sizes.len(), None),
            Does::Kernel { rank, next, .. } => {
                let of = &self.used[*rank].kernel.known.of;
                (of.order.len() - next.is_some() as usize, of.sizes.len(), next.as_ref())
            }
        };
        let numbers = |all: &[Extent]| all.iter().map(|&x| self.extent(x, room, given)).collect::<Result<Vec<u64>, Stop>>();
        let sizes = numbers(&part.sizes[..sizes])?;
        let more = next.map(|x| numbers(&part.sizes[x.sizes..])).transpose()?;
        let code = self.prepared(code, room.is_large)?;
        let any = room.all.first().copied();
        let memory = |table: &Table| match table {
            Table::Numbers(id) => self.constants.at(*id).map(|x| (x, 0)).or(room.tables.get(table).copied()),
            // Nothing is read there before a run kept something, but the hardware wants an address.
            Table::Kept(id) => self.kept.get(id).map(|x| x.memory).or(any).map(|x| (x, 0)),
            _ => room.tables.get(table).copied(),
        };
        let places = |all: &[Table]| all.iter().map(|x| memory(x).expect("each table has its room")).collect();
        let next = next.zip(more).map(|(x, sizes)| After { place: x.place, tables: places(&part.tables[x.tables..]), sizes });
        Ok(Launch { code, tables: places(&part.tables[..tables]), sizes, threads: Threads::Each { first: 0, end: 0 }, next })
    }

    /// Looks for a fault in what a kernel reads, because what it gives after a fault is wrong. Nothing is there yet when a part is
    /// only measured.
    fn look_at(&mut self, part: &Part, room: &Room, given: &Given) -> Result<(), Stop> {
        if self.trial.is_some() {
            return Ok(());
        }
        for table in part.of_kernel() {
            if let Table::Faults(made, 0) = table {
                self.look_in(made, room, given).map_err(|x| if let Stop::Outside(_) = x { Stop::Faulty } else { x })?;
            }
        }
        Ok(())
    }
    /// Looks for a fault in this table.
    fn look_in(&mut self, made: &Made, room: &Room, given: &Given) -> Result<(), Stop> {
        let tables = [0, 1, 2].map(|k| room.tables[&Table::Faults(made.clone(), k)]);
        let count = self.size_of(&Table::Faults(made.clone(), 0), room, given)?.0;
        let look = self.rank_of(&look());
        let look = self.prepared(look, room.is_large)?;
        let look = Launch { code: look, tables: tables.to_vec(), sizes: vec![], threads: Threads::Each { first: 0, end: 0 }, next: None };
        self.in_pieces(look, (count, None), &mut { FIRST }).map(drop)
    }

    /// How many threads of a code there are, or how many groups of a kernel and how many in each direction.
    fn size_of_work(&self, part: &Part, room: &Room, given: &Given) -> Result<(u64, Option<[u32; 3]>), Stop> {
        let Does::Kernel { rank, setting, .. } = part.does else { return Ok((self.count(&part.threads, room, given)?, None)) };
        let groups = self.values_of(rank, setting, room, given)?.ok_or(Stop::Unfit(rank))?.groups;
        Ok((groups.iter().fold(1, |all, x| all.saturating_mul(*x as u64)), Some(groups)))
    }

    /// Runs a part, and says how long the hardware took.
    fn launch(&mut self, ready: &mut Ready, room: &Room, given: &Given) -> Result<Duration, Stop> {
        let (count, groups) = self.size_of_work(&ready.part, room, given)?;
        self.look_at(&ready.part.clone(), room, given)?;
        self.constants.bring(&mut *self.backend, &constants_of(&ready.part, &self.constants))?;
        let mut launch = self.launched(&ready.part, ready.code, room, given)?;
        if ready.held.is_empty() {
            let time = self.in_pieces(launch, (count, groups), &mut ready.pace)?;
            ready.last = Some((count, time.as_secs_f64()));
            return Ok(time);
        }
        let mut place = 0;
        for &of in &ready.held {
            launch.tables.push((room.held.expect("there is room for what the threads hold"), place));
            place += bytes(count, bits(of, room.is_large));
        }
        self.in_steps(launch, count, &mut ready.pace)
    }

    /// The most bytes that the threads of one of these parts hold between two launches.
    fn held(&self, all: &[Work], room: &Room, given: &Given) -> Result<u64, Stop> {
        let mut most = 0;
        for work in all {
            most = most.max(match work {
                Work::Part(ready) if ready.held.is_empty() => 0,
                Work::Part(ready) => {
                    let count = self.count(&ready.part.threads, room, given)?;
                    ready.held.iter().map(|&of| bytes(count, bits(of, room.is_large))).sum()
                }
                Work::Steps { starts, nexts, .. } => self.held(&starts.all, room, given)?.max(self.held(&nexts.all, room, given)?),
            });
        }
        Ok(most)
    }

    /// Runs one launch, and says how long it took and whether its threads are done.
    fn once(&mut self, launch: Launch) -> Result<(Duration, bool), Stop> {
        self.sent(vec![launch])
    }
    fn sent(&mut self, launches: Vec<Launch>) -> Result<(Duration, bool), Stop> {
        self.joined += launches.iter().filter(|x| x.next.is_some()).count();
        let done = self.backend.run(&[launches])?;
        match done.outside {
            // The numbers of a trial are not those of the person.
            Some(outside) if self.trial.is_none() => Err(Stop::Outside(outside)),
            _ => Ok((done.times.iter().sum(), done.is_finished)),
        }
    }

    /// Sends pieces that grow until each one takes between a quarter and a half of the longest time. Gives the time of all.
    /// A trial stops at the first piece of that length, and calculates the time from it.
    fn in_pieces(&mut self, launch: Launch, (count, groups): (u64, Option<[u32; 3]>), pace: &mut Pace) -> Result<Duration, Stop> {
        let (mut first, mut all) = (0, Duration::ZERO);
        while first < count {
            let (threads, end) = match groups {
                Some(groups) => {
                    let (from, many) = next_groups(groups, first, pace.threads as u64, self.backend.most_groups());
                    (Threads::Groups { first: from, count: many }, first + many.iter().map(|x| *x as u64).product::<u64>())
                }
                None => {
                    let end = first.saturating_add(pace.threads as u64).min(count);
                    (Threads::Each { first, end }, end)
                }
            };
            let (time, _) = self.once(Launch { threads, ..launch.clone() })?;
            all += time;
            if self.trial.is_some() && end < count && time >= self.longest / 4 {
                return Ok(time.mul_f64(count as f64 / (end - first) as f64));
            }
            if time > self.longest / 2 {
                pace.threads = (pace.threads / 2).max(1);
            } else if time < self.longest / 4 && (groups.is_some() || end - first == pace.threads as u64) {
                pace.threads = pace.threads.saturating_mul(2);
            }
            first = end;
        }
        Ok(all)
    }

    /// The same for threads that can stop. A thread alone can be too long, and fewer threads do not make it shorter. So
    /// each launch does some steps of some threads, and more threads can start while others are not done.
    fn in_steps(&mut self, mut launch: Launch, count: u64, pace: &mut Pace) -> Result<Duration, Stop> {
        let (mut first, mut old, mut all) = (0, 0, Duration::ZERO);
        let mut search = Search::FewerThreads;
        // The pace before the last try, and how many steps it did each second.
        let mut before: Option<(Pace, f64)> = None;
        let own = launch.sizes.len();
        while first < count {
            let end = first.saturating_add(pace.threads as u64).min(count);
            launch.sizes.truncate(own);
            launch.sizes.extend([pace.steps as u64, old]);
            let (time, is_finished) = self.once(Launch { threads: Threads::Each { first, end }, ..launch.clone() })?;
            // What was left of threads that began before can be short, and says nothing of the next ones.
            let is_rest = is_finished && first < old;
            old = old.max(end);
            all += time;
            let is_whole = end - first == pace.threads as u64;
            if is_finished {
                first = end;
            }
            if let Some(most) = self.trial {
                if first > 0 && first < count && time >= self.longest / 4 {
                    return Ok(all.mul_f64(count as f64 / first as f64));
                }
                if all > most {
                    return Ok(all);
                }
            }
            // When all threads are done, some of them stopped early, so the time says little of the speed.
            let speed = (!is_finished).then(|| (end - first) as f64 * pace.steps as f64 / time.as_secs_f64().max(1e-9));
            if time > self.longest / 2 {
                if let Some((old_pace, _)) = before.take() {
                    *pace = old_pace;
                    search = search.after();
                } else if pace.steps > 1 {
                    pace.steps /= 2;
                } else {
                    pace.threads = (pace.threads / 2).max(1);
                }
            } else if let (Some((old_pace, old_speed)), Some(speed)) = (before, speed) {
                before = None;
                if speed <= old_speed {
                    *pace = old_pace;
                    search = search.after();
                }
            } else if time < self.longest / 4 && !is_rest {
                before = None;
                if is_whole && end < count {
                    pace.threads = pace.threads.saturating_mul(2);
                } else if !is_finished {
                    pace.steps = pace.steps.saturating_mul(2);
                }
            } else if let Some(speed) = speed {
                let tried = match search {
                    Search::FewerThreads if pace.threads > 1 => Pace { threads: pace.threads / 2, steps: pace.steps.saturating_mul(2) },
                    Search::MoreThreads if pace.steps > 1 && end < count => Pace { threads: pace.threads.saturating_mul(2), steps: pace.steps / 2 },
                    _ => {
                        search = search.after();
                        continue;
                    }
                };
                before = Some((*pace, speed));
                *pace = tried;
            }
        }
        // The work ended before this try was judged, and the next run would begin with it.
        if let Some((old_pace, _)) = before {
            *pace = old_pace;
        }
        Ok(all)
    }
}

impl Search {
    fn after(self) -> Search {
        if self == Search::FewerThreads { Search::MoreThreads } else { Search::Done }
    }
}

fn bits(of: Type, is_large: bool) -> u64 {
    match of {
        Type::Real => 32,
        Type::Natural if !is_large => 32,
        _ => 64,
    }
}
