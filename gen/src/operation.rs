//! What an operation takes and gives. It is said once, for the programs that name the
//! operation and for all the kernels that do it (ADR 0036). What it calculates is in `spec`.
//!
//! ```text
//! trognon operation 1
//! operation rms_norm
//! takes input half width x rows             a value it reads: type, numbers in a row, rows
//! takes scale half width x 1                `width` has to be the same everywhere
//! number floor                              a decimal number it needs besides its values
//! number groups = 1                         the same, with the one it has when nobody gives it
//! gives result half width x rows            a value it makes
//! ```
//!
//! `changes state single key x states` is a value that it reads, then replaces.
//! `size corrections = strengths / heads` is a size calculated from others.

use crate::{
    formula::Written,
    mistake::{Misfit, Mistake, MistakeKind::*, Place, Side},
    schedule::Kind,
    text::{Expression, Line, Sizes, Wrong, lines},
};
use std::{collections::BTreeMap, sync::Arc};

const READ: &[u32] = &[1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Takes,
    Changes,
    Gives,
}

/// A value of an operation, under the name that kernels use.
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub name: String,
    pub role: Role,
    pub kind: Kind,
    pub row: Expression,
    pub rows: Expression,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    pub name: String,
    pub ports: Vec<Port>,
    /// Each with the one it has when a program does not give it.
    pub numbers: Vec<(String, Option<String>)>,
    /// In the order they are calculated.
    pub sizes: Vec<(String, Expression)>,
    /// What it calculates, when a program writes it instead of naming an operation, and the
    /// first number of a row that it reads in each value.
    pub formula: Option<(Written, Vec<u32>)>,
}

/// The operations that programs can name.
pub type Operations = BTreeMap<String, Arc<Operation>>;

pub fn read(texts: &[&str]) -> Result<Operations, Mistake> {
    let read = |text: &&str| Operation::parse(text).map(|o| (o.name.clone(), Arc::new(o)));
    texts.iter().map(read).collect()
}

/// The two types of numbers. How many a kernel reads at once is its own business.
pub fn kind(line: &mut Line) -> Result<Kind, Wrong> {
    if line.is("half") {
        return Ok(Kind::Half);
    }
    if line.is("single") {
        return Ok(Kind::Single);
    }
    Err(line.expected("`half` or `single`"))
}

/// Where a mistake is when something is missing from the whole text.
pub fn start() -> Place {
    Place {
        line: 1,
        column: 1,
        length: 0,
    }
}

/// Why values do not suit an operation. The ports are numbered among those it reads.
pub enum Unfit {
    Type { port: usize },
    Size { port: usize, size: Misfit },
}

impl Operation {
    pub fn parse(text: &str) -> Result<Operation, Mistake> {
        let mut operation = Operation {
            name: String::new(),
            ports: vec![],
            numbers: vec![],
            sizes: vec![],
            formula: None,
        };
        for mut line in lines(text, "operation", READ)? {
            operation
                .line(&mut line)
                .and_then(|_| line.end())
                .map_err(|wrong| line.mistake(wrong))?;
        }
        if operation.name.is_empty() {
            return Err(Mistake::new(text, start(), NoOperation));
        }
        // A size comes from the values that the operation reads, or from sizes before it.
        let mut known: Vec<&str> = operation.numbers.iter().map(|n| n.0.as_str()).collect();
        let (gives, reads): (Vec<_>, _) =
            operation.ports.iter().partition(|p| p.role == Role::Gives);
        for port in &reads {
            port.row.names(&mut known);
            port.rows.names(&mut known);
        }
        let mut used: Vec<&str> = vec![];
        let mut unknown = None;
        for (name, formula) in &operation.sizes {
            formula.names(&mut used);
            unknown = unknown.or(used.iter().find(|n| !known.contains(n)).copied());
            known.push(name);
        }
        for port in &gives {
            port.row.names(&mut used);
            port.rows.names(&mut used);
        }
        if let Some(name) = unknown.or(used.iter().find(|n| !known.contains(n)).copied()) {
            let place = lines(text, "operation", READ)?
                .iter()
                .find_map(|l| l.place_of(name));
            return Err(Mistake::new(
                text,
                place.unwrap_or(start()),
                UnknownName(name.to_string()),
            ));
        }
        Ok(operation)
    }

