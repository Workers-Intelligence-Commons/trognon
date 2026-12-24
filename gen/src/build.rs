//! Builds a program, one operation after the other, and refuses what makes no sense. It does not
//! know who asks: the functions of the C interface ([`crate::calls`]) or a text
//! ([`crate::program`]). Whoever asks says what the messages call each value.

use crate::{
    formula::Written,
    mistake::{Misfit, MistakeKind, MistakeKind::*, Side},
    operation::{Operation, Own, Port, Role, Unfit},
    program::{Applied, Columns, Id, Program, Rows, Value, View},
    schedule::{Kind, SHARED},
    text::{Expression, Sizes},
};
use std::sync::Arc;

/// A value that an operation takes, and how it reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    pub id: Id,
    pub view: View,
    /// What messages call it.
    pub name: String,
}

/// Where a result goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// In a new value, which gets this name.
    New(String),
    /// In a value that comes from outside. The name is what messages call it.
    In(Id, View, String),
}

/// Which of the things that an operation was given is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    All,
    Taken(usize),
    Result(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub at: At,
    pub kind: MistakeKind,
}

fn all(kind: MistakeKind) -> Fault {
    Fault { at: At::All, kind }
}

/// What an operation made, then the values that it changed or put its results in.
pub type Made = (Vec<Id>, Vec<Id>);

#[derive(Default)]
pub struct Builder {
    pub program: Program,
    /// The values that an operation changed.
    changed: Vec<Id>,
}

/// The operation that a formula is, for values of these types, sizes and limits.
pub(crate) fn formula_operation(
    formula: Written,
    added: Option<u32>,
    takes: &[(Kind, [u32; 2], Option<u32>)],
    (kind, result): (Kind, [u32; 2]),
) -> Operation {
    let port = |name: String, role, kind, [row, rows]: [u32; 2], below: Option<u32>| Port {
        name,
        role,
        kind,
        row: Expression::Number(row),
        rows: Expression::Number(rows),
        below: below.map(Expression::Number),
    };
    let takes = takes.iter().enumerate();
    let takes = takes.map(|(i, (kind, size, below))| {
        port(
            format!("in_{i}"),
            Role::Takes,
            kind.read_as(),
            *size,
            *below,
        )
    });
    let gives = port("result".to_string(), Role::Gives, kind, result, None);
    Operation {
        name: if added.is_some() { "sum" } else { "formula" }.to_string(),
        ports: takes.chain([gives]).collect(),
        numbers: vec![],
        sizes: vec![],
        formula: Some(Own { formula, added }),
    }
}

impl Builder {
    /// A single value cannot take 4 GB or more.
    pub fn can_store(value: &Value, called: &str) -> Result<(), MistakeKind> {
        if value.bytes() > u32::MAX as u64 {
            return Err(TooMuchMemory(called.to_string()));
        }
        Ok(())
    }

    fn add(&mut self, value: Value, called: &str) -> Result<Id, MistakeKind> {
        Builder::can_store(&value, called)?;
        self.program.values.push(value);
        Ok(self.program.values.len() - 1)
    }

    /// Adds a value that comes from outside.
    pub fn give(&mut self, value: Value, called: &str) -> Result<Id, MistakeKind> {
        let id = self.add(value, called)?;
        self.program.given.push(id);
        Ok(id)
    }

    pub fn is_changed(&self, value: Id) -> bool {
        self.changed.contains(&value)
    }

    pub fn want(&mut self, value: Id) {
        if !self.program.results.contains(&value) {
            self.program.results.push(value);
        }
    }

    /// Whether the numbers of rows of this length can share powers.
    pub fn can_share(row: u32) -> Result<(), MistakeKind> {
        if row.is_multiple_of(SHARED) {
            return Ok(());
        }
        Err(NotShared(row))
    }

    /// Whether this value can hold the powers of a value of this name and size: one for each group
    /// of [`SHARED`] numbers that follow one another in a row.
    pub fn can_scale(
        &self,
        (id, powers): (Id, &str),
        name: &str,
        [row, rows]: [u32; 2],
    ) -> Result<(), MistakeKind> {
        let value = &self.program.values[id];
        let operation = "scaled by".to_string();
        if value.kind != Kind::Power {
            return Err(WrongType {
                operation,
                value: powers.to_string(),
                found: value.kind,
                needed: Kind::Power,
            });
        }
        for (side, found, needed, from) in [
            (Side::Row, value.row, row / SHARED, row),
            (Side::Rows, value.rows, rows, rows),
        ] {
            if found != needed {
                let size = Misfit {
                    value: powers.to_string(),
                    inside: false,
                    side,
                    found,
                    needed: Some(needed),
                    formula: (needed != from).then(|| format!("{from} / {SHARED}")),
                    because: vec![(name.to_string(), side, from)],
                };
                return Err(WrongSize { operation, size });
            }
        }
        // What reads the scaled value also reads its powers, but does not name them. So powers that
        // change could be read too early or too late.
        if !self.program.given.contains(&id) || self.changed.contains(&id) {
            let what = "a value that comes from outside and that no line changes";
            return Err(Needed(what.to_string()));
        }
        Ok(())
    }

