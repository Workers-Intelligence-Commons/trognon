//! The language of schedules (ADR 0036). Its instructions are the parts of kernels. A
//! schedule says which parts run and in which order, and where each value sits. It knows
//! nothing of the language of the kernels, which belongs to each backend.
//!
//! ```text
//! trognon schedule 1
//! kernel product from matrix_product terms=64    a kernel, the name of its source, its settings
//! formula gate gives in_0 * exp(in_1)       a kernel that Trognon writes from this formula
//! memory input half4 64 x 256               a value in memory: type, numbers in a row, rows
//! here mixed half4 64 x 16                  a value the group keeps: type, numbers in a row, rows
//! own part half4 3072                       one row shared out between the threads, each keeps its part
//! product.left(r, c) = input[r, c]          where the kernel finds one of its values
//! product.result(r, c) -> mixed[r, c]       the same, for a value that the kernel changes
//! groups head 24                            one group of threads for each value of an index
//! each first 0 256 16                       the steps down to `end`, for each value of an index
//!     product.tile first, 0                 runs a part of a kernel
//!     wait                                  what the group keeps is now visible to all its threads
//! end
//! ```
//!
//! Three more words calculate nothing. They say what Trognon has to know to join a
//! schedule to another one:
//!
//! ```text
//! needs input[row, 0] 1 x 256 in turn       from here on, the group reads this piece: rows x numbers
//! needs input[row, c] 1 x 256 keeps 3072 from 0    the same, and it reads the whole row again later
//! gives result[row, 0] 1 x 256 in turn      this piece of a value is now ready
//! ask r = row * 16                          the steps can do any piece: `r` is its first row, then a
//! ask c = 0                                 second line gives its first column. Alone, the values here
//! ```
//!
//! `memory right eighth4 16 x 49152 scaled by powers` is a value of numbers of 4 bits, read four at a
//! time, and `quarter4` stands for numbers of 8 bits. The 4 is left out when they are read one at a
//! time. `memory powers power 16 x 1536`, on a line before, holds their powers of two. The kernels
//! receive numbers of 16 bits, already multiplied by these powers.
//!
//! `in turn` means that each thread in turn has four numbers side by side.

use crate::{
    formula::{self, Written},
    mistake::{Mistake, MistakeKind, MistakeKind::*, Place as Where, close},
    operation::start,
    text::{Expression, Line, Wrong, lines},
};
use std::{collections::BTreeMap, fmt};

const READ: &[u32] = &[1];

/// The sizes are numbers, or expressions in the declaration of a kernel that suits many.
#[derive(Debug, Clone, PartialEq)]
pub struct Schedule<N = u32> {
    pub kernels: Vec<Kernel>,
    pub values: Vec<Value<N>>,
    pub links: Vec<Link>,
    /// The indexes that tell the groups apart, with their number of values.
    pub groups: Vec<(String, N)>,
    /// When the steps can do any piece: the names that stand for its first row and its first
    /// column, each with what it is when the schedule runs alone.
    pub asks: Vec<(String, Expression)>,
    pub steps: Vec<Step<N>>,
}

/// A kernel in a schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct Kernel {
    pub name: String,
    pub source: String,
    /// Each one is a whole or decimal number, kept as it is written.
    pub settings: BTreeMap<String, String>,
    /// The names of the values it reads, then what it calculates, when no file holds its code.
    pub formula: Option<(Vec<String>, Written)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Numbers of 32 bits, one by one.
    Single,
    /// Whole numbers of 32 bits, from 0, one by one.
    Whole,
    /// Numbers of 16 bits, one by one.
    Half,
    /// Numbers of 16 bits, read and written four at a time.
    Half4,
    /// Numbers of 8 bits, one by one. Each group of [`SHARED`] numbers shares a power of two.
    /// Kernels only read them, and receive them as numbers of 16 bits.
    Quarter,
    Quarter4,
    /// The same with 4 bits.
    Eighth,
    Eighth4,
    /// Powers of two, in 8 bits.
    Power,
}