    fn line(&mut self, line: &mut Line) -> Result<(), Wrong> {
        let role = if line.is("operation") {
            self.name = line.operation()?;
            return Ok(());
        } else if line.is("number") {
            let name = line.name()?;
            let usual = line.is("=").then(|| line.number()).transpose()?;
            self.numbers.push((name, usual));
            return Ok(());
        } else if line.is("size") {
            let name = line.name()?;
            line.expect("=")?;
            self.sizes.push((name, line.expression()?));
            return Ok(());
        } else if line.is("takes") {
            Role::Takes
        } else if line.is("changes") {
            Role::Changes
        } else {
            line.expect("gives")?;
            Role::Gives
        };
        let (name, kind, row) = (line.name()?, kind(line)?, line.expression()?);
        line.expect("x")?;
        if self.ports.iter().any(|p| p.name == name) {
            return Err(NameTaken(name).into());
        }
        self.ports.push(Port {
            name,
            role,
            kind,
            row,
            rows: line.expression()?,
        });
        Ok(())
    }

    pub fn with(&self, role: Role) -> impl Iterator<Item = (usize, &Port)> {
        self.ports
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.role == role)
    }

    /// The names of all the sizes, its numbers included.
    pub fn size_names(&self) -> Vec<&str> {
        let mut found: Vec<&str> = self.sizes.iter().map(|s| s.0.as_str()).collect();
        found.extend(self.numbers.iter().map(|n| n.0.as_str()));
        for port in &self.ports {
            port.row.names(&mut found);
            port.rows.names(&mut found);
        }
        found
    }

    /// The sizes for these numbers and for these values, which are those it reads: name, type,
    /// numbers in a row, rows.
    pub fn fit(
        &self,
        given: &[(&Port, (&str, Kind, u32, u32))],
        numbers: &Sizes,
    ) -> Result<Sizes, Unfit> {
        // Each size with the port that says it first.
        let mut said: BTreeMap<&str, (usize, Side, u32)> = BTreeMap::new();
        for (i, (port, (_, kind, row, rows))) in given.iter().enumerate() {
            if port.kind != *kind {
                return Err(Unfit::Type { port: i });
            }
            for (size, side, number) in
                [(&port.row, Side::Row, row), (&port.rows, Side::Rows, rows)]
            {
                if let Expression::Name(name) = size
                    && !self.sizes.iter().any(|s| s.0 == *name)
                {
                    said.entry(name).or_insert((i, side, *number));
                }
            }
        }
        // A formula where each calculated size gives way to its own formula.
        let full = |formula: &Expression| {
            let mut formula = formula.clone();
            for (name, inside) in self.sizes.iter().rev() {
                formula = formula.put(&|n| (n == name).then(|| inside.clone()));
            }
            formula
        };
        let known = said.iter().map(|(n, s)| (n.to_string(), s.2.to_string()));
        let mut sizes: Sizes = known.collect();
        sizes.extend(numbers.clone());
        let all = sizes.clone();
        // The numbers behind a formula. The mistake is told where the values stop agreeing.
        let explain = |formula: &Expression, value: &str, inside, side, found, mut last: usize| {
            let mut names = vec![];
            formula.names(&mut names);
            let mut because = vec![];
            for (port, side, number) in names.iter().filter_map(|n| said.get(n)) {
                let reason = (given[*port].1.0.to_string(), *side, *number);
                last = last.max(*port);
                if !because.contains(&reason) {
                    because.push(reason);
                }
            }
            let numbers = formula.put(&|n| Some(Expression::Number(all.get(n)?.parse().ok()?)));
            let alone = matches!(numbers, Expression::Number(_));
            let size = Misfit {
                value: value.to_string(),
                inside,
                side,
                found,
                needed: formula.size(&all),
                formula: (!alone).then(|| numbers.to_string().replace('*', "x")),
                because,
            };
            Unfit::Size { port: last, size }
        };
        for (i, (port, (value, _, row, rows))) in given.iter().enumerate() {
            for (formula, side, found) in [
                (&port.row, Side::Row, *row),
                (&port.rows, Side::Rows, *rows),
            ] {
                let formula = full(formula);
                if formula.size(&all) != Some(found) {
                    return Err(explain(&formula, value, false, side, found, i));
                }
            }
        }
        for (name, formula) in &self.sizes {
            let number = formula
                .size(&sizes)
                .ok_or_else(|| explain(&full(formula), name, true, Side::Rows, 0, 0))?;
            sizes.insert(name.clone(), number.to_string());
        }
        Ok(sizes)
    }
}