    /// Reads only a part of each row.
    pub fn part(
        &self,
        (id, name): (Id, &str),
        view: &mut View,
        from: u32,
        to: u32,
    ) -> Result<(), MistakeKind> {
        let row = self.program.values[id].row;
        if from >= to || to > row {
            let name = name.to_string();
            return Err(WrongPart { name, row });
        }
        let count = to - from;
        view.columns = Some(Columns::Part { from, count });
        Ok(())
    }

    /// Reads the rows, or the numbers of each row, at the places that `by` holds. A place counts for
    /// `of` rows. `operation` is what messages call this choice.
    pub fn choose(
        &self,
        (id, name): (Id, &str),
        view: &mut View,
        side: Side,
        (by, by_name): (Id, &str),
        of: u32,
        operation: &str,
    ) -> Result<(), MistakeKind> {
        let (value, places) = (&self.program.values[id], &self.program.values[by]);
        let operation = operation.to_string();
        let Some(below) = places.below else {
            return Err(WrongType {
                operation,
                value: by_name.to_string(),
                found: places.kind,
                needed: Kind::Whole,
            });
        };
        let rows = side == Side::Rows;
        let count = if rows { value.rows } else { value.row };
        if below > count / of || !count.is_multiple_of(of) {
            let size = Misfit {
                value: by_name.to_string(),
                inside: false,
                side: Side::Below,
                found: below,
                needed: count.is_multiple_of(of).then_some(count / of),
                formula: (of > 1).then(|| format!("{count} / {of}")),
                because: vec![(name.to_string(), side, count)],
            };
            return Err(WrongSize { operation, size });
        }
        if rows {
            view.rows = Some(Rows::Chosen { by, of });
        } else {
            view.columns = Some(Columns::Chosen(by));
        }
        Ok(())
    }

    /// Whether all that a view says goes together. `by` is what messages call its places.
    pub fn can_see(
        &self,
        (id, name): (Id, &str),
        view: &View,
        by: Option<&str>,
    ) -> Result<(), MistakeKind> {
        let [_, rows] = self.program.viewed(id, view);
        let Some(rows) = rows else {
            return Err(TooLarge(format!("the size of `{name}`")));
        };
        if let Some(Columns::Chosen(places)) = view.columns {
            let places = &self.program.values[places];
            if places.rows != 1 && places.rows != rows {
                let first = (name.to_string(), self.program.values[id].row, rows);
                let by = by.unwrap_or(&places.name).to_string();
                let other = (by, places.row, places.rows);
                return Err(Uneven { first, other });
            }
        }
        Ok(())
    }

    fn size(&self, taken: &Taken) -> [u32; 2] {
        let size = self.program.viewed(taken.id, &taken.view);
        size.map(|n| n.expect("a size that fits"))
    }

    /// The operation that a formula of these values is. It gives the sum of each row when `adds`.
    pub fn formula(
        &self,
        formula: Written,
        taken: &[Taken],
        kind: Kind,
        adds: bool,
    ) -> Result<Arc<Operation>, Fault> {
        if taken.is_empty() {
            let what = "a value, or a formula that holds one,".to_string();
            return Err(all(Expected(what)));
        }
        let is_whole = |t: &Taken| self.program.values[t.id].kind == Kind::Whole;
        if let Some(places) = taken.iter().position(is_whole) {
            return Err(Fault {
                at: At::Taken(places),
                kind: WholeNumbers(taken[places].name.clone()),
            });
        }
        let sizes: Vec<[u32; 2]> = taken.iter().map(|t| self.size(t)).collect();
        // The first value that has more than one number in a row, or more than one row.
        let mut result = [1, 1];
        for (side, result) in result.iter_mut().enumerate() {
            let Some(first) = sizes.iter().position(|s| s[side] > 1) else {
                continue;
            };
            *result = sizes[first][side];
            let other = sizes.iter().position(|s| ![1, *result].contains(&s[side]));
            if let Some(other) = other {
                let whole = |i: usize| (taken[i].name.clone(), sizes[i][0], sizes[i][1]);
                return Err(Fault {
                    at: At::Taken(other),
                    kind: Uneven {
                        first: whole(first),
                        other: whole(other),
                    },
                });
            }
        }
        let added = adds.then_some(result[0]);
        if adds {
            result[0] = 1;
        }
        let takes = taken.iter().zip(sizes).map(|(taken, size)| {
            let value = &self.program.values[taken.id];
            (value.kind, size, value.below)
        });
        let takes: Vec<_> = takes.collect();
        let operation = formula_operation(formula, added, &takes, (kind, result));
        Ok(Arc::new(operation))
    }