/// How many numbers that follow one another in a column share the same power of two.
pub const SHARED: u32 = 32;

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Single => "single",
            Kind::Whole => "whole",
            Kind::Half => "half",
            Kind::Half4 => "half4",
            Kind::Quarter => "quarter",
            Kind::Quarter4 => "quarter4",
            Kind::Eighth => "eighth",
            Kind::Eighth4 => "eighth4",
            Kind::Power => "power",
        }
    }

    /// The type that a kernel receives when it reads numbers of this type.
    pub fn read_as(self) -> Kind {
        match self {
            Kind::Quarter | Kind::Eighth => Kind::Half,
            Kind::Quarter4 | Kind::Eighth4 => Kind::Half4,
            kind => kind,
        }
    }

    /// Whether its numbers have to be multiplied by a power of two.
    pub fn is_scaled(self) -> bool {
        self.read_as() != self
    }

    /// The same numbers, read as many at a time as `kind`.
    pub fn like(self, kind: Kind) -> Kind {
        match (self, kind.together()) {
            (Kind::Half, 4) => Kind::Half4,
            (Kind::Quarter, 4) => Kind::Quarter4,
            (Kind::Eighth, 4) => Kind::Eighth4,
            _ => self,
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            Kind::Single | Kind::Whole => 32,
            Kind::Half | Kind::Half4 => 16,
            Kind::Quarter | Kind::Quarter4 | Kind::Power => 8,
            Kind::Eighth | Kind::Eighth4 => 4,
        }
    }

    pub fn together(self) -> u32 {
        match self {
            Kind::Half4 | Kind::Quarter4 | Kind::Eighth4 => 4,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<N = u32> {
    Memory {
        rows: N,
    },
    /// One row, shared out between the threads of a group. Each keeps its part.
    Own,
    /// Kept by each group for itself, with this number of rows.
    Here {
        rows: N,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Value<N = u32> {
    pub name: String,
    pub place: Place<N>,
    pub kind: Kind,
    /// Numbers from the start of a row to the start of the next.
    pub row: N,
    /// Whole numbers are all below this one.
    pub below: Option<N>,
    /// The name of the value that holds its powers of two, when it needs some.
    pub scaled: Option<String>,
}

/// Where a kernel finds, or puts, one of its values.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub kernel: String,
    pub port: String,
    pub indexes: Vec<String>,
    pub value: String,
    pub at_row: Expression,
    pub at_column: Expression,
    /// Whether the kernel changes the value.
    pub changes: bool,
}

/// How the numbers of a piece are shared between the threads of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    /// Each thread in turn has four numbers side by side.
    Turn,
    /// In any other way.
    Any,
}

/// A rectangle of a value, by its corner and its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece<N = u32> {
    pub value: String,
    pub row: Expression,
    pub column: Expression,
    pub rows: N,
    pub columns: N,
    pub spread: Spread,
}

/// The columns that a group goes on reading: the first one, which is a multiple of their
/// number, and how many.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept<N = u32> {
    pub from: Expression,
    pub columns: N,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step<N = u32> {
    Run {
        kernel: String,
        part: String,
        arguments: Vec<Expression>,
    },
    Each {
        index: String,
        from: N,
        to: N,
        by: N,
        steps: Vec<Step<N>>,
    },
    Wait,
    Needs {
        piece: Piece<N>,
        kept: Kept<N>,
    },
    Gives(Piece<N>),
}

/// The words that start a line, besides the names of kernels.
const WORDS: [&str; 12] = [
    "kernel", "formula", "memory", "here", "own", "groups", "ask", "each", "end", "wait", "needs",
    "gives",
];

/// What can be written where a size is expected.
pub trait Size: Clone {
    fn read(line: &mut Line) -> Result<Self, Wrong>;
    fn is_zero(&self) -> bool;
    fn names<'a>(&'a self, found: &mut Vec<&'a str>);
}

impl Size for u32 {
    fn read(line: &mut Line) -> Result<u32, Wrong> {
        line.whole()
    }
    fn is_zero(&self) -> bool {
        *self == 0
    }
    fn names<'a>(&'a self, _: &mut Vec<&'a str>) {}
}

impl Size for Expression {
    fn read(line: &mut Line) -> Result<Expression, Wrong> {
        line.expression()
    }
    fn is_zero(&self) -> bool {
        *self == Expression::Number(0)
    }
    fn names<'a>(&'a self, found: &mut Vec<&'a str>) {
        Expression::names(self, found)
    }
}

