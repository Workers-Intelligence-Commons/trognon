//! What someone wants calculated (ADR 0036). Nothing here names a kernel.
//!
//! Software builds a program with the functions of the C interface ([`crate::calls`]). The tests of
//! Trognon write theirs as texts, whose form nothing promises to keep (ADR 0049):
//!
//! ```text
//! trognon program 1
//! give streams half 3072 x 768              a value that comes from outside: type, numbers in a row, rows
//! give weights single 3 x 256
//! give scale half 3072 x 1
//! mixed = mix(streams, weights)             a value that nobody sees, whose sizes follow from the operation
//! want result = rms_norm(mixed, scale, floor = 0.000001)
//! ```
//!
//! `y = x / (1 + exp(-x))` is a formula, calculated on each number. Its values have the same size,
//! except that a single row serves for every row, and a single number in a row for the whole row.
//! A formula gives `half` numbers, or `single` ones with `single( )` around it. `quarter( )`,
//! `eighth( )` and `power( )` store the nearest number of their format instead (ADR 0047). The
//! lines after read the stored numbers.
//!
//! `give chosen whole 10 x 4 below 512` is a value of whole numbers, from 0 to 511, which say
//! places in other values. Operations and formulas can read a value in other ways than whole:
//!
//! ```text
//! x[8 to 24]                the numbers 8 to 23 of each row, counted from 0
//! x[chosen]                 of each row, the numbers at the places in the same row of `chosen`
//! x[rows chosen]            the rows at the places in `chosen`, which are taken row after row
//! x[rows chosen by 64]      the same, where a place counts for 64 rows that follow one another
//! x[rows repeated 5]        each row 5 times, one after the other
//! x[rows chosen][8 to 24]   both
//! ```
//!
//! When `x` has a single row, `x[chosen]` reads it for each row of `chosen`. When `chosen` has a
//! single row, its places serve for each row of `x`.
//!
//! `memory[rows places] = ...` puts each row of the result at its place in a value that comes from
//! outside. The other rows stay as they are, and the lines after it read the changed value. Two
//! places must not be the same. Trognon does not check it.
//!
//! `give right eighth 64 x 1024` is a value of numbers of 4 bits, and `quarter` stands for numbers
//! of 8 bits. Operations read them as `half` numbers. With `scaled by powers` at the end of the
//! line, each number is first multiplied by a power of two. `give powers power 2 x 1024`, on a line
//! before, holds one power for each group of 32 numbers that follow one another in a row. The number
//! of numbers in a row must then be a multiple of 32. Operations read `power` numbers as `single`
//! numbers.
//!
//! In a formula, `sum(x)` is the sum of all the numbers of each row of `x`.
//!
//! An operation or a formula can also stand in place of a value that an operation only reads, as
//! in `rms_norm(mix(streams, weights), scale, ...)`. `want mixed` asks for a value that already
//! has a name.
//!
//! A result can take the name, and the place, of a value that comes from outside. No line
//! after it can use the value that was there. An operation that changes a value gives the new
//! one under the same name, after its other results: `want y, state = linear_attention(..., state)`.
//! The lines after it read the new one.

use crate::{
    build::{At, Builder, Fault, Made, Taken, Target},
    formula::{self, DEEPEST},
    mistake::{Mistake, MistakeKind, MistakeKind::*, Side, close},
    operation::{Operation, Operations, Role, Shape, kind},
    schedule::{self, Kind},
    text::{Expression, Line, Sign, Sizes, Wrong, lines},
};
use std::{ops::Range, sync::Arc};

const READ: &[u32] = &[1];

/// A value of a program, by its number.
pub type Id = usize;

#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub name: String,
    pub kind: Kind,
    /// Numbers in a row.
    pub row: u32,
    pub rows: u32,
    /// Whole numbers are all below this one.
    pub below: Option<u32>,
    /// The name of the value that holds its powers of two, when it has some.
    pub scaled: Option<String>,
}

impl Value {
    pub fn shape(&self) -> Shape {
        (self.kind, self.row, self.rows, self.below)
    }

