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
//! In a formula, `x[8 to 24]` is the part of each row that holds the numbers 8 to 23, counted
//! from 0. A formula gives `half` numbers, or `single` ones with `single( )` around it.
//!
//! `give chosen whole 10 x 4 below 512` is a value of whole numbers, from 0 to 511, which say
//! places in other values. In a formula, each row of `x[chosen]` holds the numbers of the same row
//! of `x` that are at the places in this row of `chosen`.
//!
//! `give right eighth 16 x 49152 scaled by powers` is a value of numbers of 4 bits, and `quarter`
//! stands for numbers of 8 bits. `give powers power 16 x 1536`, on a line before, holds one power
//! of two for each group of 32 numbers that follow one another in a column. An operation or a
//! formula that reads `half` numbers can read such a value. Each number is then multiplied by its
//! power, which gives a `half` number. The number of rows is a multiple of 32.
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
    operation::{Operation, Operations, Own, PLACE, Port, Role, Shape, Unfit, kind},
    schedule::{Kind, SHARED},
    text::{Expression, Line, Sizes, Wrong, lines},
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
    /// The name of the value that holds its powers of two, when it needs some.
    pub scaled: Option<String>,
}

impl Value {
    pub fn shape(&self) -> Shape {
        (self.kind, self.row, self.rows, self.below)
    }
}

