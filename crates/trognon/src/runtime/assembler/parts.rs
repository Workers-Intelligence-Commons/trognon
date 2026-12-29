//! Cuts a program into parts, each one a table that threads fill with the basic operations (ADR 0058).

use crate::runtime::assembler::long::below;
use crate::runtime::assembler::{Code, write::Writer};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};
use trognon_program::{Format, Id, Kind, One, Program, Set, Size, Step, Two};

/// A table that a part makes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Made {
    /// Every number of this step.
    Whole(Id),
    /// A value for all of its free indices, calculated once instead of each time it is needed. Where one of the
    /// conditions is not as said, nobody reads it and it is 0.
    /// The indices in `fixed` are those of the recursions around, at their current step.
    /// Nobody outside of a plan reads it, so a kernel can write it in its own order, and `order` has its indices then. It is
    /// empty when they are in the order of the program.
    Once { value: Id, conditions: Vec<(Id, bool)>, fixed: Vec<Id>, order: Vec<Id> },
    /// A recursion before each of its steps, then after the last one. The steps are the first direction.
    Steps { before: Id, fixed: Vec<Id> },
}

impl Made {
    /// The same table, whatever its order is. The kernels that can make it are known by this name.
    pub fn in_any_order(&self) -> Made {
        self.in_order(vec![])
    }
    pub fn in_order(&self, by: Vec<Id>) -> Made {
        let mut made = self.clone();
        if let Made::Once { order, .. } = &mut made {
            *order = by;
        }
        made
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Table {
    /// What the software gives, at each run or once.
    Numbers(Id),
    /// What the run before left for this recursion.
    Kept(Id),
    /// Where the rows of each first place start in a table whose rows follow each other, then how many there are.
    Starts(Id),
    Made(Made),
    /// A wide number for each one of the table: the step that read outside, plus 1, then the place, then the size.
    Faults(Made, u8),
}

/// A number known when a part starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Extent {
    /// The value of a step, that the processor calculates.
    Of(Id),
    /// The largest value of a step, over all of its indices.
    Largest(Id),
    /// How many runs came before.
    Run,
    /// The largest natural that the code can hold, or the largest one that a wide number holds exactly.
    Most,
    /// The size of what a recursion over the runs keeps, along one direction.
    Kept(Id, u32),
    /// How large a table is along one direction once rows were written in it.
    Grown(Id, u32),
    /// How many rows a table has when they follow each other.
    Rows(Id),
    /// How many times the first places of such a table are cut in two before one is left.
    Halvings(Id),
    /// 1 when a run came before.
    IsKept(Id),
    /// Which step of the recursions along this index is calculated, from 1.
    Step(Id),
    /// The rank of a step in the program, plus 1. The code asks for it, so that the same maths elsewhere in the program
    /// has the same code.
    Rank(Id),
}

/// How the numbers of a table are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    Real(Format),
    Natural,
    Wide,
}

impl Store {
    pub fn bits(self) -> u64 {
        match self {
            Store::Real(format) => format.bits() as u64,
            Store::Natural => 32,
            Store::Wide => 64,
        }
    }
}

/// What fills the tables of a part.
#[derive(Debug, Clone)]
pub enum Does {
    /// Pieces of the base.
    Code(Arc<Code>),
    /// The kernel with this rank in [`Kernels`], with this choice of its settings.
    Kernel { rank: usize, setting: u32 },
}

/// A kernel that can make a table of the program.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The indices of what it gives, in the order in which it writes them. Empty when this is the order of the program.
    pub order: Vec<Id>,
    pub gives: Made,
    /// Its tables in the order of its description. What it gives is one of them.
    pub tables: Vec<Table>,
    /// Its sizes in the order of its description, then what has to be known to say whether it serves.
    pub sizes: Vec<Extent>,
}

/// The kernels that a plan can use.
#[derive(Clone, Copy)]
pub struct Kernels<'a> {
    pub all: &'a [Placed],
    /// The kernel that makes this table, and its settings.
    pub of: &'a dyn Fn(&Made) -> Option<(usize, u32)>,
}

impl Kernels<'_> {
    pub const NONE: Kernels<'static> = Kernels { all: &[], of: &|_| None };
}

impl Placed {
    pub fn part(&self, rank: usize, setting: u32) -> Part {
        let made = self.gives.in_order(self.order.clone());
        let tables = self.tables.iter().map(|x| if matches!(x, Table::Made(x) if *x == self.gives) { Table::Made(made.clone()) } else { x.clone() }).collect();
        Part { makes: made, does: Does::Kernel { rank, setting }, tables, sizes: self.sizes.clone(), threads: vec![] }
    }
}

