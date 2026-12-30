//! How a kernel calculates, as the steps that each thread does. A thread has memory of its own, shares some with its group,
//! and can wait for the others. The end of a repeat is known before it begins, so every thread ends.

use super::{Description, Refused, Values, Way, refuse, value, words::{Item, Word}};
use std::collections::{BTreeMap, HashMap, HashSet};
use trognon_user_program::{Format, Set};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Real,
    /// A whole number of 32 bits, from 0. It turns around at its end.
    Whole,
    Truth,
}

/// The rank of a name in [`How::vars`].
pub type Var = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Var(Var),
    Whole(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Math {
    Add,
    Subtract,
    Multiply,
    Divide,
    MultiplyAdd,
    Quotient,
    QuotientUp,
    Remainder,
    Smallest,
    Largest,
    Exponential,
    Root,
    MinusInfinity,
    RealOf,
    WholeOf,
    Less,
    Same,
    Both,
    Either,
    Opposite,
    Choose,
    BitsOf,
    ShiftLeft,
    ShiftRight,
    BothBits,
    EitherBits,
    OppositeBits,
}

/// Where threads keep numbers during the calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Where {
    /// Each thread has its own.
    Own(usize),
    /// The threads of a group have it together.
    Shared(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub name: String,
    pub kind: Kind,
    pub sizes: Vec<Word>,
}
/// Blocks that all the threads of a group hold together. Nobody says which thread has which number.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocks {
    pub name: String,
    pub format: Format,
    pub rows: u32,
    pub columns: u32,
    pub sizes: Vec<Word>,
}
/// One block of [`How::team`].
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub of: usize,
    pub places: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Number { to: Var, number: u64 },
    Calculate { to: Var, how: Math, of: Vec<Value> },
    Load { to: Var, from: Where, places: Vec<Value> },
    Store { to: Where, places: Vec<Value>, value: Value },
    /// Several threads can add to the same place.
    AddTo { to: usize, places: Vec<Value>, value: Value },
    Read { to: Var, table: String, places: Vec<Value> },
    Write { table: String, places: Vec<Value>, value: Value },
    Repeat { var: Var, from: Value, to: Value, by: Value, body: Vec<Step> },
    If { condition: Value, yes: Vec<Step>, no: Vec<Step> },
    /// Each thread waits here for all the others.
    Wait,
    /// The sum of this value in `among` threads that follow each other, in their order. Each thread waits here for all the others
    /// of its group, or only for those of its sum when `is_alone`.
    AddTogether { to: Var, value: Value, among: Value, is_alone: bool },
    /// The sum of this value in the threads before.
    AddBefore { to: Var, value: Value },
    ClearBlock(Block),
    ReadBlock { to: Block, table: String, at: [Value; 2], is_turned: bool },
    MultiplyAddBlocks { to: Block, left: Block, right: Block },
    WriteBlock { table: String, at: [Value; 2], from: Block },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub line: usize,
    pub does: Do,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct How {
    pub vars: Vec<(String, Kind)>,
    /// The settings, the sizes and the counts.
    pub known: Vec<Var>,
    pub shared: Vec<Memory>,
    pub own: Vec<Memory>,
    pub team: Vec<Blocks>,
    /// How many groups there are in each direction.
    pub groups: Vec<(Var, Word)>,
    pub thread: Var,
    pub threads: u32,
    /// How many threads that follow each other the hardware has to run as one, when the kernel needs it.
    pub together: Option<u32>,
    pub body: Vec<Step>,
}

impl How {
    /// How many groups a launch needs in each direction, or None when there are more than 32 bits or three directions say.
    pub fn groups_for(&self, values: &Values) -> Option<[u32; 3]> {
        let mut all = [1; 3];
        for (k, (_, many)) in self.groups.iter().enumerate() {
            *all.get_mut(k)? = u32::try_from(value(many, values)?).ok()?;
        }
        Some(all)
    }
    /// The bytes that the threads of a group share.
    pub fn shared_bytes(&self, values: &Values) -> Option<u64> {
        self.shared.iter().try_fold(0u64, |all, x| {
            let count = x.sizes.iter().try_fold(4u64, |all, x| all.checked_mul(value(x, values)?))?;
            all.checked_add(count)
        })
    }
}