/// How to make another schedule from one.
pub struct Change<'a, N, M> {
    pub kernel: &'a dyn Fn(&str) -> String,
    pub value: &'a dyn Fn(&str) -> String,
    /// What comes in place of a name in the expressions, or nothing when it stays.
    pub name: &'a dyn Fn(&str) -> Option<Expression>,
    pub size: &'a dyn Fn(&N) -> Option<M>,
}

impl<N, M> Change<'_, N, M> {
    fn index(&self, name: &str) -> String {
        match (self.name)(name) {
            Some(Expression::Name(other)) => other,
            _ => name.to_string(),
        }
    }

    fn piece(&self, piece: &Piece<N>) -> Option<Piece<M>> {
        Some(Piece {
            value: (self.value)(&piece.value),
            row: piece.row.put(self.name),
            column: piece.column.put(self.name),
            rows: (self.size)(&piece.rows)?,
            columns: (self.size)(&piece.columns)?,
            spread: piece.spread,
        })
    }

    /// Nothing when a size has no number.
    pub fn steps(&self, steps: &[Step<N>]) -> Option<Vec<Step<M>>> {
        let step = |step: &Step<N>| {
            Some(match step {
                Step::Run {
                    kernel,
                    part,
                    arguments,
                } => Step::Run {
                    kernel: (self.kernel)(kernel),
                    part: part.clone(),
                    arguments: arguments.iter().map(|a| a.put(self.name)).collect(),
                },
                Step::Each {
                    index,
                    from,
                    to,
                    by,
                    steps,
                } => Step::Each {
                    index: self.index(index),
                    from: (self.size)(from)?,
                    to: (self.size)(to)?,
                    by: (self.size)(by)?,
                    steps: self.steps(steps)?,
                },
                Step::Wait => Step::Wait,
                Step::Needs { piece, kept } => Step::Needs {
                    piece: self.piece(piece)?,
                    kept: Kept {
                        from: kept.from.put(self.name),
                        columns: (self.size)(&kept.columns)?,
                    },
                },
                Step::Gives(piece) => Step::Gives(self.piece(piece)?),
            })
        };
        steps.iter().map(step).collect()
    }

    pub fn schedule(&self, schedule: &Schedule<N>) -> Option<Schedule<M>> {
        let kernels = schedule.kernels.iter().map(|k| Kernel {
            name: (self.kernel)(&k.name),
            ..k.clone()
        });
        let value = |v: &Value<N>| {
            let place = match &v.place {
                Place::Memory { rows } => Place::Memory {
                    rows: (self.size)(rows)?,
                },
                Place::Here { rows } => Place::Here {
                    rows: (self.size)(rows)?,
                },
                Place::Own => Place::Own,
            };
            let below = match &v.below {
                Some(below) => Some((self.size)(below)?),
                None => None,
            };
            Some(Value {
                name: (self.value)(&v.name),
                place,
                kind: v.kind,
                row: (self.size)(&v.row)?,
                below,
                scaled: v.scaled.as_ref().map(|s| (self.value)(s)),
            })
        };
        let link = |l: &Link| {
            // Inside a link, its own indexes come before the names of the schedule.
            let name = |n: &str| {
                if l.indexes.iter().any(|i| i == n) {
                    None
                } else {
                    (self.name)(n)
                }
            };
            Link {
                kernel: (self.kernel)(&l.kernel),
                value: (self.value)(&l.value),
                at_row: l.at_row.put(&name),
                at_column: l.at_column.put(&name),
                ..l.clone()
            }
        };
        let group = |(index, count): &(String, N)| Some((self.index(index), (self.size)(count)?));
        Some(Schedule {
            kernels: kernels.collect(),
            values: schedule.values.iter().map(value).collect::<Option<_>>()?,
            links: schedule.links.iter().map(link).collect(),
            groups: schedule.groups.iter().map(group).collect::<Option<_>>()?,
            asks: schedule
                .asks
                .iter()
                .map(|(a, alone)| (self.index(a), alone.put(self.name)))
                .collect(),
            steps: self.steps(&schedule.steps)?,
        })
    }
}