#[derive(Debug, Clone)]
pub struct Part {
    pub makes: Made,
    pub does: Does,
    /// What the code calls the table k and the size k.
    pub tables: Vec<Table>,
    pub sizes: Vec<Extent>,
    /// One thread for each place along these directions. The description of a kernel says it for a kernel.
    pub threads: Vec<Extent>,
}

#[derive(Debug, Clone)]
pub enum Item {
    Part(Arc<Part>),
    Steps(Arc<Steps>),
}

/// `starts`, then `nexts` once for each step, one after the other.
#[derive(Debug)]
pub struct Steps {
    pub along: Id,
    pub count: Extent,
    pub starts: Vec<Item>,
    pub nexts: Vec<Item>,
}

impl Item {
    /// The same for two plans that take the same item from what was already written.
    pub fn address(&self) -> usize {
        match self {
            Item::Part(x) => Arc::as_ptr(x) as usize,
            Item::Steps(x) => Arc::as_ptr(x) as usize,
        }
    }
}

/// What was written for the plans of one program. Most of it is the same from one plan to the next, so a plan takes it
/// again wherever what it depends on is the same.
#[derive(Default)]
pub struct Written {
    can_fail: Option<Arc<Vec<bool>>>,
    is_inside_when: Option<Arc<Vec<Option<Vec<(Id, bool)>>>>>,
    nexts: Option<Arc<HashMap<Id, Id>>>,
    all: HashMap<Made, Vec<Arc<Piece>>>,
    /// The values that have a table of their own only because a code would be too long without it.
    pub cuts: HashSet<Id>,
    /// The most values that the threads of a code can hold. A longer one is not written. None when all are.
    pub longest: Option<usize>,
    pub elsewhere: Elsewhere,
    /// Each code once, because the layers of a model have the same ones.
    codes: HashSet<Arc<Code>>,
}

/// The tables that a part of a plan finds already made, and whether each one can have faults.
#[derive(Default, Clone)]
pub struct Elsewhere {
    pub all: Arc<HashMap<Made, bool>>,
    /// Those of them that this part makes itself.
    pub but: HashSet<Made>,
}

impl Elsewhere {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    fn get(&self, made: &Made) -> Option<bool> {
        self.all.get(made).filter(|_| !self.but.contains(made)).copied()
    }
}

impl Written {
    pub fn forget(&mut self) {
        self.all.clear();
        self.codes.clear();
    }
}

/// An item outside of every recursion made step by step, and what it depends on.
#[derive(Default)]
pub struct Piece {
    /// The tables that were there, or not, before it.
    pub seen: Vec<(Made, bool)>,
    /// The values that could have a table, and the answer where it was asked for.
    pub choices: Vec<(Id, Counts, Option<bool>)>,
    /// The tables that it needs outside, in order, and whether each one can have faults.
    pub needs: Vec<(Made, bool)>,
    /// The tables that it makes.
    pub makes: Vec<(Made, bool)>,
    item: Option<Item>,
    can_fail: bool,
    /// The kernel that makes it.
    kernel: Option<(usize, u32)>,
    /// The tables that it reads without their conditions, because a kernel makes them.
    bare: Vec<Made>,
}

/// What the base cannot run yet, and the step that needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotYet(pub Id, pub &'static str);

/// How many numbers a table for a value would hold, and how many times the value is calculated without it, for the
/// largest sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counts {
    pub cells: f64,
    pub times: f64,
    /// Whether the program itself wrote this table, or a code would be too long without it.
    pub is_written: bool,
}

/// The parts of a program, each one after those that it reads.
pub struct Parts<'a> {
    pub program: &'a Program,
    pub items: Vec<Item>,
    /// The tables made, and whether their numbers can have faults.
    pub made: HashMap<Made, bool>,
    /// Says which values get a table of their own. Only measured times and the memory can say it well (ADR 0062).
    pub is_stored: &'a dyn Fn(Id, Counts) -> bool,
    pub kernels: Kernels<'a>,
    /// The values that could have one.
    pub choices: BTreeMap<Id, Counts>,
    pub(crate) levels: Vec<Level>,
    pub(crate) can_fail: Arc<Vec<bool>>,
    /// The conditions that each step needs around it for its own places to be inside of what it reads. None when they can be outside.
    pub(crate) is_inside_when: Arc<Vec<Option<Vec<(Id, bool)>>>>,
    /// The recursion that each of these values is the next one of.
    pub(crate) nexts: Arc<HashMap<Id, Id>>,
    written: &'a mut Written,
    /// What is being written outside of every recursion made step by step, the innermost one last.
    pieces: Vec<Piece>,
    /// What this plan is made of, outside of every recursion made step by step.
    pub used: Vec<Arc<Piece>>,
}

