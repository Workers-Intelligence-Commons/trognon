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
    operation::{Operation, Operations, Role, kind},
    schedule::Kind,
    text::{Line, Mistake, MistakeKind, MistakeKind::*, Sizes, lines},
};
use std::sync::Arc;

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
    /// The values the program wants, which must be in memory at the end.
    pub results: Vec<Id>,
}

/// What is known while a program is read.
struct Reader<'a> {
    operations: &'a Operations,
    program: Program,
    /// The values that come from outside, and those whose place a result took.
    given: Vec<Id>,
    replaced: Vec<Id>,
}

impl Program {
    pub fn parse(text: &str, operations: &Operations) -> Result<Program, Mistake> {
        let mut reader = Reader {
            operations,
            program: Program::default(),
            given: vec![],
            replaced: vec![],
        };
        let mut last = 1;
        for mut line in lines(text, "program", READ)? {
            last = line.number;
            reader
                .line(&mut line)
                .and_then(|_| line.end())
                .map_err(|kind| line.mistake(kind))?;
        }
        let mut program = reader.program;
        if program.results.is_empty() {
            return Err(Mistake {
                line: last,
                kind: NothingWanted,
            });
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
    fn line(&mut self, line: &mut Line) -> Result<(), MistakeKind> {
        // `give` and `want` can also be names, before a sign.
        let word = |line: &Line| !line.then("=") && !line.then(",");
        if word(line) && line.is("give") {
            let (name, kind, row) = (line.name()?, kind(line)?, line.whole()?);
            line.expect("x")?;
            let value = Value {
                name,
                kind,
                row,
                rows: line.whole()?,
            };
            if self.program.named(&value.name).is_some() {
                return Err(NameTaken);
            }
            self.given.push(self.program.values.len());
            self.program.values.push(value);
            return Ok(());
        }
        let wanted = word(line) && line.is("want");
        let names = line.list(Line::name)?;
        if wanted && line.is_done() {
            for name in &names {
                let value = self.value(name)?;
                self.want(value);
            }
            return Ok(());
        }
        line.expect("=")?;
        let (made, changed) = self.call(line, &names, wanted)?;
        // What was changed is in memory whatever happens, so it is always a result.
        for id in made.into_iter().filter(|_| wanted).chain(changed) {
            self.want(id);
        }
        Ok(())
    }

    fn want(&mut self, value: Id) {
        if !self.program.results.contains(&value) {
            self.program.results.push(value);
        }
    }

    fn value(&self, name: &str) -> Result<Id, MistakeKind> {
        let id = self.program.named(name).ok_or(UnknownValue)?;
        if self.replaced.contains(&id) {
            Err(Replaced)
        } else {
            Ok(id)
        }
    }

    /// Reads an operation and what it takes. Its results get these names, or none when it
    /// stands in place of a value. Gives what it made, then what it changed.
    fn call(
        &mut self,
        line: &mut Line,
        names: &[String],
        wanted: bool,
    ) -> Result<(Vec<Id>, Vec<Id>), MistakeKind> {
        let name = line.operation()?;
        let operation = self
            .operations
            .get(&name)
            .ok_or(UnknownOperation(name))?
            .clone();
        line.expect("(")?;
        let (mut taken, mut numbers) = (vec![], Sizes::new());
        while !line.is(")") {
            if !(taken.is_empty() && numbers.is_empty()) {
                line.expect(",")?;
            }
            if line.then("=") {
                let name = line.name()?;
                line.expect("=")?;
                if numbers.insert(name, line.number()?).is_some() {
                    return Err(NameTaken);
                }
            } else if line.then("(") || line.then(".") {
                let (made, _) = self.call(line, &[], false)?;
                taken.push(made[0]);
            } else {
                taken.push(self.value(&line.name()?)?);
            }
        }
        let known = numbers.len() == operation.numbers.len()
            && operation.numbers.iter().all(|n| numbers.contains_key(n));
        let takes: Vec<_> = operation
            .ports
            .iter()
            .filter(|p| p.role != Role::Gives)
            .collect();
        if !known || takes.len() != taken.len() {
            return Err(WrongValues);
        }
        let values = &self.program.values;
        let sizes = |id: &Id| (values[*id].kind, values[*id].row, values[*id].rows);
        let given: Vec<_> = takes.iter().copied().zip(taken.iter().map(sizes)).collect();
        let mut sizes = operation.fit(&given).ok_or(SizesDoNotFit)?;

        let (gives, changes) = (
            operation.with(Role::Gives).count(),
            operation.with(Role::Changes).count(),
        );
        if names.is_empty() && (gives, changes) != (1, 0)
            || !names.is_empty() && names.len() != gives + changes
        {
            return Err(WrongValues);
        }
        let mut results = vec![];
        for (i, (_, port)) in operation.with(Role::Gives).enumerate() {
            let size = |size: &crate::text::Expression| size.size(&sizes).ok_or(SizesDoNotFit);
            let name = names.get(i).cloned().unwrap_or_default();
            let value = Value {
                name,
                kind: port.kind,
                row: size(&port.row)?,
                rows: size(&port.rows)?,
            };
            results.push(self.result(value, &taken, wanted)?);
        }
        let mut changed = vec![];
        for (i, (at, _)) in operation.with(Role::Changes).enumerate() {
            let before = operation.ports[..at]
                .iter()
                .filter(|p| p.role != Role::Gives)
                .count();
            let id = taken[before];
            if self.program.values[id].name != names[gives + i]
                || taken.iter().filter(|t| **t == id).count() > 1
            {
                return Err(WrongValues);
            }
            self.replaced.push(id);
            changed.push(id);
        }
        let (mut taken, mut made) = (taken.into_iter(), results.iter().copied());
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

    /// The place of a result: a new one, or the one of a value that comes from outside.
    fn result(&mut self, value: Value, taken: &[Id], wanted: bool) -> Result<Id, MistakeKind> {
        let same = if value.name.is_empty() {
            None
        } else {
            self.program.named(&value.name)
        };
        let Some(id) = same else {
            self.program.values.push(value);
            return Ok(self.program.values.len() - 1);
        };
        if !wanted || !self.given.contains(&id) || self.replaced.contains(&id) {
            return Err(NameTaken);
        }
        if taken.contains(&id) {
            return Err(Overwritten);
        }
        if self.program.values[id] != value {
            return Err(SizesDoNotFit);
        }
        self.replaced.push(id);
        Ok(id)
    }
}