/// Settings up to the end of the line.
pub fn settings(line: &mut Line) -> Result<BTreeMap<String, String>, Wrong> {
    let mut read = BTreeMap::new();
    while !line.is_done() && (line.then("=") || !line.then_formula()) {
        let key = line.name()?;
        line.expect("=")?;
        if read.contains_key(&key) {
            return Err(NameTaken(key).into());
        }
        read.insert(key, line.number().or_else(|_| line.name())?);
    }
    Ok(read)
}

impl<N> Default for Schedule<N> {
    fn default() -> Schedule<N> {
        Schedule {
            kernels: vec![],
            values: vec![],
            links: vec![],
            groups: vec![],
            asks: vec![],
            steps: vec![],
        }
    }
}

impl<N: Size> Schedule<N> {
    fn value(&self, name: &str) -> Result<(), Wrong> {
        if self.values.iter().any(|v| v.name == name) {
            return Ok(());
        }
        let close = close(name, self.values.iter().map(|v| v.name.as_str()));
        let name = name.to_string();
        Err(UnknownValue { name, close }.into())
    }

    fn known(&self, kernel: &str) -> Result<(), Wrong> {
        if self.kernels.iter().any(|k| k.name == kernel) {
            return Ok(());
        }
        Err(UnknownKernel(kernel.to_string()).into())
    }

    /// `value[row, column]`
    fn corner(&self, line: &mut Line) -> Result<(String, Expression, Expression), Wrong> {
        let value = line.name()?;
        self.value(&value)?;
        line.expect("[")?;
        let row = line.expression()?;
        line.expect(",")?;
        let column = line.expression()?;
        line.expect("]")?;
        Ok((value, row, column))
    }

    fn piece(&self, line: &mut Line) -> Result<Piece<N>, Wrong> {
        let (value, row, column) = self.corner(line)?;
        let rows = N::read(line)?;
        line.expect("x")?;
        let columns = N::read(line)?;
        let turn = line.is("in");
        if turn {
            line.expect("turn")?;
        }
        Ok(Piece {
            value,
            row,
            column,
            rows,
            columns,
            spread: if turn { Spread::Turn } else { Spread::Any },
        })
    }

    /// Where a kernel finds a value, or the run of one of its parts.
    fn kernel(&mut self, line: &mut Line) -> Result<Option<Step<N>>, Wrong> {
        let kernel = line.name()?;
        self.known(&kernel)?;
        line.expect(".")?;
        let part = line.name()?;
        let changes = line.has("->");
        if !changes && !line.has("=") {
            let arguments = if line.is_done() {
                vec![]
            } else {
                line.list(Line::expression)?
            };
            return Ok(Some(Step::Run {
                kernel,
                part,
                arguments,
            }));
        }
        line.expect("(")?;
        let indexes = line.list(Line::name)?;
        line.expect(")")?;
        line.expect(if changes { "->" } else { "=" })?;
        let (value, at_row, at_column) = self.corner(line)?;
        if self
            .links
            .iter()
            .any(|l| l.kernel == kernel && l.port == part)
        {
            return Err(NameTaken(format!("{kernel}.{part}")).into());
        }
        self.links.push(Link {
            kernel,
            port: part,
            indexes,
            value,
            at_row,
            at_column,
            changes,
        });
        Ok(None)
    }