impl<'a> Parts<'a> {
    /// What has to run to know these steps.
    pub fn new(program: &'a Program, wanted: &[Made], is_stored: &'a dyn Fn(Id, Counts) -> bool, kernels: Kernels<'a>, written: &'a mut Written) -> Result<Parts<'a>, NotYet> {
        let outside = Level { parent: None, along: None, group: HashSet::new(), items: vec![] };
        let can_fail = written.can_fail.get_or_insert_with(|| Arc::new(can_fail(program))).clone();
        let is_inside_when = written.is_inside_when.get_or_insert_with(|| Arc::new(program.is_inside_when())).clone();
        let nexts = written.nexts.get_or_insert_with(|| Arc::new(nexts(program))).clone();
        let mut parts = Parts { program, items: vec![], made: HashMap::new(), is_stored, kernels, choices: BTreeMap::new(), levels: vec![outside], can_fail, is_inside_when, nexts, written, pieces: vec![], used: vec![] };
        for made in wanted {
            parts.need(made, 0)?;
        }
        parts.items = std::mem::take(&mut parts.levels[0].items);
        Ok(parts)
    }

    pub(crate) fn shared(&mut self, code: Code) -> Arc<Code> {
        if let Some(known) = self.written.codes.get(&code) {
            return known.clone();
        }
        let code = Arc::new(code);
        self.written.codes.insert(code.clone());
        code
    }

    /// Whether this table can have faults, when it is there.
    pub(crate) fn known(&self, made: &Made) -> Option<bool> {
        self.made.get(made).copied().or_else(|| self.written.elsewhere.get(made))
    }

    /// Whether a value that is needed `times` times gets a table of its own. `is_asked` is not true inside of the part that
    /// makes this table.
    pub(crate) fn has_table(&mut self, id: Id, cells: f64, times: f64, is_asked: bool) -> bool {
        // Where each number is its own place, there is nothing to read.
        if matches!(self.program.step(id), Step::ForAll { value, indices } if indices[..] == [*value]) {
            return false;
        }
        let is_written = matches!(self.program.step(id), Step::ForAll { .. }) || self.is_cut(id);
        let counts = self.choices.entry(id).or_insert(Counts { cells, times: 0.0, is_written });
        counts.times = counts.times.max(times);
        let counts = Counts { times, ..*counts };
        let answer = is_asked.then(|| (self.is_stored)(id, counts));
        if let Some(piece) = self.pieces.last_mut() {
            piece.choices.push((id, counts, answer));
        }
        answer.unwrap_or(false)
    }

    /// Whether a code whose threads hold this many values is given up.
    pub(crate) fn is_too_long(&self, values: usize) -> bool {
        self.written.longest.is_some_and(|x| values > x)
    }
    pub(crate) fn is_cut(&self, id: Id) -> bool {
        self.written.cuts.contains(&id)
    }
    pub(crate) fn cuts_below(&self, id: Id) -> Vec<Id> {
        below(self.program, id, &self.written.cuts)
    }

    /// The indices whose step is fixed in a level, the outermost one first.
    pub(crate) fn fixed(&self, level: usize) -> Vec<Id> {
        let mut all: Vec<Id> = self.around(level).into_iter().filter_map(|x| self.levels[x].along).collect();
        all.reverse();
        all
    }
    /// A level and those around it, the innermost one first.
    pub(crate) fn around(&self, level: usize) -> Vec<usize> {
        std::iter::successors(Some(level), |&x| self.levels[x].parent).collect()
    }

    /// Makes this table in this level, before what follows there, and says whether it can have faults.
    pub(crate) fn need(&mut self, made: &Made, level: usize) -> Result<bool, NotYet> {
        if level > 0 {
            return self.write(made, level);
        }
        let can_fail = match self.known(made) {
            Some(can_fail) => can_fail,
            None => match self.again(made)? {
                Some(can_fail) => can_fail,
                None => {
                    self.pieces.push(Piece::default());
                    // After an error, nothing of this plan serves.
                    let can_fail = self.write(made, 0)?;
                    let piece = self.pieces.pop().expect("it was just put there");
                    let item = self.levels[0].items.last().cloned();
                    let piece = Arc::new(Piece { item, can_fail, kernel: self.kernel_of(made), ..piece });
                    self.used.push(piece.clone());
                    self.written.all.entry(made.clone()).or_default().push(piece);
                    can_fail
                }
            },
        };
        if let Some(around) = self.pieces.last_mut().filter(|x| x.makes.iter().all(|x| x.0 != *made)) {
            around.needs.push((made.clone(), can_fail));
        }
        Ok(can_fail)
    }

    /// Takes what was already written for this table, when everything that it depends on is the same.
    fn again(&mut self, made: &Made) -> Result<Option<bool>, NotYet> {
        // A plan is nearly the same as the one before it, so what served last comes first.
        let known = self.written.all.get(made).cloned().unwrap_or_default();
        for (k, piece) in known.into_iter().enumerate().rev() {
            let is_same = |&(id, counts, answer): &(Id, Counts, Option<bool>)| {
                let cells = self.choices.get(&id).map_or(counts.cells, |x| x.cells);
                answer.is_none_or(|answer| (self.is_stored)(id, Counts { cells, ..counts }) == answer)
            };
            if piece.kernel != self.kernel_of(made) || !piece.seen.iter().all(|(made, is_there)| self.known(made).is_some() == *is_there) || !piece.choices.iter().all(is_same) || piece.needs.iter().any(|(need, _)| self.asked(need.in_any_order(), 0) != *need) || piece.bare.iter().any(|x| (self.kernels.of)(x).is_none()) {
                continue;
            }
            let mut is_right = true;
            // A recursion reads its own table, so it is there before what it needs.
            self.made.extend(piece.makes.iter().cloned());
            // What it needs notes itself, and not in what is around.
            let around = std::mem::take(&mut self.pieces);
            for (need, can_fail) in &piece.needs {
                is_right &= self.need(need, 0)? == *can_fail;
            }
            self.pieces = around;
            if !is_right {
                piece.makes.iter().for_each(|x| {
                    self.made.remove(&x.0);
                });
                continue;
            }
            for &(id, counts, _) in &piece.choices {
                let all = self.choices.entry(id).or_insert(Counts { times: 0.0, ..counts });
                all.times = all.times.max(counts.times);
            }
            self.levels[0].items.extend(piece.item.clone());
            self.used.push(piece.clone());
            let all = self.written.all.get_mut(made).expect("it was just found there");
            let last = all.len() - 1;
            all.swap(k, last);
            return Ok(Some(piece.can_fail));
        }
        Ok(None)
    }

    /// The kernel that makes this table, when it writes it in this order.
    fn kernel_of(&self, made: &Made) -> Option<(usize, u32)> {
        let found = (self.kernels.of)(&made.in_any_order())?;
        let order: &[Id] = if let Made::Once { order, .. } = made { order } else { &[] };
        (self.kernels.all[found.0].order == order).then_some(found)
    }
    /// This table in the order in which this plan makes it. Whoever writes it and whoever reads it ask here for its name.
    pub fn named(&self, made: Made) -> Made {
        match (self.kernels.of)(&made) {
            Some((rank, _)) => made.in_order(self.kernels.all[rank].order.clone()),
            None => made,
        }
    }

    /// The name of the table that serves for this one. A kernel gives a value whatever the conditions around it are, so its
    /// table serves for all of them.
    fn asked(&self, made: Made, level: usize) -> Made {
        self.named(self.bare(&made, level).unwrap_or(made))
    }
    fn bare(&self, made: &Made, level: usize) -> Option<Made> {
        let Made::Once { value, conditions, fixed, .. } = made else { return None };
        if level > 0 || conditions.is_empty() {
            return None;
        }
        let bare = Made::Once { value: *value, conditions: vec![], fixed: fixed.clone(), order: vec![] };
        (self.kernels.of)(&bare).is_some().then_some(bare)
    }
    /// The same name, for the part that is being written. The base must not make this table without its conditions, because
    /// it could then read outside where they are not as said, so this part serves again only while a kernel makes it.
    pub fn ask(&mut self, made: Made, level: usize) -> Made {
        if let (Some(bare), Some(piece)) = (self.bare(&made, level), self.pieces.last_mut()) {
            piece.bare.push(bare);
        }
        self.asked(made, level)
    }

    fn write(&mut self, made: &Made, level: usize) -> Result<bool, NotYet> {
        let known = self.known(made);
        if let Some(piece) = self.pieces.last_mut().filter(|x| level > 0 && x.makes.iter().all(|x| x.0 != *made)) {
            piece.seen.push((made.clone(), known.is_some()));
        }
        if let Some(can_fail) = known {
            return Ok(can_fail);
        }
        if let Made::Steps { before, .. } = made {
            return self.steps(*before, level);
        }
        if level == 0
            && let Some((rank, setting)) = self.kernel_of(made)
        {
            let mut part = self.kernels.all[rank].part(rank, setting);
            for table in part.tables.clone() {
                if let Table::Made(need) = table
                    && need != *made
                    && self.need(&need, 0)?
                {
                    // The kernel does not look at them. They have to be empty before it runs.
                    let faults = [0, 1, 2].map(|k| Table::Faults(need.clone(), k));
                    part.tables.extend(faults.into_iter().filter(|x| !part.tables.contains(x)).collect::<Vec<_>>());
                }
            }
            self.levels[0].items.push(Item::Part(Arc::new(part)));
            self.makes(made.clone(), false);
            return Ok(false);
        }
        let (part, can_fail) = Writer::part(self, made, level, false)?;
        self.levels[level].items.push(Item::Part(Arc::new(part)));
        self.makes(made.clone(), can_fail);
        Ok(can_fail)
    }

    fn makes(&mut self, made: Made, can_fail: bool) {
        self.pieces.iter_mut().last().into_iter().for_each(|x| x.makes.push((made.clone(), can_fail)));
        self.made.insert(made, can_fail);
    }

    fn steps(&mut self, id: Id, level: usize) -> Result<bool, NotYet> {
        let p = self.program;
        let (along, fixed) = (index(p, id), self.fixed(level));
        let made = |before: Id| Made::Steps { before, fixed: fixed.clone() };
        let mut group = group(p, id).0;
        let seen: Vec<(Made, bool)> = group.iter().map(|&x| (made(x), self.known(&made(x)).is_some())).collect();
        if let Some(piece) = self.pieces.last_mut().filter(|_| level == 0) {
            piece.seen.extend(seen);
        }
        group.retain(|&x| self.known(&made(x)).is_none());
        let can_fail = group.iter().any(|x| self.can_fail[x.at()]);
        for &x in &group {
            self.makes(made(x), can_fail);
        }
        let count = limit(p, along);
        let mut starts = vec![];
        for &x in &group {
            starts.push(Item::Part(Arc::new(Writer::part(self, &made(x), level, false)?.0)));
        }
        let inside = self.levels.len();
        self.levels.push(Level { parent: Some(level), along: Some(along), group: group.iter().copied().collect(), items: vec![] });
        for &x in &group {
            // What it needs from the current step goes before it.
            let next = Writer::part(self, &made(x), inside, true)?.0;
            self.levels[inside].items.push(Item::Part(Arc::new(next)));
        }
        let nexts = std::mem::take(&mut self.levels[inside].items);
        self.levels[level].items.push(Item::Steps(Arc::new(Steps { along, count: room(p, count), starts, nexts })));
        Ok(can_fail)
    }
}