    /// The bytes that it takes in memory.
    pub fn bytes(&self) -> u64 {
        (self.row as u64 * self.rows as u64)
            .saturating_mul(self.kind.bits() as u64)
            .div_ceil(8)
    }
}

/// What an operation reads of a value, or where it puts its result, when it is not the whole
/// value from its start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct View {
    pub rows: Option<Rows>,
    pub columns: Option<Columns>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rows {
    /// The places are in this value. Each counts for `of` rows.
    Chosen {
        by: Id,
        of: u32,
    },
    Repeated(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Columns {
    Part { from: u32, count: u32 },
    Chosen(Id),
}

impl View {
    pub fn is_whole(&self) -> bool {
        *self == View::default()
    }

    /// The same where each value that holds places has another number.
    pub fn renumbered(&self, new: &dyn Fn(Id) -> Id) -> View {
        let rows = self.rows.map(|rows| match rows {
            Rows::Chosen { by, of } => Rows::Chosen { by: new(by), of },
            rows => rows,
        });
        let columns = self.columns.map(|columns| match columns {
            Columns::Chosen(by) => Columns::Chosen(new(by)),
            columns => columns,
        });
        View { rows, columns }
    }

    /// The values that hold its places.
    pub fn places(&self) -> impl Iterator<Item = Id> {
        let rows = match self.rows {
            Some(Rows::Chosen { by, .. }) => Some(by),
            _ => None,
        };
        let columns = match self.columns {
            Some(Columns::Chosen(by)) => Some(by),
            _ => None,
        };
        rows.into_iter().chain(columns)
    }
}

/// An operation on the values of a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub operation: Arc<Operation>,
    /// One for each port of the operation.
    pub values: Vec<Id>,
    /// How it reads or puts each of them.
    pub views: Vec<View>,
    /// The sizes that the values fix, and the numbers that the program gives.
    pub sizes: Sizes,
}

impl Applied {
    fn values(&self, without: Role) -> Vec<Id> {
        let ports = self.operation.ports.iter().zip(&self.values);
        ports
            .filter(|(p, _)| p.role != without)
            .map(|(_, v)| *v)
            .collect()
    }

    pub fn writes(&self) -> Vec<Id> {
        self.values(Role::Takes)
    }

    /// The values that say places are read too.
    pub fn reads(&self) -> Vec<Id> {
        let places = self.views.iter().flat_map(View::places);
        self.values(Role::Gives).into_iter().chain(places).collect()
    }

    /// Everything that it reads or writes.
    pub fn touches(&self) -> Vec<Id> {
        [self.reads(), self.writes()].concat()
    }

    /// Whether it reads or writes this value from its start to its end, and nowhere else.
    pub fn is_whole(&self, value: Id) -> bool {
        let mut all = self.values.iter().zip(&self.views);
        all.all(|(v, view)| *v != value || view.is_whole())
            && !self.views.iter().flat_map(View::places).any(|p| p == value)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Program {
    pub values: Vec<Value>,
    /// Each one comes after those it needs.
    pub operations: Vec<Applied>,
    /// The values that come from outside, in the order of the text.
    pub given: Vec<Id>,
    /// The values the program wants, which must be in memory at the end.
    pub results: Vec<Id>,
}

/// What is known while a program is read.
struct Reader<'a> {
    operations: &'a Operations,
    build: Builder,
    /// The values whose place a result took.
    replaced: Vec<Id>,
}

impl Program {
    pub fn parse(text: &str, operations: &Operations) -> Result<Program, Mistake> {
        let mut reader = Reader {
            operations,
            build: Builder::default(),
            replaced: vec![],
        };
        for mut line in lines(text, "program", READ)? {
            reader
                .line(&mut line)
                .and_then(|_| line.end())
                .map_err(|wrong| line.mistake(wrong))?;
        }
        reader
            .build
            .end()
            .map_err(|kind| Mistake::missing(text, kind))
    }

    pub fn named(&self, name: &str) -> Option<Id> {
        self.values.iter().position(|v| v.name == name)
    }

    /// The numbers in a row, and the rows, that an operation finds in a value.
    pub fn viewed(&self, value: Id, view: &View) -> [Option<u32>; 2] {
        let value = &self.values[value];
        let row = match view.columns {
            None => value.row,
            Some(Columns::Part { count, .. }) => count,
            Some(Columns::Chosen(by)) => self.values[by].row,
        };
        let rows = match view.rows {
            None => Some(value.rows),
            Some(Rows::Repeated(count)) => value.rows.checked_mul(count),
            Some(Rows::Chosen { by, of }) => {
                let by = &self.values[by];
                by.row.checked_mul(by.rows).and_then(|n| n.checked_mul(of))
            }
        };
        // A single row serves for every row of places.
        let rows = match view.columns {
            Some(Columns::Chosen(by)) if rows == Some(1) => Some(self.values[by].rows),
            _ => rows,
        };
        [Some(row), rows]
    }

    /// These values as a schedule describes them in memory, each once. The one that holds the powers
    /// of two of another comes before it.
    pub fn memory(&self, values: &[Id]) -> Vec<schedule::Value> {
        let mut found: Vec<schedule::Value> = vec![];
        for id in values {
            let value = &self.values[*id];
            let powers = value.scaled.as_deref().and_then(|p| self.named(p));
            for id in powers.into_iter().chain([*id]) {
                let value = &self.values[id];
                if found.iter().all(|v| v.name != value.name) {
                    found.push(schedule::Value {
                        name: value.name.clone(),
                        place: schedule::Place::Memory { rows: value.rows },
                        kind: value.kind,
                        row: value.row,
                        below: value.below,
                        scaled: value.scaled.clone(),
                    });
                }
            }
        }
        found
    }

    /// Where a number of the view is in the value.
    pub fn place(
        &self,
        value: Id,
        view: &View,
        row: &Expression,
        column: &Expression,
    ) -> [Expression; 2] {
        let number = Expression::Number;
        let pair = |a: &Expression, sign, b| Expression::pair(a.clone(), sign, b);
        let read = |by: Id, row, column| {
            Expression::Read(Box::new((self.values[by].name.clone(), row, column)))
        };
        let at_column = match view.columns {
            None => column.clone(),
            Some(Columns::Part { from, .. }) => pair(column, Sign::Plus, number(from)),
            Some(Columns::Chosen(by)) if self.values[by].rows == 1 => {
                read(by, number(0), column.clone())
            }
            Some(Columns::Chosen(by)) => read(by, row.clone(), column.clone()),
        };
        let single = View {
            columns: None,
            ..*view
        };
        let row = match view.columns {
            Some(Columns::Chosen(by))
                if self.values[by].rows > 1 && self.viewed(value, &single)[1] == Some(1) =>
            {
                &number(0)
            }
            _ => row,
        };
        let at_row = match view.rows {
            None => row.clone(),
            Some(Rows::Repeated(count)) => pair(row, Sign::Over, number(count)),
            Some(Rows::Chosen { by, of }) => {
                let (place, across) = (pair(row, Sign::Over, number(of)), self.values[by].row);
                let first = read(
                    by,
                    pair(&place, Sign::Over, number(across)),
                    pair(&place, Sign::Rest, number(across)),
                );
                let first = Expression::pair(first, Sign::Times, number(of));
                Expression::pair(first, Sign::Plus, pair(row, Sign::Rest, number(of)))
            }
        };
        [at_row, at_column]
    }

    /// The operations that give a value to another one, when nothing else ever needs it.
    pub fn passages(&self) -> Vec<Passage> {
        let mut found = vec![];
        for (from, operation) in self.operations.iter().enumerate() {
            for value in operation.writes() {
                let uses = |o: &Applied| o.touches().contains(&value);
                let users: Vec<_> = (0..self.operations.len())
                    .filter(|o| uses(&self.operations[*o]))
                    .collect();
                if let [a, b] = users[..]
                    && a == from
                    && !operation.reads().contains(&value)
                    && !self.operations[b].writes().contains(&value)
                    && operation.is_whole(value)
                    && self.operations[b].is_whole(value)
                    && !self.results.contains(&value)
                {
                    found.push(Passage { from, to: b, value });
                }
            }
        }
        found
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Passage {
    pub from: usize,
    pub to: usize,
    pub value: Id,
}

/// The name of a result, its words, and where it goes in a value that has this name.
type Named = (String, Range<usize>, View);

/// The values that an operation takes, and the words that say each of them.
type Words = Vec<Range<usize>>;

impl Reader<'_> {
    fn line(&mut self, line: &mut Line) -> Result<(), Wrong> {
        // `give` and `want` can also be names, before a sign.
        let word = |line: &Line| !["=", ",", "["].iter().any(|s| line.then(s));
        if word(line) && line.is("give") {
            return self.give(line);
        }
        let wanted = word(line) && line.is("want");
        let start = line.at();
        let mut names = vec![];
        loop {
            let at = line.at();
            let name = line.name()?;
            let view = if line.then_sign() && line.has("[") && !line.then("=") {
                self.target(line, &name, at)?
            } else {
                View::default()
            };
            names.push((name, at..line.at(), view));
            if !line.is(",") {
                break;
            }
        }
        if wanted && line.is_done() {
            for (name, words, _) in &names {
                let value = self.value(name).map_err(|k| line.wrong(words.clone(), k))?;
                self.build.want(value);
            }
            return Ok(());
        }
        if !wanted && names.len() == 1 && !line.then_sign() {
            let word = names.remove(0).0;
            let close = close(&word, ["give", "want"].into_iter());
            let kind = UnknownWord {
                word,
                expected: "`give`, `want`, or a name and `=`",
                close,
            };
            return Err(line.wrong(start..start + 1, kind));
        }
        line.expect("=")?;
        let (made, changed) = self.right(line, &names, wanted, 0)?;
        // What was changed is in memory whatever happens, so it is always a result.
        for id in made.into_iter().filter(|_| wanted).chain(changed) {
            self.build.want(id);
        }
        Ok(())
    }

    /// Reads a value that comes from outside, after the word `give`.
    fn give(&mut self, line: &mut Line) -> Result<(), Wrong> {
        let name = line.name()?;
        let words = line.at() - 1..line.at();
        if self.build.program.named(&name).is_some() {
            return Err(NameTaken(name).into());
        }
        let small = [Kind::Quarter, Kind::Eighth, Kind::Power];
        let kind = match small.into_iter().find(|k| line.is(k.name())) {
            Some(small) => small,
            None => kind(line).map_err(|_| {
                line.expected("`half`, `single`, `whole`, `quarter`, `eighth` or `power`")
            })?,
        };
        let from = line.at();
        let row = size(line)?;
        line.expect("x")?;
        let rows = size(line)?;
        let below = (kind == Kind::Whole).then(|| {
            line.expect("below")?;
            size(line)
        });
        let below = below.transpose()?;
        let can_be_scaled = matches!(kind, Kind::Quarter | Kind::Eighth);
        let scaled = if can_be_scaled && line.is("scaled") {
            Builder::can_share(row).map_err(|kind| line.wrong(from..from + 1, kind))?;
            line.expect("by")?;
            let words = line.at()..line.at() + 1;
            let powers = line.name()?;
            let id = self.value(&powers)?;
            let fits = self.build.can_scale((id, &powers), &name, [row, rows]);
            fits.map_err(|kind| line.wrong(words, kind))?;
            Some(powers)
        } else {
            None
        };
        let value = Value {
            name: name.clone(),
            kind,
            row,
            rows,
            below,
            scaled,
        };
        let given = self.build.give(value, &name);
        given.map_err(|kind| line.wrong(words, kind))?;
        Ok(())
    }

    fn value(&self, name: &str) -> Result<Id, MistakeKind> {
        let program = &self.build.program;
        match program.named(name) {
            Some(id) if self.replaced.contains(&id) => Err(Replaced(name.to_string())),
            Some(id) => Ok(id),
            None => {
                let known = program.values.iter().map(|v| v.name.as_str());
                Err(UnknownValue {
                    name: name.to_string(),
                    close: close(name, known.filter(|n| !n.is_empty())),
                })
            }
        }
    }

    /// Reads where a result goes in a value that comes from outside, when brackets come next.
    fn target(&self, line: &mut Line, name: &str, at: usize) -> Result<View, Wrong> {
        if !line.is("[") {
            return Ok(View::default());
        }
        let words = at..line.at() - 1;
        let id = self.value(name).map_err(|kind| line.wrong(words, kind))?;
        let from = line.at() - 1;
        let view = self.view(line, id, at, from)?;
        if !matches!((view.rows, view.columns), (Some(Rows::Chosen { .. }), None)) {
            let kind = Expected("the rows where the result goes, as in `[rows places]`,".into());
            return Err(line.wrong(from..line.at(), kind));
        }
        Ok(view)
    }

    /// Reads what comes in brackets after a value whose words start at `at`. The first bracket, if
    /// any, is at `from`, and can be read already.
    fn view(&self, line: &mut Line, id: Id, at: usize, from: usize) -> Result<View, Wrong> {
        let mut view = View::default();
        let value = (id, line.words(at..from));
        let mut open = line.at() > from;
        while open || line.is("[") {
            open = false;
            let start = line.at();
            let rows = line.then_name() && line.is("rows");
            if if rows {
                view.rows.is_some()
            } else {
                view.columns.is_some()
            } {
                let kind = Expected("one choice of rows and one of numbers".to_string());
                return Err(line.wrong(start..start + 1, kind));
            }
            if rows && !line.then("]") && !line.then("by") && line.is("repeated") {
                let count = size(line)?;
                line.expect("]")?;
                view.rows = Some(Rows::Repeated(count));
                continue;
            }
            if !rows && line.then_number() {
                let first = line.whole()?;
                line.expect("to")?;
                let to = line.whole()?;
                line.expect("]")?;
                let part = self.build.part(value, &mut view, first, to);
                part.map_err(|kind| line.wrong(at..line.at(), kind))?;
                continue;
            }
            let words = line.at()..line.at() + 1;
            let name = line.name()?;
            let by = self
                .value(&name)
                .map_err(|kind| line.wrong(words.clone(), kind))?;
            let of = if rows && line.is("by") {
                size(line)?
            } else {
                1
            };
            line.expect("]")?;
            let side = if rows { Side::Rows } else { Side::Row };
            let all = line.words(at..line.at());
            let chosen = self
                .build
                .choose(value, &mut view, side, (by, &name), of, all);
            chosen.map_err(|kind| line.wrong(words, kind))?;
        }
        let fits = self.build.can_see(value, &view, None);
        fits.map_err(|kind| line.wrong(at..line.at(), kind))?;
        Ok(view)
    }

    /// Reads an operation or a formula, up to the end of its part of the line. What it takes
    /// and gives is said at `call`.
    fn right(
        &mut self,
        line: &mut Line,
        names: &[Named],
        wanted: bool,
        depth: usize,
    ) -> Result<Made, Wrong> {
        let calls = line.then("(") || line.then(".");
        let word = |line: &Line| formula::WORDS.contains(&line.words(line.at()..line.at() + 1));
        if calls && !line.then_sign() && !word(line) && line.then_whole_call() {
            return self.call(line, names, wanted, depth);
        }
        self.formula(line, names, wanted, depth, false)
    }

    /// Reads a formula. Gives the sum of each row of it when `adds`, once `sum(` is read.
    fn formula(
        &mut self,
        line: &mut Line,
        names: &[Named],
        wanted: bool,
        depth: usize,
        adds: bool,
    ) -> Result<Made, Wrong> {
        let start = line.at();
        let kinds = formula::KINDS.into_iter();
        let stored = match !adds && line.then("(") {
            true => kinds.into_iter().find(|k| line.is(k.name())),
            false => None,
        };
        if stored.is_some() {
            line.expect("(")?;
        }
        let (mut taken, mut words): (Vec<Taken>, Words) = (vec![], vec![]);
        let formula = formula::read(line, depth, &mut |line, depth| {
            let at = line.at();
            let id = if line.then("(") && line.is("sum") {
                line.expect("(")?;
                self.formula(line, &[], false, depth + 1, true)?.0[0]
            } else if line.then("(") || line.then(".") {
                self.call(line, &[], false, depth + 1)?.0[0]
            } else {
                let value = line.name()?;
                self.value(&value)?
            };
            let view = self.view(line, id, at, line.at())?;
            let same = |t: &Taken| (t.id, t.view) == (id, view);
            Ok(taken.iter().position(same).unwrap_or_else(|| {
                let name = line.words(at..line.at()).to_string();
                taken.push(Taken { id, view, name });
                words.push(at..line.at());
                taken.len() - 1
            }))
        })?;
        if stored.is_some() || adds {
            line.expect(")")?;
        }
        let all = start..line.at();
        let kind = match adds {
            true => Kind::Single,
            false => stored.unwrap_or(Kind::Half),
        };
        let operation = self.build.formula(formula, &taken, kind, adds);
        let operation = operation.map_err(|fault| wrong(line, fault, &all, &words, names))?;
        let all = [all.clone(), all];
        let sizes = Sizes::new();
        self.apply(line, operation, sizes, (&taken, &words), all, names, wanted)
    }

    /// Reads an operation and what it takes. Its results get these names, or none when it
    /// stands in place of a value. Gives what it made, then what it changed.
    fn call(
        &mut self,
        line: &mut Line,
        names: &[Named],
        wanted: bool,
        depth: usize,
    ) -> Result<Made, Wrong> {
        let start = line.at();
        let name = line.operation()?;
        let title = start..line.at();
        let operation = match self.operations.get(&name) {
            Some(operation) => operation.clone(),
            None => {
                let known = self.operations.keys().map(String::as_str);
                let close = close(&name, known.chain(formula::WORDS));
                return Err(line.wrong(title, UnknownOperation { name, close }));
            }
        };
        if depth == DEEPEST {
            return Err(line.wrong(title, TooDeep));
        }
        line.expect("(")?;
        let (mut taken, mut words): (Vec<Taken>, Words) = (vec![], vec![]);
        let mut numbers = Sizes::new();
        while !line.is(")") {
            if !(taken.is_empty() && numbers.is_empty()) && !line.is(",") {
                return Err(line.expected("`,` or `)`"));
            }
            let at = line.at();
            if line.then("=") {
                let number = line.name()?;
                if !operation.numbers.iter().any(|n| n.0 == number) {
                    let numbers = operation.numbers.iter().map(|n| n.0.clone()).collect();
                    return Err(UnknownNumber {
                        operation: name,
                        name: number,
                        numbers,
                    }
                    .into());
                }
                if numbers.contains_key(&number) {
                    return Err(GivenTwice(number).into());
                }
                line.expect("=")?;
                numbers.insert(number, line.number()?);
            } else {
                let calls = line.then("(") || line.then(".");
                let word = formula::WORDS.contains(&line.words(at..at + 1));
                let (id, view) = if !line.then_operand() || calls && word {
                    let id = self.right(line, &[], false, depth + 1)?.0[0];
                    (id, View::default())
                } else {
                    let id = if calls {
                        self.call(line, &[], false, depth + 1)?.0[0]
                    } else {
                        let value = line.name()?;
                        self.value(&value)?
                    };
                    (id, self.view(line, id, at, line.at())?)
                };
                let name = line.words(at..line.at()).to_string();
                taken.push(Taken { id, view, name });
                words.push(at..line.at());
            }
        }
        let all = start..line.at();
        let takes = operation.ports.iter().filter(|p| p.role != Role::Gives);
        let takes: Vec<String> = takes.map(|p| p.name.clone()).collect();
        if takes.len() != taken.len() {
            let kind = WrongCount {
                operation: name,
                takes,
                found: taken.len(),
            };
            return Err(line.wrong(all, kind));
        }
        for (number, usual) in &operation.numbers {
            if numbers.contains_key(number) {
                continue;
            }
            let Some(usual) = usual else {
                let kind = MissingNumber {
                    operation: name,
                    name: number.clone(),
                };
                return Err(line.wrong(all, kind));
            };
            numbers.insert(number.clone(), usual.clone());
        }
        let sizes = self.build.fit(&operation, &taken, &numbers);
        let sizes = sizes.map_err(|fault| wrong(line, fault, &all, &words, names))?;
        let all = [title, all];
        self.apply(line, operation, sizes, (&taken, &words), all, names, wanted)
    }

    /// Adds an operation that suits these values, once its results have the right names. `title`
    /// is where its name is, and `all` holds it whole.
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &mut self,
        line: &Line,
        operation: Arc<Operation>,
        sizes: Sizes,
        (taken, words): (&[Taken], &Words),
        [title, all]: [Range<usize>; 2],
        names: &[Named],
        wanted: bool,
    ) -> Result<Made, Wrong> {
        let takes = operation.ports.iter().filter(|p| p.role != Role::Gives);
        let changes = takes.zip(taken).filter(|(p, _)| p.role == Role::Changes);
        let changes: Vec<&Taken> = changes.map(|c| c.1).collect();
        let gives = operation.with(Role::Gives).map(|p| p.1.name.clone());
        let gives: Vec<String> = gives.collect();
        let right = if names.is_empty() {
            (gives.len(), changes.len()) == (1, 0)
        } else {
            names.len() == gives.len() + changes.len()
        };
        if !right {
            let changed = changes.iter().map(|t| t.name.clone());
            let kind = WrongResults {
                operation: operation.name.clone(),
                gives: gives.into_iter().chain(changed).collect(),
                found: names.len(),
            };
            let words = match names {
                [] => title,
                [first, ..] => first.1.start..names[names.len() - 1].1.end,
            };
            return Err(line.wrong(words, kind));
        }
        let (given, kept) = names.split_at(names.len().min(gives.len()));
        for (value, given) in changes.iter().zip(kept) {
            let name = &self.build.program.values[value.id].name;
            let whole = value.view.is_whole() && given.2.is_whole();
            if name.is_empty() || *name != given.0 || !whole {
                let kind = ChangedName {
                    operation: operation.name.clone(),
                    name: value.name.clone(),
                };
                return Err(line.wrong(given.1.clone(), kind));
            }
        }
        // The values whose place a result takes.
        let mut replaced = vec![];
        let mut targets = vec![];
        for (name, words, view) in given {
            targets.push(match self.build.program.named(name) {
                None => Target::New(name.clone()),
                Some(id) => {
                    let whole = view.is_whole();
                    let is_free = self.build.program.given.contains(&id)
                        && !self.replaced.contains(&id)
                        && !(whole && self.build.is_changed(id));
                    if !is_free || whole && !wanted {
                        return Err(line.wrong(words.clone(), NameTaken(name.clone())));
                    }
                    replaced.extend(whole.then_some(id));
                    Target::In(id, *view, name.clone())
                }
            });
        }
        targets.resize(gives.len(), Target::New(String::new()));
        let made = self.build.apply(operation, sizes, taken, &targets);
        let (results, mut changed) =
            made.map_err(|fault| wrong(line, fault, &all, words, names))?;
        changed.retain(|id| !replaced.contains(id));
        self.replaced.extend(replaced);
        Ok((results, changed))
    }
}

/// The same mistake on the words that it is about.
fn wrong(line: &Line, fault: Fault, all: &Range<usize>, taken: &Words, names: &[Named]) -> Wrong {
    let words = match fault.at {
        At::All => all,
        At::Taken(i) => &taken[i],
        At::Result(i) => names.get(i).map_or(all, |n| &n.1),
    };
    line.wrong(words.clone(), fault.kind)
}

/// A size that someone gives, which is never zero.
fn size(line: &mut Line) -> Result<u32, Wrong> {
    match line.whole()? {
        0 => Err(Expected("a number above 0".to_string()).into()),
        size => Ok(size),
    }
}