    /// Reads one line. Gives the step it holds, if any.
    fn line(&mut self, line: &mut Line) -> Result<Option<Step<N>>, Wrong> {
        // A kernel can have the name of a word.
        if line.then(".") {
            return self.kernel(line);
        }
        if line.is("wait") {
            return Ok(Some(Step::Wait));
        }
        if line.is("gives") {
            return Ok(Some(Step::Gives(self.piece(line)?)));
        }
        if line.is("needs") {
            let piece = self.piece(line)?;
            let mut kept = Kept {
                from: piece.column.clone(),
                columns: piece.columns.clone(),
            };
            if line.is("keeps") {
                kept.columns = N::read(line)?;
                line.expect("from")?;
                kept.from = line.expression()?;
            }
            return Ok(Some(Step::Needs { piece, kept }));
        }
        if line.is("each") {
            let (index, from, to, by) =
                (line.name()?, N::read(line)?, N::read(line)?, N::read(line)?);
            if by.is_zero() {
                return Err(EndlessEach.into());
            }
            return Ok(Some(Step::Each {
                index,
                from,
                to,
                by,
                steps: vec![],
            }));
        }
        if line.is("ask") {
            let asked = line.name()?;
            if self.asks.len() == 2 {
                return Err(Expected("only a row and a column".to_string()).into());
            }
            line.expect("=")?;
            self.asks.push((asked, line.expression()?));
            return Ok(None);
        }
        if line.is("groups") {
            if !self.groups.is_empty() {
                return Err(NameTaken("groups".to_string()).into());
            }
            self.groups.push((line.name()?, N::read(line)?));
            while !line.is_done() && self.groups.len() < 3 {
                self.groups.push((line.name()?, N::read(line)?));
            }
            return Ok(None);
        }
        if line.is("kernel") {
            let name = line.name()?;
            if self.known(&name).is_ok() {
                return Err(NameTaken(name).into());
            }
            line.expect("from")?;
            let kernel = Kernel {
                name,
                source: line.name()?,
                settings: settings(line)?,
                formula: None,
            };
            self.kernels.push(kernel);
            return Ok(None);
        }
        if line.is("formula") {
            let name = line.name()?;
            if self.known(&name).is_ok() {
                return Err(NameTaken(name).into());
            }
            let settings = settings(line)?;
            line.expect("gives")?;
            let mut names: Vec<String> = vec![];
            let written = formula::read(line, 0, &mut |line, _| {
                let name = line.name()?;
                Ok(names.iter().position(|n| *n == name).unwrap_or_else(|| {
                    names.push(name);
                    names.len() - 1
                }))
            })?;
            self.kernels.push(Kernel {
                name,
                source: "formula".to_string(),
                settings,
                formula: Some((names, written)),
            });
            return Ok(None);
        }
        let (own, here) = (line.is("own"), line.is("here"));
        if !own && !here && !line.is("memory") {
            let word = line.name()?;
            let close = close(&word, WORDS.into_iter());
            let expected = "a word that starts a line, or a kernel and `.`,";
            let kind = UnknownWord {
                word,
                expected,
                close,
            };
            return Err(kind.into());
        }
        let name = line.name()?;
        if self.value(&name).is_ok() {
            return Err(NameTaken(name).into());
        }
        let kinds = [
            Kind::Single,
            Kind::Whole,
            Kind::Half,
            Kind::Half4,
            Kind::Quarter,
            Kind::Quarter4,
            Kind::Eighth,
            Kind::Eighth4,
            Kind::Power,
        ];
        let kind = kinds
            .into_iter()
            .find(|k| line.is(k.name()))
            .ok_or_else(|| line.expected("the type of a value, for example `half`,"))?;
        let row = N::read(line)?;
        let place = if own {
            Place::Own
        } else {
            line.expect("x")?;
            let rows = N::read(line)?;
            if here {
                Place::Here { rows }
            } else {
                Place::Memory { rows }
            }
        };
        let below = line.is("below").then(|| N::read(line)).transpose()?;
        let scaled = if kind.is_scaled() {
            line.expect("scaled")?;
            line.expect("by")?;
            let powers = line.name()?;
            self.value(&powers)?;
            Some(powers)
        } else {
            None
        };
        self.values.push(Value {
            name,
            place,
            kind,
            row,
            below,
            scaled,
        });
        Ok(None)
    }