/// Where parts are put: outside of every recursion made step by step, or inside one step of some.
pub(crate) struct Level {
    pub parent: Option<usize>,
    pub along: Option<Id>,
    /// The recursions made at each step.
    pub group: HashSet<Id>,
    items: Vec<Item>,
}

/// The index of a recursion.
pub fn index(p: &Program, before: Id) -> Id {
    match p.step(before) {
        Step::Before { index, .. } => *index,
        _ => unreachable!("only a recursion has one"),
    }
}
pub fn next(p: &Program, before: Id) -> Id {
    match p.step(before) {
        Step::Before { next: Some(next), .. } => *next,
        _ => unreachable!("a program that ended has them all"),
    }
}
pub fn limit(p: &Program, index: Id) -> Id {
    match p.step(index) {
        Step::Index { limit } => *limit,
        _ => unreachable!("only indices are asked for"),
    }
}

/// The room for a size. One that changes from one place to another takes its largest value.
pub fn room(p: &Program, size: Id) -> Extent {
    if p.known(size).free.is_empty() { Extent::Of(size) } else { Extent::Largest(size) }
}

/// Whether the processor can calculate this size from the sizes that the run gives. It does not round a real number like the
/// hardware does, so then only the hardware says what the size is.
pub fn is_given(p: &Program, size: Id) -> bool {
    let is_whole = |id: &Id| p.known(*id).kind == Kind::Whole;
    match p.step(size) {
        Step::AtMost(_) => true,
        Step::Number(_) => is_whole(&size),
        Step::SizeOf { index } => is_given(p, limit(p, *index)),
        // The whole part of such a quotient is the same everywhere, as long as nothing has to be rounded before.
        Step::One(One::Floor, a) if let Step::Two(Two::Divide, x, y) = p.step(*a) => [x, y].into_iter().all(|x| is_whole(x) && p.known(*x).range.is_exact() && is_given(p, *x)),
        _ if !is_whole(&size) => false,
        Step::One(..) | Step::Two(..) | Step::If { .. } => p.step(size).uses().into_iter().all(|x| is_given(p, x)),
        _ => false,
    }
}

