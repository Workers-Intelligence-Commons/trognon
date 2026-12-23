//! What someone wants calculated, as a text (ADR 0036). Nothing here names a kernel.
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
    formula::{self, DEEPEST},
    mistake::{Misfit, Mistake, MistakeKind, MistakeKind::*, Place, Side, close},
    operation::{Operation, Operations, Own, Port, Role, Shape, Unfit, kind},
    schedule::{self, Kind, SHARED},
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
    /// Where the text first names each value.
    pub places: Vec<Place>,
}

/// What is known while a program is read.
struct Reader<'a> {
    operations: &'a Operations,
    program: Program,
    /// The values whose place a result took.
    replaced: Vec<Id>,
    /// The values that an operation changed. Their names now stand for what it left there.
    changed: Vec<Id>,
}

impl Program {
    pub fn parse(text: &str, operations: &Operations) -> Result<Program, Mistake> {
        let mut reader = Reader {
            operations,
            program: Program::default(),
            replaced: vec![],
            changed: vec![],
        };
        for mut line in lines(text, "program", READ)? {
            reader
                .line(&mut line)
                .and_then(|_| line.end())
                .map_err(|wrong| line.mistake(wrong))?;
        }
        let mut program = reader.program;
        if program.results.is_empty() {
            return Err(Mistake::missing(text, NothingWanted));
        }
        // The values without a name get one that the program does not use.
        let mut next = 0;
        for id in 0..program.values.len() {
            while program.values[id].name.is_empty() {
                let name = format!("unnamed_{next}");
                next += 1;
                if program.named(&name).is_none() {
                    program.values[id].name = name;
                }
            }
        }
        Ok(program)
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

/// A value that an operation takes, how it reads it, and the words that say so.
type Taken = (Id, View, Range<usize>);

impl Reader<'_> {
    fn line(&mut self, line: &mut Line) -> Result<(), Wrong> {
        // `give` and `want` can also be names, before a sign.
        let word = |line: &Line| !["=", ",", "["].iter().any(|s| line.then(s));
        if word(line) && line.is("give") {
            let name = line.name()?;
            let place = line.place(line.at() - 1..line.at());
            if self.program.named(&name).is_some() {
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
                if !row.is_multiple_of(SHARED) {
                    let many = Expected(format!("a row whose length is a multiple of {SHARED}"));
                    return Err(line.wrong(from..from + 1, many));
                }
                Some(self.powers(line, &name, [row, rows])?)
            } else {
                None
            };
            self.program.given.push(self.program.values.len());
            self.add(
                Value {
                    name,
                    kind,
                    row,
                    rows,
                    below,
                    scaled,
                },
                place,
            );
            return Ok(());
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
                self.want(value);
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
            self.want(id);
        }
        Ok(())
    }

    /// The name after `scaled by`, once its value is known to hold one power of two for each group
    /// of [`SHARED`] numbers that follow one another in a row.
    fn powers(&self, line: &mut Line, name: &str, [row, rows]: [u32; 2]) -> Result<String, Wrong> {
        line.expect("by")?;
        let words = line.at()..line.at() + 1;
        let powers = line.name()?;
        let id = self.value(&powers)?;
        let value = &self.program.values[id];
        let operation = "scaled by".to_string();
        if value.kind != Kind::Power {
            let kind = WrongType {
                operation,
                value: powers,
                found: value.kind,
                needed: Kind::Power,
            };
            return Err(line.wrong(words, kind));
        }
        for (side, found, needed, from) in [
            (Side::Row, value.row, row / SHARED, row),
            (Side::Rows, value.rows, rows, rows),
        ] {
            if found != needed {
                let size = Misfit {
                    value: powers,
                    inside: false,
                    side,
                    found,
                    needed: Some(needed),
                    formula: (needed != from).then(|| format!("{from} / {SHARED}")),
                    because: vec![(name.to_string(), side, from)],
                };
                return Err(line.wrong(words, WrongSize { operation, size }));
            }
        }
        // What reads the scaled value also reads its powers, but does not name them. So powers that
        // change could be read too early or too late.
        if !self.program.given.contains(&id) || self.changed.contains(&id) {
            let what = "a value that comes from outside and that no line changes";
            return Err(line.wrong(words, Expected(what.to_string())));
        }
        Ok(powers)
    }

    fn add(&mut self, value: Value, place: Place) -> Id {
        self.program.values.push(value);
        self.program.places.push(place);
        self.program.values.len() - 1
    }

    fn want(&mut self, value: Id) {
        if !self.program.results.contains(&value) {
            self.program.results.push(value);
        }
    }

    fn value(&self, name: &str) -> Result<Id, MistakeKind> {
        match self.program.named(name) {
            Some(id) if self.replaced.contains(&id) => Err(Replaced(name.to_string())),
            Some(id) => Ok(id),
            None => {
                let known = self.program.values.iter().map(|v| v.name.as_str());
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
        let value = &self.program.values[id];
        let named = line.words(at..from).to_string();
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
                if first >= to || to > value.row {
                    let row = value.row;
                    return Err(line.wrong(at..line.at(), WrongPart { name: named, row }));
                }
                let count = to - first;
                view.columns = Some(Columns::Part { from: first, count });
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
            let places = &self.program.values[by];
            let operation = line.words(at..line.at()).to_string();
            let Some(below) = places.below else {
                let kind = WrongType {
                    operation,
                    value: name,
                    found: places.kind,
                    needed: Kind::Whole,
                };
                return Err(line.wrong(words, kind));
            };
            let (side, count) = match rows {
                true => (Side::Rows, value.rows),
                false => (Side::Row, value.row),
            };
            if below > count / of || (rows && !count.is_multiple_of(of)) {
                let size = Misfit {
                    value: name,
                    inside: false,
                    side: Side::Below,
                    found: below,
                    needed: count.is_multiple_of(of).then_some(count / of),
                    formula: (of > 1).then(|| format!("{count} / {of}")),
                    because: vec![(named, side, count)],
                };
                return Err(line.wrong(words, WrongSize { operation, size }));
            }
            if rows {
                view.rows = Some(Rows::Chosen { by, of });
            } else {
                view.columns = Some(Columns::Chosen(by));
            }
        }
        let [_, rows] = self.program.viewed(id, &view);
        let words = at..line.at();
        let Some(rows) = rows else {
            return Err(line.wrong(words, TooLarge(format!("the size of `{named}`"))));
        };
        if let Some(Columns::Chosen(by)) = view.columns {
            let places = &self.program.values[by];
            if places.rows != 1 && places.rows != rows {
                let first = (named, value.row, rows);
                let other = (places.name.clone(), places.row, places.rows);
                return Err(line.wrong(words, Uneven { first, other }));
            }
        }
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
    ) -> Result<(Vec<Id>, Vec<Id>), Wrong> {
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
    ) -> Result<(Vec<Id>, Vec<Id>), Wrong> {
        let start = line.at();
        let kinds = formula::KINDS.into_iter();
        let stored = match !adds && line.then("(") {
            true => kinds.into_iter().find(|k| line.is(k.name())),
            false => None,
        };
        if stored.is_some() {
            line.expect("(")?;
        }
        let mut taken: Vec<Taken> = vec![];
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
            let named = line.words(at..line.at()).to_string();
            if self.program.values[id].kind == Kind::Whole {
                return Err(line.wrong(at..line.at(), WholeNumbers(named)));
            }
            let view = self.view(line, id, at, line.at())?;
            let same = |t: &Taken| (t.0, t.1) == (id, view);
            Ok(taken.iter().position(same).unwrap_or_else(|| {
                taken.push((id, view, at..line.at()));
                taken.len() - 1
            }))
        })?;
        if stored.is_some() || adds {
            line.expect(")")?;
        }
        let all = start..line.at();
        if taken.is_empty() {
            let kind = Expected("a value, or a formula that holds one,".to_string());
            return Err(line.wrong(all, kind));
        }
        // The first value that has more than one number in a row, or more than one row.
        let size = |i: usize, rows: bool| {
            self.program.viewed(taken[i].0, &taken[i].1)[rows as usize].expect("a size that fits")
        };
        let mut result = [1, 1];
        for (rows, result) in [false, true].into_iter().zip(&mut result) {
            let Some(first) = (0..taken.len()).find(|i| size(*i, rows) > 1) else {
                continue;
            };
            *result = size(first, rows);
            let other = (0..taken.len()).find(|i| ![1, *result].contains(&size(*i, rows)));
            if let Some(other) = other {
                let whole = |i: usize| {
                    let name = line.words(taken[i].2.clone()).to_string();
                    (name, size(i, false), size(i, true))
                };
                let (first, other) = (whole(first), whole(other));
                let words = taken.iter().find(|t| line.words(t.2.clone()) == other.0);
                return Err(line.wrong(words.unwrap().2.clone(), Uneven { first, other }));
            }
        }
        let added = adds.then_some(result[0]);
        if adds {
            result[0] = 1;
        }
        let port = |name: String, role, kind, [row, rows]: [u32; 2], below: Option<u32>| Port {
            name,
            role,
            kind,
            row: Expression::Number(row),
            rows: Expression::Number(rows),
            below: below.map(Expression::Number),
        };
        let values = taken.iter().enumerate().map(|(i, (id, ..))| {
            let name = format!("in_{i}");
            let size = [size(i, false), size(i, true)];
            let value = &self.program.values[*id];
            port(name, Role::Takes, value.kind.read_as(), size, value.below)
        });
        let mut ports: Vec<Port> = values.collect();
        let kind = match adds {
            true => Kind::Single,
            false => stored.unwrap_or(Kind::Half),
        };
        ports.push(port("result".to_string(), Role::Gives, kind, result, None));
        let operation = Operation {
            name: if adds { "sum" } else { "formula" }.to_string(),
            ports,
            numbers: vec![],
            sizes: vec![],
            formula: Some(Own { formula, added }),
        };
        let words = [all.clone(), all];
        let operation = Arc::new(operation);
        self.apply(line, operation, Sizes::new(), &taken, words, names, wanted)
    }