/// An operation on the values of a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub operation: Arc<Operation>,
    /// One for each port of the operation.
    pub values: Vec<Id>,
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

    pub fn reads(&self) -> Vec<Id> {
        self.values(Role::Gives)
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

    /// The operations that give a value to another one, when nothing else ever needs it.
    pub fn passages(&self) -> Vec<Passage> {
        let mut found = vec![];
        for (from, operation) in self.operations.iter().enumerate() {
            for value in operation.writes() {
                let uses = |o: &Applied| o.values.contains(&value);
                let users: Vec<_> = (0..self.operations.len())
                    .filter(|o| uses(&self.operations[*o]))
                    .collect();
                if let [a, b] = users[..]
                    && a == from
                    && !operation.reads().contains(&value)
                    && !self.operations[b].writes().contains(&value)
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

impl Reader<'_> {
    fn line(&mut self, line: &mut Line) -> Result<(), Wrong> {
        // `give` and `want` can also be names, before a sign.
        let word = |line: &Line| !line.then("=") && !line.then(",");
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
            let scaled = if kind.is_scaled() {
                if !rows.is_multiple_of(SHARED) {
                    let many = Expected(format!("a number of rows that is a multiple of {SHARED}"));
                    return Err(line.wrong(from + 2..from + 3, many));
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
            names.push((line.name()?, at..at + 1));
            if !line.is(",") {
                break;
            }
        }
        if wanted && line.is_done() {
            for (name, words) in &names {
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
    /// of [`SHARED`] numbers in a column.
    fn powers(&self, line: &mut Line, name: &str, [row, rows]: [u32; 2]) -> Result<String, Wrong> {
        line.expect("scaled")?;
        line.expect("by")?;
        let words = line.at()..line.at() + 1;
        let powers = line.name()?;
        let value = &self.program.values[self.value(&powers)?];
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
            (Side::Row, value.row, row, row),
            (Side::Rows, value.rows, rows / SHARED, rows),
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

    /// Reads an operation or a formula, up to the end of its part of the line. What it takes
    /// and gives is said at `call`.
    fn right(
        &mut self,
        line: &mut Line,
        names: &[(String, Range<usize>)],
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
        names: &[(String, Range<usize>)],
        wanted: bool,
        depth: usize,
        adds: bool,
    ) -> Result<(Vec<Id>, Vec<Id>), Wrong> {
        let start = line.at();
        let single = !adds && line.then("(") && line.is("single");
        if single {
            line.expect("(")?;
        }
        let mut taken: Vec<(Id, Range<usize>)> = vec![];
        // Of each value, the first number of a row that is read, and how many.
        let mut parts: Vec<(u32, u32)> = vec![];
        // The value that says which numbers are read instead, with its words.
        let mut places: Vec<Option<(Id, Range<usize>)>> = vec![];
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
            let row = self.program.values[id].row;
            let mut part = (0, row);
            let mut place = None;
            let named = line.words(at..line.at()).to_string();
            if self.program.values[id].kind == Kind::Whole {
                return Err(line.wrong(at..line.at(), WholeNumbers(named)));
            }
            if self.program.values[id].kind == Kind::Power {
                return Err(line.wrong(at..line.at(), Powers(named)));
            }
            if line.is("[") && !line.then_number() {
                let from = line.at();
                let name = line.name()?;
                let chosen = self.value(&name)?;
                let words = from..line.at();
                line.expect("]")?;
                let value = &self.program.values[chosen];
                let Some(below) = value.below else {
                    let kind = WrongType {
                        operation: line.words(at..line.at()).to_string(),
                        value: name,
                        found: value.kind,
                        needed: Kind::Whole,
                    };
                    return Err(line.wrong(words, kind));
                };
                if below > row {
                    let size = Misfit {
                        value: name,
                        inside: false,
                        side: Side::Below,
                        found: below,
                        needed: Some(row),
                        formula: None,
                        because: vec![(named, Side::Row, row)],
                    };
                    let operation = "formula".to_string();
                    return Err(line.wrong(words, WrongSize { operation, size }));
                }
                part = (0, value.row);
                place = Some((chosen, words));
            } else if line.words(line.at() - 1..line.at()) == "[" {
                let from = line.whole()?;
                line.expect("to")?;
                let to = line.whole()?;
                line.expect("]")?;
                if from >= to || to > row {
                    let words = at..line.at();
                    return Err(line.wrong(words, WrongPart { name: named, row }));
                }
                part = (from, to - from);
            }
            let chosen = |p: &Option<(Id, Range<usize>)>| p.as_ref().map(|p| p.0);
            let same = |i: &usize| {
                (taken[*i].0, parts[*i], chosen(&places[*i])) == (id, part, chosen(&place))
            };
            Ok((0..taken.len()).find(same).unwrap_or_else(|| {
                taken.push((id, at..line.at()));
                parts.push(part);
                places.push(place);
                taken.len() - 1
            }))
        })?;
        if single || adds {
            line.expect(")")?;
        }
        let all = start..line.at();
        if taken.is_empty() {
            let kind = Expected("a value, or a formula that holds one,".to_string());
            return Err(line.wrong(all, kind));
        }
        // The places are values that it reads too, after the others.
        let mut ports: Vec<String> = (0..taken.len()).map(|i| format!("in_{i}")).collect();
        for (i, place) in places.into_iter().enumerate() {
            if let Some((id, words)) = place {
                parts.push((0, self.program.values[id].row));
                ports.push(format!("in_{i}{PLACE}"));
                taken.push((id, words));
            }
        }
        // The first value that has more than one number in a row, or more than one row.
        let size = |i: usize, rows: bool| {
            if rows {
                self.program.values[taken[i].0].rows
            } else {
                parts[i].1
            }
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
                    let name = line.words(taken[i].1.clone()).to_string();
                    (name, size(i, false), size(i, true))
                };
                let (first, other) = (whole(first), whole(other));
                let words = taken.iter().find(|t| line.words(t.1.clone()) == other.0);
                return Err(line.wrong(words.unwrap().1.clone(), Uneven { first, other }));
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
        let values = ports.into_iter().zip(&taken).enumerate();
        let values = values.map(|(i, (name, (id, _)))| {
            let size = [size(i, false), size(i, true)];
            let value = &self.program.values[*id];
            port(name, Role::Takes, value.kind.read_as(), size, value.below)
        });
        let mut ports: Vec<Port> = values.collect();
        let kind = if single || adds {
            Kind::Single
        } else {
            Kind::Half
        };
        ports.push(port("result".to_string(), Role::Gives, kind, result, None));
        let operation = Operation {
            name: if adds { "sum" } else { "formula" }.to_string(),
            ports,
            numbers: vec![],
            sizes: vec![],
            formula: Some(Own {
                formula,
                firsts: parts.iter().map(|p| p.0).collect(),
                added,
            }),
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
        names: &[(String, Range<usize>)],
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
        let mut taken: Vec<(Id, Range<usize>)> = vec![];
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
                let id = if line.then_alone() && !line.then_number() {
                    let value = line.name()?;
                    self.value(&value)?
                } else {
                    self.right(line, &[], false, depth + 1)?.0[0]
                };
                taken.push((id, at..line.at()));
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
        taken: &[(Id, Range<usize>)],
        [title, all]: [Range<usize>; 2],
        names: &[(String, Range<usize>)],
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
                .map(|t| line.words(taken[*t].1.clone()).to_string());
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
            if value.is_empty() || value != given.0 {
                let kind = ChangedName {
                    operation: name,
                    name: line.words(taken[*taken_at].1.clone()).to_string(),
                };
                return Err(line.wrong(given.1.clone(), kind));
            }
            let mut same = (0..ids.len()).filter(|i| ids[*i] == ids[*taken_at]);
            if let Some(again) = same.nth(1) {
                let kind = ChangedTwice {
                    operation: name,
                    name: value,
                };
                return Err(line.wrong(taken[again].1.clone(), kind));
            }
        }
        let mut results = vec![];
        for (i, port) in gives.iter().enumerate() {
            let (name, words) = names
                .get(i)
                .cloned()
                .unwrap_or((String::new(), all.clone()));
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
            // the same row too.
            let in_place = |i: &usize| {
                let size = &self.program.values[ids[*i]];
                let whole = [&size.row, &size.rows].map(|n| Expression::Number(*n));
                let place = format!("{}{PLACE}", takes[*i].name);
                let chosen = takes.iter().any(|t| t.name == place);
                operation.formula.is_some()
                    && !chosen
                    && [&takes[*i].row, &takes[*i].rows] == whole.each_ref()
            };
            let read = (0..ids.len()).filter(|i| !in_place(i)).map(|i| ids[i]);
            let read: Vec<Id> = read.collect();
            let result = self.result(value, place, &read, wanted);
            results.push(result.map_err(|kind| line.wrong(words, kind))?);
        }
        let changed: Vec<Id> = changes.iter().map(|t| ids[*t]).collect();
        self.changed.extend(&changed);
        let (mut taken, mut made) = (ids.into_iter(), results.iter().copied());
        let ports = operation.ports.iter();
        let values = ports
            .map(|p| {
                if p.role == Role::Gives {
                    made.next()
                } else {
                    taken.next()
                }
                .unwrap()
            })
            .collect();
        self.program.operations.push(Applied {
            operation,
            values,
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
        taken: &[(Id, Range<usize>)],
        numbers: &Sizes,
    ) -> Result<Sizes, Wrong> {
        let given: Vec<_> = takes
            .iter()
            .zip(taken)
            .map(|(port, (id, words))| {
                let value = &self.program.values[*id];
                let name = line.words(words.clone());
                (*port, (name, value.shape()))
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
            line.wrong(taken[port].1.clone(), kind)
        })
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