/// The sizes of a table.
pub fn sizes(p: &Program, table: Id) -> Vec<Extent> {
    let of = |(k, size): (usize, &Size)| match (size, p.step(table)) {
        (Size::Of(id), _) => room(p, *id),
        (Size::Endless, Step::Before { .. }) => Extent::Kept(table, k as u32),
        (Size::Endless, Step::Copy { of, .. }) => sizes(p, *of)[k],
        (Size::Endless, _) => Extent::Grown(table, k as u32),
    };
    p.known(table).sizes.iter().enumerate().map(of).collect()
}

/// A table without the changes of format around it.
pub fn written(p: &Program, table: Id) -> Id {
    if let Step::Copy { of, .. } = p.step(table) { written(p, *of) } else { table }
}

/// The recursion along the runs whose table this one is, once rows were written in it, and how many places say each row.
fn grows_from(p: &Program, mut table: Id) -> Option<(Id, Option<usize>)> {
    let mut count = None;
    loop {
        match p.step(table) {
            Step::Copy { of, .. } => table = *of,
            Step::Replace { table: old, places, .. } if count.is_none_or(|x| x == places.len()) => (table, count) = (*old, Some(places.len())),
            Step::Before { start, .. } if p.is_along_runs(table) && p.known(*start).sizes.is_empty() => return Some((table, count)),
            _ => return None,
        }
    }
}