    /// Reads the lines of a schedule after what it already holds. `sizes` are the names that
    /// stand for a number.
    pub(crate) fn read(
        mut self,
        text: &str,
        all: Vec<Line>,
        sizes: &[&str],
    ) -> Result<Schedule<N>, Mistake> {
        // The steps being read, the innermost last, with the line of their `each`.
        let mut open: Vec<(Where, Step<N>)> = vec![];
        let last = all.last().map_or(start(), Line::whole_line);
        for mut line in all.iter().cloned() {
            let read = if !line.then(".") && line.is("end") {
                open.pop().map(|each| Some(each.1)).ok_or(LooseEnd.into())
            } else {
                match self.line(&mut line) {
                    Ok(Some(each @ Step::Each { .. })) => {
                        open.push((line.whole_line(), each));
                        Ok(None)
                    }
                    other => other,
                }
            };
            let step = read
                .and_then(|step| line.end().map(|_| step))
                .map_err(|wrong| line.mistake(wrong))?;
            match (step, open.last_mut()) {
                (Some(step), Some((_, Step::Each { steps, .. }))) => steps.push(step),
                (Some(step), _) => self.steps.push(step),
                (None, _) => {}
            }
        }
        if let Some((place, _)) = open.pop() {
            return Err(Mistake::new(text, place, EndlessEach));
        }
        // A piece has a row and a column.
        if self.asks.len() == 1 {
            let kind = Expected("a second `ask`, for the column,".to_string());
            return Err(Mistake::new(text, last, kind));
        }
        if self.groups.is_empty() {
            return Err(Mistake::new(text, last, NoGroups));
        }
        if let Some((name, kind)) = self.wrong_name(sizes) {
            let place = all.iter().find_map(|l| l.place_of(&name));
            return Err(Mistake::new(text, place.unwrap_or(last), kind));
        }
        Ok(self)
    }

    /// A name that nothing introduces, or one that stands for both a size and an index.
    fn wrong_name(&self, sizes: &[&str]) -> Option<(String, MistakeKind)> {
        let mut indexes: Vec<&str> = self.groups.iter().map(|g| g.0.as_str()).collect();
        indexes.extend(self.asks.iter().map(|a| a.0.as_str()));
        let (mut numbers, mut used) = (vec![], vec![]);
        self.groups.iter().for_each(|g| g.1.names(&mut numbers));
        self.asks.iter().for_each(|a| a.1.names(&mut used));
        for value in &self.values {
            value.row.names(&mut numbers);
            value.below.iter().for_each(|b| b.names(&mut numbers));
            if let Place::Memory { rows } | Place::Here { rows } = &value.place {
                rows.names(&mut numbers);
            }
        }
        for kernel in &self.kernels {
            let named = kernel
                .settings
                .values()
                .filter(|v| v.starts_with(|c: char| c.is_ascii_lowercase()));
            numbers.extend(named.map(String::as_str));
        }
        names(&self.steps, &mut indexes, &mut numbers, &mut used);
        for link in &self.links {
            let mut inside = vec![];
            link.at_row.names(&mut inside);
            link.at_column.names(&mut inside);
            used.extend(
                inside
                    .into_iter()
                    .filter(|n| !link.indexes.iter().any(|i| i == n)),
            );
        }
        if let Some(both) = indexes.iter().find(|i| sizes.contains(i)) {
            return Some((both.to_string(), NameTaken(both.to_string())));
        }
        let unknown = numbers.iter().find(|n| !sizes.contains(n));
        let unknown = unknown.or_else(|| {
            used.iter()
                .find(|n| !sizes.contains(n) && !indexes.contains(n))
        })?;
        Some((unknown.to_string(), UnknownName(unknown.to_string())))
    }
}

/// The indexes that the steps introduce, and the names in their sizes and their expressions.
fn names<'a, N: Size>(
    steps: &'a [Step<N>],
    indexes: &mut Vec<&'a str>,
    numbers: &mut Vec<&'a str>,
    used: &mut Vec<&'a str>,
) {
    for step in steps {
        match step {
            Step::Run { arguments, .. } => arguments.iter().for_each(|a| a.names(used)),
            Step::Each {
                index,
                from,
                to,
                by,
                steps,
            } => {
                indexes.push(index);
                [from, to, by].iter().for_each(|n| n.names(numbers));
                names(steps, indexes, numbers, used);
            }
            Step::Wait => {}
            Step::Needs { piece, .. } | Step::Gives(piece) => {
                [&piece.rows, &piece.columns]
                    .iter()
                    .for_each(|n| n.names(numbers));
                [&piece.row, &piece.column]
                    .iter()
                    .for_each(|e| e.names(used));
                if let Step::Needs { kept, .. } = step {
                    kept.columns.names(numbers);
                    kept.from.names(used);
                }
            }
        }
    }
}