/// What an operation takes and gives. None is a real or a whole number, the same everywhere.
fn math(word: &str) -> Option<(Math, &'static [Option<Kind>], Option<Kind>)> {
    use Kind::{Real, Truth, Whole};
    const R: Option<Kind> = Some(Real);
    const W: Option<Kind> = Some(Whole);
    const T: Option<Kind> = Some(Truth);
    Some(match word {
        "add" => (Math::Add, &[None, None], None),
        "subtract" => (Math::Subtract, &[None, None], None),
        "multiply" => (Math::Multiply, &[None, None], None),
        "divide" => (Math::Divide, &[R, R], R),
        "multiply_add" => (Math::MultiplyAdd, &[R, R, R], R),
        "quotient" => (Math::Quotient, &[W, W], W),
        "quotient_up" => (Math::QuotientUp, &[W, W], W),
        "remainder" => (Math::Remainder, &[W, W], W),
        "smallest" => (Math::Smallest, &[None, None], None),
        "largest" => (Math::Largest, &[None, None], None),
        "exponential" => (Math::Exponential, &[R], R),
        "root" => (Math::Root, &[R], R),
        "minus_infinity" => (Math::MinusInfinity, &[], R),
        "real_of" => (Math::RealOf, &[W], R),
        "whole_of" => (Math::WholeOf, &[T], W),
        "less" => (Math::Less, &[None, None], T),
        "same" => (Math::Same, &[None, None], T),
        "both" => (Math::Both, &[T, T], T),
        "either" => (Math::Either, &[T, T], T),
        "opposite" => (Math::Opposite, &[T], T),
        "choose" => (Math::Choose, &[T, None, None], None),
        "bits_of" => (Math::BitsOf, &[R], W),
        "shift_left" => (Math::ShiftLeft, &[W, W], W),
        "shift_right" => (Math::ShiftRight, &[W, W], W),
        "both_bits" => (Math::BothBits, &[W, W], W),
        "either_bits" => (Math::EitherBits, &[W, W], W),
        "opposite_bits" => (Math::OppositeBits, &[W], W),
        _ => return None,
    })
}
/// The words that begin a step, so nothing can have them as a name.
const STEPS: [&str; 13] =
    ["store", "add_to", "write", "repeat", "if", "else", "end", "wait", "clear_block", "read_block", "read_block_turned", "multiply_add_blocks", "write_block"];

struct Open {
    line: usize,
    /// The step, whose parts are not there yet.
    does: Do,
    /// The steps before it, at the same depth.
    before: Vec<Step>,
    /// What the first side of a condition does, once the second one began.
    yes: Option<Vec<Step>>,
    /// The names that were known outside.
    outside: HashMap<String, Var>,
}

struct Reader<'a> {
    of: &'a Description,
    how: How,
    names: HashMap<String, Var>,
    used: HashSet<Var>,
    lines: BTreeMap<Var, usize>,
    /// The tables and the memories that some step reads or writes.
    touched: HashSet<String>,
    written: HashSet<String>,
    open: Vec<Open>,
    body: Vec<Step>,
}