/// How many places come before the last one that says a row, when what is kept takes only the rows that were written: each
/// person, for example, has as many as this person said (ADR 0054). The rows of the first place then come first, those of
/// the second one after them, and a table says where each one starts. None when the table has the same size everywhere.
pub fn firsts(p: &Program, table: Id) -> Option<usize> {
    let (before, mine) = grows_from(p, table)?;
    let (from, count) = grows_from(p, next(p, before))?;
    let count = count.filter(|&x| x > 1 && from == before)?;
    mine.is_none_or(|x| x == count).then_some(count - 1)
}

/// The indices of what a part makes, apart from those of a whole table.
pub fn indices(p: &Program, made: &Made) -> Vec<Id> {
    let (value, but, fixed) = match made {
        Made::Whole(_) => return vec![],
        Made::Once { order, .. } if !order.is_empty() => return order.clone(),
        Made::Once { value, fixed, .. } => (*value, None, fixed),
        Made::Steps { before, fixed } => (*before, Some(index(p, *before)), fixed),
    };
    p.known(value).free.iter().copied().filter(|i| Some(*i) != but && !fixed.contains(i)).collect()
}

/// The sizes of what a part makes.
pub fn directions(p: &Program, made: &Made) -> Vec<Extent> {
    match made {
        Made::Whole(id) => match firsts(p, *id) {
            Some(count) => [Extent::Rows(written(p, *id))].into_iter().chain(sizes(p, *id).into_iter().skip(count + 1)).collect(),
            None => sizes(p, *id),
        },
        _ => indices(p, made).into_iter().map(|i| room(p, limit(p, i))).collect(),
    }
}

fn has_32_bits(p: &Program, id: Id) -> bool {
    let range = p.known(id).range;
    range.low >= 0.0 && range.high <= u32::MAX as f64
}

pub fn fits_natural(p: &Program, id: Id) -> bool {
    // Places and sizes are naturals, whatever is known of their range.
    matches!(p.step(id), Step::Index { .. } | Step::AtMost(_)) || has_32_bits(p, id)
}

/// How a part writes the numbers of this step.
pub fn store(p: &Program, id: Id) -> Store {
    match p.known(id).kind {
        Kind::Whole if has_32_bits(p, id) => Store::Natural,
        Kind::Whole => Store::Wide,
        Kind::Written => Store::Real(Format::Real32),
        // What a format for storing holds, 16 bits hold too.
        Kind::Real(format) if format.is_for_calculating() => Store::Real(format),
        Kind::Real(_) => Store::Real(Format::Real16),
    }
}

