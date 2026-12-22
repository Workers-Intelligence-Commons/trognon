//! What an operation takes and gives. It is said once, for the programs that name the
//! operation and for all the kernels that do it (ADR 0036). What it calculates is in `spec`.
//!
//! ```text
//! trognon operation 1
//! operation rms_norm
//! takes input half width x rows             a value it reads: type, numbers in a row, rows
//! takes scale half width x 1                `width` has to be the same everywhere
//! number floor                              a decimal number it needs besides its values
//! gives result half width x rows            a value it makes
//! ```
//!
//! `changes state single key x states` is a value that it reads, then replaces.
//! `size corrections = strengths / heads` is a size calculated from others.

use crate::{
    schedule::Kind,
    text::{Expression, Line, Mistake, MistakeKind, MistakeKind::*, Sizes, lines},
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
    pub numbers: Vec<String>,
    /// In the order they are calculated.
    pub sizes: Vec<(String, Expression)>,
}

/// The operations that programs can name.
pub type Operations = BTreeMap<String, Arc<Operation>>;

pub fn read(texts: &[&str]) -> Result<Operations, Mistake> {
    let read = |text: &&str| Operation::parse(text).map(|o| (o.name.clone(), Arc::new(o)));
    texts.iter().map(read).collect()
}

/// The two types of numbers. How many a kernel reads at once is its own business.
pub fn kind(line: &mut Line) -> Result<Kind, MistakeKind> {
    if line.is("half") {
        return Ok(Kind::Half);
    }
    line.expect("single").map(|_| Kind::Single)
}

impl Operation {
    pub fn parse(text: &str) -> Result<Operation, Mistake> {
        let mut operation = Operation {
            name: String::new(),
            ports: vec![],
            numbers: vec![],
            sizes: vec![],
        };
        for mut line in lines(text, "operation", READ)? {
            operation
                .line(&mut line)
                .and_then(|_| line.end())
                .map_err(|kind| line.mistake(kind))?;
        }
        if operation.name.is_empty() {
            return Err(Mistake {
                line: 1,
                kind: NoOperation,
            });
        }
        Ok(operation)
    }

    fn line(&mut self, line: &mut Line) -> Result<(), MistakeKind> {
        let role = if line.is("operation") {
            self.name = line.operation()?;
            return Ok(());
        } else if line.is("number") {
            self.numbers.push(line.name()?);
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
            return Err(NameTaken);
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
        found.extend(self.numbers.iter().map(String::as_str));
        for port in &self.ports {
            port.row.names(&mut found);
            port.rows.names(&mut found);
        }
        found
    }

    /// The sizes for these values, which are those it reads: type, numbers in a row, rows.
    /// Nothing when they do not suit the operation.
    pub fn fit(&self, given: &[(&Port, (Kind, u32, u32))]) -> Option<Sizes> {
        let mut sizes = Sizes::new();
        for (port, (_, row, rows)) in given {
            for (size, number) in [(&port.row, row), (&port.rows, rows)] {
                if let Expression::Name(name) = size
                    && !self.sizes.iter().any(|s| s.0 == *name)
                {
                    sizes.insert(name.clone(), number.to_string());
                }
            }
        }
        for (name, formula) in &self.sizes {
            sizes.insert(name.clone(), formula.size(&sizes)?.to_string());
        }
        let fits = |(port, (kind, row, rows)): &(&Port, (Kind, u32, u32))| {
            port.kind == *kind
                && port.row.size(&sizes) == Some(*row)
                && port.rows.size(&sizes) == Some(*rows)
        };
        given.iter().all(fits).then_some(sizes)
    }
}