impl Description {
    pub fn how(&self) -> Result<How, Refused> {
        let mut r = Reader {
            of: self,
            how: How::default(),
            names: HashMap::new(),
            used: HashSet::new(),
            lines: BTreeMap::new(),
            touched: HashSet::new(),
            written: HashSet::new(),
            open: vec![],
            body: vec![],
        };
        for name in self.settings.keys().chain(self.sizes.iter().map(|x| &x.0)).chain(self.counts.iter().map(|x| &x.name)) {
            let var = r.new_name(name, Kind::Whole);
            r.how.known.push(var);
        }
        for item in &self.machine {
            r.memory(item)?;
        }
        let end = self.does.last().map_or(1, |x| x.line);
        if r.how.threads == 0 {
            return Err(Refused { line: end, why: "nothing says how many threads there are".into() });
        }
        for item in &self.does {
            r.step(item)?;
        }
        if let Some(open) = r.open.last() {
            return Err(Refused { line: open.line, why: "the end of this step is missing".into() });
        }
        r.are_used(r.names.values())?;
        let memories = r.how.own.iter().chain(&r.how.shared).map(|x| &x.name).chain(r.how.team.iter().map(|x| &x.name));
        if let Some(name) = memories.chain(self.tables.iter().filter(|x| x.1.numbers.is_none()).map(|x| x.0)).find(|x| !r.touched.contains(*x)) {
            return Err(Refused { line: end, why: format!("no step uses {name}") });
        }
        if let Some((name, table)) = self.tables.iter().find(|(name, x)| x.way != Way::Take && !r.written.contains(*name)) {
            return Err(Refused { line: table.line, why: format!("no step writes {name}") });
        }
        r.how.body = r.body;
        Ok(r.how)
    }
}

fn text(word: &Word) -> &str {
    if let Word::Name(x) = word { x } else { "" }
}