pub fn store_of(p: &Program, table: &Table) -> Store {
    match table {
        Table::Numbers(id) => match p.step(*id) {
            Step::Given { set: Set::Real(format), .. } | Step::Constant { set: Set::Real(format), .. } => Store::Real(*format),
            _ => Store::Natural,
        },
        Table::Kept(id) => store(p, next(p, *id)),
        Table::Made(Made::Whole(id) | Made::Once { value: id, .. } | Made::Steps { before: id, .. }) => store(p, *id),
        Table::Faults(..) | Table::Starts(_) => Store::Wide,
    }
}

/// Whether a step needs the value that one of these recursions has now. The last value of a recursion does not depend on
/// the step where another calculation of it is.
pub(crate) fn reaches(p: &Program, id: Id, all: &HashSet<Id>) -> bool {
    if all.is_empty() {
        return false;
    }
    let along: HashSet<Id> = all.iter().map(|&x| index(p, x)).collect();
    let (mut left, mut seen) = (vec![(id, vec![])], HashSet::new());
    while let Some((id, ended)) = left.pop() {
        // What changes with a step of a recursion has its index free.
        if !p.known(id).free.iter().any(|i| along.contains(i) && !ended.contains(i)) && !p.known(id).free.iter().any(|i| ended.contains(i)) {
            continue;
        }
        // What a run left does not depend on what this one calculates.
        if !seen.insert((id, ended.clone())) || p.is_along_runs(id) {
            continue;
        }
        match p.step(id) {
            Step::Before { index, start, next: Some(next) } if ended.contains(index) => {
                let outside = ended.iter().copied().filter(|x| x != index).collect();
                left.push((*start, outside));
                left.push((*next, ended));
            }
            _ if all.contains(&id) => return true,
            Step::Last { before } => {
                left.push((limit(p, index(p, *before)), ended.clone()));
                let mut inside = ended;
                inside.push(index(p, *before));
                inside.sort_unstable();
                inside.dedup();
                left.push((*before, inside));
            }
            step => left.extend(step.uses().into_iter().map(|x| (x, ended.clone()))),
        }
    }
    false
}

/// The values that the table of a recursion made step by step holds, one step later, exactly as a table of their own would.
/// Those that do not need the value before them have nothing to gain from it.
fn nexts(p: &Program) -> HashMap<Id, Id> {
    let is_held = |before: Id, index: Id, next: Id| {
        let free = &p.known(before).free;
        p.known(next).free.iter().all(|x| *x == index || free.contains(x)) && store(p, before) == store(p, next) && reaches(p, next, &HashSet::from([before]))
    };
    p.ids()
        .filter_map(|id| match p.step(id) {
            Step::Before { index, next: Some(next), .. } if !p.is_along_runs(id) && is_held(id, *index, *next) => Some((*next, id)),
            _ => None,
        })
        .collect()
}

/// The recursions along the same index that this one needs, and whether one thread can do them all alone. It
/// cannot when a step needs the value before it for another place than its own.
pub(crate) fn group(p: &Program, id: Id) -> (Vec<Id>, bool) {
    let (found, is_alone, inside) = mixed(p, id);
    // A recursion inside this one that needs a table, and that needs this one, gives it a table too. What is inside of
    // both is in `inside` as well, so one look is enough.
    let all = HashSet::from_iter(found.iter().copied());
    let is_alone = is_alone && !inside.iter().any(|&x| reaches(p, x, &all) && !mixed(p, x).1);
    (found, is_alone)
}

