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
//! An operation can also stand in place of a value, as in `rms_norm(mix(streams, weights), scale, ...)`,
//! and `want mixed` asks for a value that already has a name.
//!
//! A result can take the name, and the place, of a value that comes from outside. No line
//! after it can use the value that was there. An operation that changes a value gives the new
//! one under the same name, after its other results: `want y, state = linear_attention(..., state)`.

use crate::{
    mistake::{Mistake, MistakeKind, MistakeKind::*, Place, close},
    operation::{Operation, Operations, Port, Role, Unfit, kind},
    schedule::Kind,
    text::{Line, Sizes, Wrong, lines},
};
use std::{ops::Range, sync::Arc};

const READ: &[u32] = &[1];
/// Operations that can stand inside one another.
const DEEPEST: usize = 64;

/// A value of a program, by its number.
pub type Id = usize;

#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub name: String,
    pub kind: Kind,
    /// Numbers in a row.
    pub row: u32,
    pub rows: u32,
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
}

impl Program {
    pub fn parse(text: &str, operations: &Operations) -> Result<Program, Mistake> {
        let mut reader = Reader {
            operations,
            program: Program::default(),
            replaced: vec![],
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
            let kind = kind(line)?;
            let row = size(line)?;
            line.expect("x")?;
            let rows = size(line)?;
            self.program.given.push(self.program.values.len());
            self.add(
                Value {
                    name,
                    kind,
                    row,
                    rows,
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
        let (made, changed) = self.call(line, &names, wanted, 0)?;
        // What was changed is in memory whatever happens, so it is always a result.
        for id in made.into_iter().filter(|_| wanted).chain(changed) {
            self.want(id);
        }
        Ok(())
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
                let close = close(&name, self.operations.keys().map(String::as_str));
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
                if !operation.numbers.contains(&number) {
                    let numbers = operation.numbers.clone();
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
                let id = if line.then("(") || line.then(".") {
                    self.call(line, &[], false, depth + 1)?.0[0]
                } else {
                    let value = line.name()?;
                    self.value(&value)?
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
        if let Some(missing) = operation.numbers.iter().find(|n| !numbers.contains_key(*n)) {
            let kind = MissingNumber {
                operation: name,
                name: missing.clone(),
            };
            return Err(line.wrong(all, kind));
        }
        let mut sizes = self.fit(line, &operation, &takes, &taken)?;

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
            let size = |size: &crate::text::Expression| {
                let large = || TooLarge(format!("the size of `{}`", port.name));
                size.size(&sizes)
                    .ok_or_else(|| line.wrong(all.clone(), large()))
            };
            let value = Value {
                name,
                kind: port.kind,
                row: size(&port.row)?,
                rows: size(&port.rows)?,
            };
            let place = line.place(words.clone());
            let result = self.result(value, place, &ids, wanted);
            results.push(result.map_err(|kind| line.wrong(words, kind))?);
        }
        let changed: Vec<Id> = changes.iter().map(|t| ids[*t]).collect();
        self.replaced.extend(&changed);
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
        sizes.extend(numbers);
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
    ) -> Result<Sizes, Wrong> {
        let given: Vec<_> = takes
            .iter()
            .zip(taken)
            .map(|(port, (id, words))| {
                let value = &self.program.values[*id];
                let name = line.words(words.clone());
                (*port, (name, value.kind, value.row, value.rows))
            })
            .collect();
        operation.fit(&given).map_err(|unfit| {
            let operation = operation.name.clone();
            let (port, kind) = match unfit {
                Unfit::Size { port, size } => (port, WrongSize { operation, size }),
                Unfit::Type { port } => {
                    let (needs, (name, found, ..)) = &given[port];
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
        if !wanted || !self.program.given.contains(&id) || self.replaced.contains(&id) {
            return Err(NameTaken(value.name));
        }
        if taken.contains(&id) {
            return Err(Overwritten(value.name));
        }
        let before = &self.program.values[id];
        if *before != value {
            return Err(OtherPlace {
                name: value.name,
                found: (before.kind, before.row, before.rows),
                needed: (value.kind, value.row, value.rows),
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