    /// The sizes of an operation on these values, one for each that it reads, with these numbers.
    pub fn fit(
        &self,
        operation: &Operation,
        taken: &[Taken],
        numbers: &Sizes,
    ) -> Result<Sizes, Fault> {
        let takes = operation.ports.iter().filter(|p| p.role != Role::Gives);
        let given: Vec<_> = takes
            .zip(taken)
            .map(|(port, taken)| {
                let (kind, _, _, below) = self.program.values[taken.id].shape();
                let [row, rows] = self.size(taken);
                (port, (&taken.name[..], (kind, row, rows, below)))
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
            Fault {
                at: At::Taken(port),
                kind,
            }
        })
    }

    /// Adds an operation that suits these values, and gives what it made. `targets` has one place
    /// for each result.
    pub fn apply(
        &mut self,
        operation: Arc<Operation>,
        sizes: Sizes,
        taken: &[Taken],
        targets: &[Target],
    ) -> Result<Made, Fault> {
        let takes = operation.ports.iter().filter(|p| p.role != Role::Gives);
        let changes = takes.zip(taken).filter(|(p, _)| p.role == Role::Changes);
        let mut changed = vec![];
        for (_, value) in changes {
            if !value.view.is_whole() {
                return Err(all(NotWhole(value.name.clone())));
            }
            let uses = |t: &Taken| t.id == value.id || t.view.places().any(|p| p == value.id);
            if let Some(again) = (0..taken.len()).filter(|i| uses(&taken[*i])).nth(1) {
                return Err(Fault {
                    at: At::Taken(again),
                    kind: ChangedTwice {
                        operation: operation.name.clone(),
                        name: value.name.clone(),
                    },
                });
            }
            changed.push(value.id);
        }
        let mut results = vec![];
        for (i, (_, port)) in operation.with(Role::Gives).enumerate() {
            let at = |kind| Fault {
                at: At::Result(i),
                kind,
            };
            let size = |size: &Expression| {
                let large = || TooLarge(format!("the size of `{}`", port.name));
                size.size(&sizes).ok_or_else(|| all(large()))
            };
            let value = Value {
                name: String::new(),
                kind: port.kind,
                row: size(&port.row)?,
                rows: size(&port.rows)?,
                below: port.below.as_ref().map(size).transpose()?,
                scaled: None,
            };
            if value.row == 0 || value.rows == 0 {
                return Err(all(Empty(port.name.clone())));
            }
            match &targets[i] {
                Target::New(name) => {
                    let name = name.clone();
                    let called = if name.is_empty() { &port.name } else { &name }.clone();
                    let id = self.add(Value { name, ..value }, &called);
                    results.push(id.map_err(at)?);
                }
                Target::In(id, view, name) => {
                    // A formula reads each number before it writes it, unless it reads other
                    // numbers of the value too.
                    let in_place = operation.formula.is_some() && view.is_whole();
                    let reads = |t: &Taken| {
                        t.id == *id && !(in_place && t.view.is_whole())
                            || t.view.places().any(|p| p == *id)
                    };
                    if taken.iter().any(reads) {
                        return Err(at(Overwritten(name.clone())));
                    }
                    self.can_hold((*id, name), view, &value).map_err(at)?;
                    results.push(*id);
                    changed.push(*id);
                }
            }
        }
        self.changed.extend(&changed);
        let (mut read, mut made) = (taken.iter(), results.iter().zip(targets));
        let ports = operation.ports.iter().map(|port| match port.role {
            Role::Gives => match made.next().unwrap() {
                (id, Target::New(_)) => (*id, View::default()),
                (id, Target::In(_, view, _)) => (*id, *view),
            },
            _ => read.next().map(|t| (t.id, t.view)).unwrap(),
        });
        let (values, views) = ports.unzip();
        self.program.operations.push(Applied {
            operation,
            values,
            views,
            sizes,
        });
        Ok((results, changed))
    }

    /// Whether a result can go in a value that comes from outside.
    fn can_hold(
        &self,
        (id, name): (Id, &str),
        view: &View,
        result: &Value,
    ) -> Result<(), MistakeKind> {
        let (name, before) = (name.to_string(), &self.program.values[id]);
        if !self.program.given.contains(&id) {
            return Err(NotGiven(name));
        }
        // The powers of another value cannot change.
        let mut values = self.program.values.iter();
        if values.any(|v| v.scaled.as_ref() == Some(&before.name)) {
            return Err(Scales(name));
        }
        // Trognon does not divide a result by powers, so it cannot go in a value that has some.
        if before.scaled.is_some() {
            return Err(HasPowers(name));
        }
        let [row, rows] = self.program.viewed(id, view);
        let size = "a size that fits";
        let found = (
            before.kind,
            row.expect(size),
            rows.expect(size),
            before.below,
        );
        let needed = result.shape();
        if found == needed {
            return Ok(());
        }
        Err(match view.is_whole() {
            true => OtherPlace {
                name,
                found,
                needed,
            },
            false => OtherRows {
                name,
                found,
                needed,
            },
        })
    }

    /// The program, once it is whole. The values without a name get one that no other has.
    pub fn end(self) -> Result<Program, MistakeKind> {
        let mut program = self.program;
        if program.results.is_empty() {
            return Err(NothingWanted);
        }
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
}