impl Reader<'_> {
    fn new_name(&mut self, name: &str, kind: Kind) -> Var {
        self.how.vars.push((name.to_owned(), kind));
        let var = self.how.vars.len() - 1;
        self.names.insert(name.to_owned(), var);
        var
    }
    fn is_memory(&self, name: &str) -> bool {
        self.place_of(name).is_some() || self.how.team.iter().any(|x| x.name == name)
    }
    fn declare(&mut self, item: &Item, name: &str, kind: Kind) -> Result<Var, Refused> {
        self.is_free(item, name)?;
        let var = self.new_name(name, kind);
        self.lines.insert(var, item.line);
        Ok(var)
    }
    fn is_free(&self, item: &Item, name: &str) -> Result<(), Refused> {
        if name.is_empty() || STEPS.contains(&name) || self.names.contains_key(name) || self.of.is_known(name) || self.is_memory(name) {
            return refuse(item, format!("{name} cannot be a new name"));
        }
        Ok(())
    }
    fn are_used<'b>(&self, vars: impl Iterator<Item = &'b Var>) -> Result<(), Refused> {
        match vars.filter(|x| self.lines.contains_key(*x) && !self.used.contains(*x)).min() {
            Some(x) => Err(Refused { line: self.lines[x], why: format!("{} is never used", self.how.vars[*x].0) }),
            None => Ok(()),
        }
    }

    fn memory(&mut self, item: &Item) -> Result<(), Refused> {
        let words = &item.words[..];
        let (kind, name) = (text(&words[0]), text(&words[1]).to_owned());
        let sizes = |from: usize| -> Result<Vec<Word>, Refused> {
            let sizes = words.get(from..).unwrap_or(&[]);
            self.of.numbers(item, sizes)?;
            Ok(sizes.to_vec())
        };
        match (kind, words) {
            ("shared" | "own", [_, _, of, ..]) => {
                let of = match text(of) {
                    "real" => Kind::Real,
                    "whole" => Kind::Whole,
                    _ => return refuse(item, "a memory has real or whole numbers"),
                };
                let sizes = sizes(3)?;
                self.is_free(item, &name)?;
                let all = if kind == "own" { &mut self.how.own } else { &mut self.how.shared };
                all.push(Memory { name, kind: of, sizes });
            }
            ("team", [_, _, of, Word::Whole(rows), Word::Whole(columns), ..]) => {
                let Some(Set::Real(format)) = super::set(text(of)) else { return refuse(item, "a block has real numbers") };
                let (Ok(rows @ 1..), Ok(columns @ 1..)) = (u32::try_from(*rows), u32::try_from(*columns)) else { return refuse(item, "a block has rows and columns") };
                let sizes = sizes(5)?;
                self.is_free(item, &name)?;
                self.how.team.push(Blocks { name, format, rows, columns, sizes });
            }
            ("groups", [_, _, many]) => {
                self.of.numbers(item, &words[2..])?;
                let var = self.declare(item, &name, Kind::Whole)?;
                self.how.groups.push((var, many.clone()));
            }
            ("threads", [_, _, Word::Whole(many), together @ ..]) if self.how.threads == 0 && together.len() < 2 => {
                let Ok(many @ 1..) = u32::try_from(*many) else { return refuse(item, "a group has threads") };
                self.how.together = match together {
                    [] => None,
                    [Word::Whole(x)] if *x > 0 && (many as u64).is_multiple_of(*x) => Some(*x as u32),
                    _ => return refuse(item, "a group is made of whole teams of threads"),
                };
                self.how.threads = many;
                self.how.thread = self.declare(item, &name, Kind::Whole)?;
                // A group can have work that no thread shares, for example with blocks.
                self.used.insert(self.how.thread);
            }
            _ => return refuse(item, format!("this is not how {kind} is declared")),
        }
        Ok(())
    }

    fn value(&mut self, item: &Item, word: &Word, kind: Kind) -> Result<Value, Refused> {
        match word {
            Word::Real(_) => refuse(item, "a number with a point stands only in a known table"),
            Word::Whole(x) if kind == Kind::Whole => match u32::try_from(*x) {
                Ok(x) => Ok(Value::Whole(x)),
                Err(_) => refuse(item, format!("{x} does not fit in 32 bits")),
            },
            Word::Name(x) if self.names.get(x).is_some_and(|y| self.how.vars[*y].1 == kind) => {
                let var = self.names[x];
                self.used.insert(var);
                Ok(Value::Var(var))
            }
            Word::Whole(x) => refuse(item, format!("{x} is a whole number and not a {kind:?} here").to_lowercase()),
            Word::Name(x) => refuse(item, format!("{x} is not a {} that is known here", format!("{kind:?}").to_lowercase())),
        }
    }
    fn places(&mut self, item: &Item, name: &str, given: &[Word], sizes: usize) -> Result<Vec<Value>, Refused> {
        if given.len() != sizes {
            return refuse(item, format!("{name} has {sizes} directions"));
        }
        self.touched.insert(name.to_owned());
        given.iter().map(|x| self.value(item, x, Kind::Whole)).collect()
    }
    fn place_of(&self, name: &str) -> Option<(Where, &Memory)> {
        let own = self.how.own.iter().enumerate().find(|x| x.1.name == name).map(|(k, x)| (Where::Own(k), x));
        own.or_else(|| self.how.shared.iter().enumerate().find(|x| x.1.name == name).map(|(k, x)| (Where::Shared(k), x)))
    }
    fn table(&self, item: &Item, name: &str, not: Way) -> Result<(usize, Kind), Refused> {
        match self.of.tables.get(name).filter(|x| x.way != not) {
            Some(x) => Ok((x.sizes.len(), if matches!(x.set, Set::Real(_)) { Kind::Real } else { Kind::Whole })),
            None => refuse(item, format!("{name} is not a table that this step can use")),
        }
    }
    /// Reads a block and its places at the beginning of these words, and gives the words that are left.
    fn block<'w>(&mut self, item: &Item, words: &'w [Word]) -> Result<(Block, &'w [Word]), Refused> {
        let name = words.first().map_or("", text);
        let Some(of) = self.how.team.iter().position(|x| x.name == name) else { return refuse(item, format!("{name} is not a block")) };
        let sizes = self.how.team[of].sizes.len();
        let end = words.len().min(1 + sizes);
        Ok((Block { of, places: self.places(item, name, &words[1..end], sizes)? }, &words[end..]))
    }
    /// A table with two directions, and the place in it where a block begins.
    fn corner(&mut self, item: &Item, words: &[Word], not: Way) -> Result<(String, [Value; 2]), Refused> {
        let name = words.first().map_or("", text);
        let (sizes, kind) = self.table(item, name, not)?;
        if sizes != 2 || kind != Kind::Real {
            return refuse(item, format!("{name} has no blocks of real numbers"));
        }
        let at = self.places(item, name, &words[1..], 2)?;
        Ok((name.to_owned(), [at[0], at[1]]))
    }

    fn step(&mut self, item: &Item) -> Result<(), Refused> {
        let words = &item.words[..];
        let does = match (text(&words[0]), &words[1..]) {
            ("repeat", [Word::Name(name), from, to, by]) => {
                let [from, to, by] = [from, to, by].map(|x| self.value(item, x, Kind::Whole));
                let outside = self.names.clone();
                let var = self.declare(item, name, Kind::Whole)?;
                // A step can be repeated without looking at which time it is.
                self.used.insert(var);
                return self.open(item, Do::Repeat { var, from: from?, to: to?, by: by?, body: vec![] }, outside);
            }
            ("if", [condition]) => {
                let condition = self.value(item, condition, Kind::Truth)?;
                return self.open(item, Do::If { condition, yes: vec![], no: vec![] }, self.names.clone());
            }
            ("else", []) if self.open.last().is_some_and(|x| matches!(x.does, Do::If { .. }) && x.yes.is_none()) => {
                self.leave()?;
                let yes = std::mem::take(&mut self.body);
                self.open.last_mut().expect("it was just there").yes = Some(yes);
                return Ok(());
            }
            ("end", []) if !self.open.is_empty() => {
                self.leave()?;
                let open = self.open.pop().expect("it was just there");
                let mut last = std::mem::replace(&mut self.body, open.before);
                let does = match open.does {
                    Do::Repeat { var, from, to, by, .. } => Do::Repeat { var, from, to, by, body: last },
                    Do::If { condition, .. } => {
                        let yes = open.yes.unwrap_or_else(|| std::mem::take(&mut last));
                        Do::If { condition, yes, no: last }
                    }
                    _ => unreachable!("nothing else has an end"),
                };
                self.body.push(Step { line: open.line, does });
                return Ok(());
            }
            ("wait", []) => Do::Wait,
            ("store", [Word::Name(name), places @ .., value]) => {
                let Some((to, memory)) = self.place_of(name) else { return refuse(item, format!("{name} is not a memory")) };
                let (kind, sizes) = (memory.kind, memory.sizes.len());
                Do::Store { to, places: self.places(item, name, places, sizes)?, value: self.value(item, value, kind)? }
            }
            ("add_to", [Word::Name(name), places @ .., value]) => {
                let Some((Where::Shared(to), Memory { kind: Kind::Whole, sizes, .. })) = self.place_of(name) else { return refuse(item, format!("{name} is not a shared memory with whole numbers")) };
                let sizes = sizes.len();
                Do::AddTo { to, places: self.places(item, name, places, sizes)?, value: self.value(item, value, Kind::Whole)? }
            }
            ("write", [Word::Name(name), places @ .., value]) => {
                let (sizes, kind) = self.table(item, name, Way::Take)?;
                self.written.insert(name.clone());
                Do::Write { table: name.clone(), places: self.places(item, name, places, sizes)?, value: self.value(item, value, kind)? }
            }
            ("clear_block", rest) => match self.block(item, rest)? {
                (block, []) => Do::ClearBlock(block),
                _ => return refuse(item, "there are too many words"),
            },
            (how @ ("read_block" | "read_block_turned"), rest) => {
                let (to, rest) = self.block(item, rest)?;
                let (table, at) = self.corner(item, rest, Way::Give)?;
                Do::ReadBlock { to, table, at, is_turned: how == "read_block_turned" }
            }
            ("write_block", rest) if rest.len() > 3 => {
                let (table, at) = self.corner(item, &rest[..3], Way::Take)?;
                self.written.insert(table.clone());
                match self.block(item, &rest[3..])? {
                    (from, []) => Do::WriteBlock { table, at, from },
                    _ => return refuse(item, "there are too many words"),
                }
            }
            ("multiply_add_blocks", rest) => {
                let (to, rest) = self.block(item, rest)?;
                let (left, rest) = self.block(item, rest)?;
                let (right, rest) = self.block(item, rest)?;
                let [t, l, r] = [&to, &left, &right].map(|x| &self.how.team[x.of]);
                if !rest.is_empty() || l.columns != r.rows || t.rows != l.rows || t.columns != r.columns {
                    return refuse(item, "these three blocks do not make a product");
                }
                Do::MultiplyAddBlocks { to, left, right }
            }
            (name, [Word::Name(how), given @ ..]) if !STEPS.contains(&name) => self.calculate(item, name, how, given)?,
            _ => return refuse(item, "this is not understood here"),
        };
        self.body.push(Step { line: item.line, does });
        Ok(())
    }
    fn open(&mut self, item: &Item, does: Do, outside: HashMap<String, Var>) -> Result<(), Refused> {
        let before = std::mem::take(&mut self.body);
        self.open.push(Open { line: item.line, does, before, yes: None, outside });
        Ok(())
    }
    /// Forgets the names that lived only in this part.
    fn leave(&mut self) -> Result<(), Refused> {
        let outside = self.open.last().expect("a part is open").outside.clone();
        self.are_used(self.names.iter().filter(|x| !outside.contains_key(x.0)).map(|x| x.1))?;
        self.names = outside;
        Ok(())
    }

    /// A step that gives a name to what it calculates.
    fn calculate(&mut self, item: &Item, name: &str, how: &str, given: &[Word]) -> Result<Do, Refused> {
        Ok(match (how, given) {
            ("number", [Word::Whole(number)]) => Do::Number { to: self.declare(item, name, Kind::Real)?, number: *number },
            ("load", [Word::Name(of), places @ ..]) => {
                let Some((from, memory)) = self.place_of(of) else { return refuse(item, format!("{of} is not a memory")) };
                let (kind, sizes) = (memory.kind, memory.sizes.len());
                let places = self.places(item, of, places, sizes)?;
                Do::Load { to: self.declare(item, name, kind)?, from, places }
            }
            ("read", [Word::Name(table), places @ ..]) => {
                let (sizes, kind) = self.table(item, table, Way::Give)?;
                let places = self.places(item, table, places, sizes)?;
                Do::Read { to: self.declare(item, name, kind)?, table: table.clone(), places }
            }
            ("add_together" | "add_together_alone", [value, among]) => {
                let kind = self.kind(value);
                let (value, among) = (self.value(item, value, kind)?, self.value(item, among, Kind::Whole)?);
                Do::AddTogether { to: self.declare(item, name, kind)?, value, among, is_alone: how == "add_together_alone" }
            }
            ("add_before", [value]) => {
                let value = self.value(item, value, Kind::Whole)?;
                Do::AddBefore { to: self.declare(item, name, Kind::Whole)?, value }
            }
            _ => {
                let Some((how, takes, gives)) = math(how) else { return refuse(item, format!("{how} is not an operation")) };
                if takes.len() != given.len() {
                    return refuse(item, format!("this operation takes {} values", takes.len()));
                }
                // What can be real or whole follows the first one that can.
                let any = takes.iter().position(|x| x.is_none()).map_or(Kind::Whole, |k| self.kind(&given[k]));
                let of = given.iter().zip(takes).map(|(x, kind)| self.value(item, x, kind.unwrap_or(any))).collect::<Result<_, _>>()?;
                Do::Calculate { to: self.declare(item, name, gives.unwrap_or(any))?, how, of }
            }
        })
    }
    /// Real or whole, whichever this value is.
    fn kind(&self, value: &Word) -> Kind {
        match value {
            Word::Name(x) if self.names.get(x).is_some_and(|y| self.how.vars[*y].1 == Kind::Real) => Kind::Real,
            _ => Kind::Whole,
        }
    }
}