impl Schedule {
    pub fn parse(text: &str) -> Result<Schedule, Mistake> {
        Schedule::default().read(text, lines(text, "schedule", READ)?, &[])
    }
}

/// Writes the language that `Schedule::parse` reads.
impl fmt::Display for Schedule {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "trognon schedule {}", READ[READ.len() - 1])?;
        for Kernel {
            name,
            source,
            settings,
            formula,
        } in &self.kernels
        {
            match formula {
                Some(_) => write!(f, "formula {name}")?,
                None => write!(f, "kernel {name} from {source}")?,
            }
            settings
                .iter()
                .try_for_each(|(key, value)| write!(f, " {key}={value}"))?;
            if let Some((names, formula)) = formula {
                write!(f, " gives {}", formula::write(formula, names))?;
            }
            writeln!(f)?;
        }
        for Value {
            name,
            place,
            kind,
            row,
            below,
            scaled,
        } in &self.values
        {
            let kind = kind.name();
            match place {
                Place::Memory { rows } => write!(f, "memory {name} {kind} {row} x {rows}")?,
                Place::Here { rows } => write!(f, "here {name} {kind} {row} x {rows}")?,
                Place::Own => write!(f, "own {name} {kind} {row}")?,
            }
            below.iter().try_for_each(|b| write!(f, " below {b}"))?;
            scaled
                .iter()
                .try_for_each(|s| write!(f, " scaled by {s}"))?;
            writeln!(f)?;
        }
        for Link {
            kernel,
            port,
            indexes,
            value,
            at_row,
            at_column,
            changes,
        } in &self.links
        {
            let arrow = if *changes { "->" } else { "=" };
            writeln!(
                f,
                "{kernel}.{port}({}) {arrow} {value}[{at_row}, {at_column}]",
                indexes.join(", ")
            )?;
        }
        write!(f, "groups")?;
        self.groups
            .iter()
            .try_for_each(|(index, count)| write!(f, " {index} {count}"))?;
        writeln!(f)?;
        self.asks
            .iter()
            .try_for_each(|(asked, alone)| writeln!(f, "ask {asked} = {alone}"))?;
        write_steps(&self.steps, "", f)
    }
}

fn write_steps(steps: &[Step], margin: &str, f: &mut fmt::Formatter) -> fmt::Result {
    for step in steps {
        write!(f, "{margin}")?;
        match step {
            Step::Run {
                kernel,
                part,
                arguments,
            } => {
                let arguments: Vec<_> = arguments.iter().map(Expression::to_string).collect();
                writeln!(
                    f,
                    "{}",
                    format!("{kernel}.{part} {}", arguments.join(", ")).trim_end()
                )?;
            }
            Step::Each {
                index,
                from,
                to,
                by,
                steps,
            } => {
                writeln!(f, "each {index} {from} {to} {by}")?;
                write_steps(steps, &format!("{margin}    "), f)?;
                writeln!(f, "{margin}end")?;
            }
            Step::Wait => writeln!(f, "wait")?,
            Step::Needs { piece, kept } => {
                writeln!(f, "needs {piece} keeps {} from {}", kept.columns, kept.from)?
            }
            Step::Gives(piece) => writeln!(f, "gives {piece}")?,
        }
    }
    Ok(())
}

impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Piece {
            value,
            row,
            column,
            rows,
            columns,
            spread,
        } = self;
        let turn = if *spread == Spread::Turn {
            " in turn"
        } else {
            ""
        };
        write!(f, "{value}[{row}, {column}] {rows} x {columns}{turn}")
    }
}