/// The recursions along the same index that this one needs, whether each one needs only its own place, and the recursions
/// along other indices that are inside.
fn mixed(p: &Program, id: Id) -> (Vec<Id>, bool, Vec<Id>) {
    let along = index(p, id);
    let (mut found, mut is_alone, mut inside) = (vec![id], true, vec![]);
    let mut left = vec![(next(p, id), vec![])];
    let mut seen = HashSet::new();
    while let Some((id, bound)) = left.pop() {
        // Only what changes with the step can need the value before it.
        if !p.known(id).free.contains(&along) || !seen.insert((id, bound.clone())) || p.is_along_runs(id) {
            continue;
        }
        let with = |more: &[Id]| {
            let mut all: Vec<Id> = bound.iter().chain(more).copied().collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        match p.step(id) {
            Step::Before { index, .. } if *index == along => {
                is_alone &= !p.known(id).free.iter().any(|x| bound.contains(x));
                if !found.contains(&id) {
                    found.push(id);
                    left.push((next(p, id), vec![]));
                }
            }
            Step::Before { index, start, next: Some(next) } => {
                left.push((*start, bound.clone()));
                left.push((*next, with(&[*index])));
            }
            Step::Last { before } => {
                left.push((limit(p, index(p, *before)), bound.clone()));
                // Inside of it, the same index would be another one.
                if index(p, *before) != along {
                    inside.push(*before);
                    left.push((*before, with(&[index(p, *before)])));
                }
            }
            Step::ForAll { value, indices } => left.push((*value, with(indices))),
            step => left.extend(step.uses().into_iter().map(|x| (x, bound.clone()))),
        }
    }
    found.sort_unstable();
    (found, is_alone, inside)
}

/// Whether two sizes are written the same way.
pub(crate) fn is_same(p: &Program, a: Id, b: Id) -> bool {
    p.is_same(a, b)
}

/// Whether this place is inside of a table of this size, for every run.
pub(crate) fn is_inside(p: &Program, place: Id, size: Id) -> bool {
    p.is_inside(place, size, &[])
}

/// The number nearest to 0 among those that this step can be. Where a number is not known, it stands for it, because a place that
/// follows from it is then inside of its table too.
pub fn nearest(p: &Program, id: Id) -> f64 {
    let range = p.known(id).range;
    0f64.max(range.low).min(range.high)
}

/// The step whose numbers a table holds.
pub fn held(table: &Table) -> Option<Id> {
    match table {
        Table::Made(Made::Whole(id) | Made::Once { value: id, .. } | Made::Steps { before: id, .. }) | Table::Numbers(id) => Some(*id),
        _ => None,
    }
}

/// Whether a trial calculates the same size as a run, because it follows only from what the run gives and from
/// what earlier runs kept. An index goes as far as its limit, so its limit counts too.
pub fn is_real(p: &Program, size: Id) -> bool {
    let (mut seen, mut left) = (HashSet::new(), vec![size]);
    while let Some(x) = left.pop() {
        if !seen.insert(x) {
            continue;
        }
        match p.step(x) {
            Step::Number(_) | Step::AtMost(_) | Step::Runs => {}
            Step::Index { limit } => left.push(*limit),
            Step::Before { start, .. } if p.is_along_runs(x) => left.push(*start),
            Step::SizeOf { .. } | Step::One(One::Floor, _) | Step::Two(..) => left.extend(p.step(x).uses()),
            _ => return false,
        }
    }
    true
}

/// For each step, whether calculating it can read outside of a table.
pub fn can_fail(p: &Program) -> Vec<bool> {
    let mut all: Vec<bool> = p.is_always_inside().into_iter().map(|x| !x).collect();
    // The next value of a recursion comes after it, so once is not always enough.
    loop {
        let mut is_changed = false;
        for id in p.ids() {
            if !all[id.at()] && !p.is_along_runs(id) && p.step(id).uses().iter().any(|x| all[x.at()]) {
                all[id.at()] = true;
                is_changed = true;
            }
        }
        if !is_changed {
            return all;
        }
    }
}

/// The value of a size, where `given` says those of the run.
pub fn size(p: &Program, id: Id, given: &HashMap<Id, u32>) -> Option<f64> {
    let of = |id: &Id| size(p, *id, given);
    Some(match p.step(id) {
        Step::Number(x) => *x,
        Step::AtMost(_) => *given.get(&id)? as f64,
        Step::SizeOf { index } => of(&limit(p, *index))?,
        Step::One(what, a) => {
            let x = of(a)?;
            match what {
                One::Floor => x.floor(),
                One::Exp => x.exp(),
                One::Log => x.ln(),
                One::Sin => x.sin(),
                One::Cos => x.cos(),
            }
        }
        Step::Two(what, a, b) => {
            let (x, y) = (of(a)?, of(b)?);
            match what {
                Two::Add => x + y,
                Two::Subtract => x - y,
                Two::Multiply => x * y,
                Two::Divide => x / y,
                Two::Less => (x < y) as u8 as f64,
                Two::Equal => (x == y) as u8 as f64,
            }
        }
        Step::If { condition, yes, no } => if of(condition)? != 0.0 { of(yes)? } else { of(no)? },
        _ => return None,
    })
}