    /// Reads an operation and what it takes. Its results get these names, or none when it
    /// stands in place of a value. Gives what it made, then what it changed.
    fn call(
        &mut self,
        line: &mut Line,
        names: &[Named],
        wanted: bool,
        depth: usize,
    ) -> Result<(Vec<Id>, Vec<Id>), Wrong> {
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
        // Each value that it takes, with its words.
        let mut taken: Vec<Taken> = vec![];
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
                taken.push((id, view, at..line.at()));
            }
        }
        let all = start..line.at();
        let takes: Vec<&Port> = operation
            .ports
            .iter()
            .filter(|p| p.role != Role::Gives)
            .collect();
        if takes.len() != taken.len() {
            let kind = WrongCount {
                operation: name,
                takes: takes.iter().map(|p| p.name.clone()).collect(),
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
        let sizes = self.fit(line, &operation, &takes, &taken, &numbers)?;
        drop(takes);
        self.apply(line, operation, sizes, &taken, [title, all], names, wanted)
    }

    /// Adds an operation that suits these values, and its results. `words` are its name, then
    /// all of it.
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &mut self,
        line: &Line,
        operation: Arc<Operation>,
        sizes: Sizes,
        taken: &[Taken],
        [title, all]: [Range<usize>; 2],
        names: &[Named],
        wanted: bool,
    ) -> Result<(Vec<Id>, Vec<Id>), Wrong> {
        let name = operation.name.clone();
        let takes: Vec<&Port> = operation
            .ports
            .iter()
            .filter(|p| p.role != Role::Gives)
            .collect();
        let gives: Vec<&Port> = operation.with(Role::Gives).map(|p| p.1).collect();
        let changes: Vec<usize> = (0..takes.len())
            .filter(|t| takes[*t].role == Role::Changes)
            .collect();
        let right = if names.is_empty() {
            (gives.len(), changes.len()) == (1, 0)
        } else {
            names.len() == gives.len() + changes.len()
        };
        if !right {
            let changed = changes
                .iter()
                .map(|t| line.words(taken[*t].2.clone()).to_string());
            let kind = WrongResults {
                operation: name,
                gives: gives
                    .iter()
                    .map(|p| p.name.clone())
                    .chain(changed)
                    .collect(),
                found: names.len(),
            };
            let words = match names {
                [] => title,
                [first, ..] => first.1.start..names[names.len() - 1].1.end,
            };
            return Err(line.wrong(words, kind));
        }
        let ids: Vec<Id> = taken.iter().map(|t| t.0).collect();
        // Before the results, whose names can also be wrong.
        for (taken_at, given) in changes.iter().zip(&names[names.len().min(gives.len())..]) {
            let value = self.program.values[ids[*taken_at]].name.clone();
            let whole = taken[*taken_at].1.is_whole() && given.2.is_whole();
            if value.is_empty() || value != given.0 || !whole {
                let kind = ChangedName {
                    operation: name,
                    name: line.words(taken[*taken_at].2.clone()).to_string(),
                };
                return Err(line.wrong(given.1.clone(), kind));
            }
            let id = ids[*taken_at];
            let uses = |t: &Taken| t.0 == id || t.1.places().any(|p| p == id);
            if let Some(again) = (0..ids.len()).filter(|i| uses(&taken[*i])).nth(1) {
                let kind = ChangedTwice {
                    operation: name,
                    name: value,
                };
                return Err(line.wrong(taken[again].2.clone(), kind));
            }
        }
        let mut results = vec![];
        let mut changed: Vec<Id> = changes.iter().map(|t| ids[*t]).collect();
        let mut targets = vec![];
        for (i, port) in gives.iter().enumerate() {
            let (name, words, target) =
                names
                    .get(i)
                    .cloned()
                    .unwrap_or((String::new(), all.clone(), View::default()));
            targets.push(target);
            let size = |size: &Expression| {
                let large = || TooLarge(format!("the size of `{}`", port.name));
                size.size(&sizes)
                    .ok_or_else(|| line.wrong(all.clone(), large()))
            };
            let value = Value {
                name,
                kind: port.kind,
                row: size(&port.row)?,
                rows: size(&port.rows)?,
                below: port.below.as_ref().map(size).transpose()?,
                scaled: None,
            };
            if value.row == 0 || value.rows == 0 {
                return Err(line.wrong(all.clone(), Empty(port.name.clone())));
            }
            let place = line.place(words.clone());
            // A formula reads each number before it writes it, unless it reads other numbers of
            // the value too.
            let in_place =
                |t: &&Taken| operation.formula.is_some() && t.1.is_whole() && target.is_whole();
            let read = taken.iter().filter(|t| !in_place(t)).map(|t| t.0);
            let places = taken.iter().flat_map(|t| t.1.places());
            let read: Vec<Id> = read.chain(places).collect();
            if !target.is_whole() {
                let id = self.put(value, &target, &read);
                let id = id.map_err(|kind| line.wrong(words, kind))?;
                results.push(id);
                changed.push(id);
                continue;
            }
            let result = self.result(value, place, &read, wanted);
            results.push(result.map_err(|kind| line.wrong(words, kind))?);
        }
        self.changed.extend(&changed);
        let (mut read, mut made) = (ids.into_iter(), results.iter().copied());
        let ports = operation.ports.iter();
        let values = ports
            .map(|p| {
                if p.role == Role::Gives {
                    made.next()
                } else {
                    read.next()
                }
                .unwrap()
            })
            .collect();
        let (mut taken, mut targets) = (taken.iter().map(|t| t.1), targets.into_iter());
        let views = operation.ports.iter().map(|p| match p.role {
            Role::Gives => targets.next().unwrap(),
            _ => taken.next().unwrap(),
        });
        let views = views.collect();
        self.program.operations.push(Applied {
            operation,
            values,
            views,
            sizes,
        });
        Ok((results, changed))
    }

    /// The sizes of an operation on these values, or what does not suit it.
    fn fit(
        &self,
        line: &Line,
        operation: &Operation,
        takes: &[&Port],
        taken: &[Taken],
        numbers: &Sizes,
    ) -> Result<Sizes, Wrong> {
        let given: Vec<_> = takes
            .iter()
            .zip(taken)
            .map(|(port, (id, view, words))| {
                let (kind, _, _, below) = self.program.values[*id].shape();
                let [row, rows] = self.program.viewed(*id, view);
                let size = "a size that fits";
                let shape = (kind, row.expect(size), rows.expect(size), below);
                (*port, (line.words(words.clone()), shape))
            })
            .collect();
        operation.fit(&given, numbers).map_err(|unfit| {
            let operation = operation.name.clone();
            let (port, kind) = match unfit {
                Unfit::Size { port, size } => (port, WrongSize { operation, size }),
                Unfit::Type { port } => {
                    let (needs, (name, (found, ..))) = &given[port];
                    let kind = WrongType {
                        operation,
                        value: name.to_string(),
                        found: *found,
                        needed: needs.kind,
                    };
                    (port, kind)
                }
            };
            line.wrong(taken[port].2.clone(), kind)
        })
    }

    /// The powers of another value cannot change.
    fn scales_nothing(&self, name: &str) -> Result<(), MistakeKind> {
        let mut values = self.program.values.iter();
        match values.find(|v| v.scaled.as_deref() == Some(name)) {
            Some(scaled) => Err(Expected(format!(
                "a value that does not scale `{}` in the place of `{name}`",
                scaled.name
            ))),
            None => Ok(()),
        }
    }

    /// The value where the rows of a result go, which comes from outside.
    fn put(&mut self, result: Value, view: &View, taken: &[Id]) -> Result<Id, MistakeKind> {
        let id = self.value(&result.name)?;
        if !self.program.given.contains(&id) {
            return Err(NameTaken(result.name));
        }
        if taken.contains(&id) {
            return Err(Overwritten(result.name));
        }
        self.scales_nothing(&result.name)?;
        let before = &self.program.values[id];
        // Trognon does not divide a result by powers, so it cannot go in a value that has some.
        if before.scaled.is_some() {
            let what = format!(
                "a value without `scaled by` in the place of `{}`",
                before.name
            );
            return Err(Expected(what));
        }
        let [row, rows] = self
            .program
            .viewed(id, view)
            .map(|n| n.expect("a size that fits"));
        let found = (before.kind, row, rows, before.below);
        if found != result.shape() {
            return Err(OtherRows {
                name: result.name.clone(),
                found,
                needed: result.shape(),
            });
        }
        Ok(id)
    }

    /// The place of a result: a new one, or the one of a value that comes from outside.
    fn result(
        &mut self,
        value: Value,
        place: Place,
        taken: &[Id],
        wanted: bool,
    ) -> Result<Id, MistakeKind> {
        let same = if value.name.is_empty() {
            None
        } else {
            self.program.named(&value.name)
        };
        let Some(id) = same else {
            return Ok(self.add(value, place));
        };
        let is_free = self.program.given.contains(&id)
            && !self.replaced.contains(&id)
            && !self.changed.contains(&id);
        if !wanted || !is_free {
            return Err(NameTaken(value.name));
        }
        if taken.contains(&id) {
            return Err(Overwritten(value.name));
        }
        self.scales_nothing(&value.name)?;
        let before = &self.program.values[id];
        if *before != value {
            return Err(OtherPlace {
                found: before.shape(),
                needed: value.shape(),
                name: value.name,
            });
        }
        self.replaced.push(id);
        Ok(id)
    }
}

/// A size that someone gives, which is never zero.
fn size(line: &mut Line) -> Result<u32, Wrong> {
    match line.whole()? {
        0 => Err(Expected("a number above 0".to_string()).into()),
        size => Ok(size),
    }
}
