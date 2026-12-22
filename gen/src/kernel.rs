//! What a kernel says of itself, in one file with its code. It is written once for all the
//! sizes that the kernel suits (ADR 0035).
//!
//! ```text
//! trognon kernel 1
//! kernel product height=tile                its name and its settings
//! does matrix_product                       the operation, whose values and sizes have the same names here
//! by 4 left right result                    the values whose numbers it reads and writes four at a time
//! try tile 4 16 32                          a size that Trognon may choose
//! size down = rows / tile                   a size calculated from others
//! only width = 64                           a size that has to be this one
//! ```
//!
//! Then comes a schedule that runs the kernel alone, where names of sizes can stand for
//! numbers. After a line with the word `code`, the rest of the file is the kernel itself.
//!
//! The kernel does not suit an operation when a size does not come out whole.

use crate::{
    operation::{Operation, Operations},
    program::Program,
    schedule::{self, Change, Kind, Place, Schedule, Value},
    text::{Expression, Line, Mistake, MistakeKind, MistakeKind::*, Sizes, lines},
};
use std::sync::Arc;

const READ: &[u32] = &[1];

#[derive(Debug, Clone)]
pub struct Kernel {
    pub name: String,
    pub code: String,
    operation: Arc<Operation>,
    tries: Vec<(String, Vec<u32>)>,
    /// Each size with its formula, in the order they are calculated.
    sizes: Vec<(String, Expression)>,
    only: Vec<(Expression, Expression)>,
    alone: Schedule<Expression>,
}

/// The lines that come before the schedule.
#[derive(Default)]
struct Head {
    kernel: Option<schedule::Kernel>,
    operation: Option<Arc<Operation>>,
    by_four: Vec<String>,
    tries: Vec<(String, Vec<u32>)>,
    sizes: Vec<(String, Expression)>,
    only: Vec<(Expression, Expression)>,
}

impl Head {
    /// Whether the line belongs here. A schedule uses none of these words first.
    fn line(&mut self, line: &mut Line, operations: &Operations) -> Result<bool, MistakeKind> {
        if line.then(".") {
            return Ok(false);
        }
        if line.is("kernel") {
            let name = line.name()?;
            let settings = schedule::settings(line)?;
            self.kernel = Some(schedule::Kernel {
                source: name.clone(),
                name,
                settings,
            });
        } else if line.is("does") {
            let name = line.operation()?;
            self.operation = Some(operations.get(&name).ok_or(UnknownOperation(name))?.clone());
        } else if line.is("by") {
            if line.whole()? != 4 {
                return Err(NotUnderstood);
            }
            while !line.is_done() {
                self.by_four.push(line.name()?);
            }
        } else if line.is("try") {
            let (name, mut tried) = (line.name()?, vec![line.whole()?]);
            while !line.is_done() {
                tried.push(line.whole()?);
            }
            self.tries.push((name, tried));
        } else if line.is("size") {
            let name = line.name()?;
            line.expect("=")?;
            self.sizes.push((name, line.expression()?));
        } else if line.is("only") {
            let left = line.expression()?;
            line.expect("=")?;
            self.only.push((left, line.expression()?));
        } else {
            return Ok(false);
        }
        line.end().map(|_| true)
    }
}

impl Kernel {
    pub fn parse(text: &str, operations: &Operations) -> Result<Kernel, Mistake> {
        let (head, code) = text.split_once("\ncode\n").unwrap_or((text, ""));
        let (mut top, mut rest) = (Head::default(), vec![]);
        for mut line in lines(head, "kernel", READ)? {
            if !top
                .line(&mut line, operations)
                .map_err(|kind| line.mistake(kind))?
            {
                rest.push(line);
            }
        }
        let Head {
            kernel,
            operation,
            by_four,
            tries,
            sizes,
            only,
        } = top;
        let (Some(kernel), Some(operation)) = (kernel, operation) else {
            return Err(Mistake {
                line: 1,
                kind: NoOperation,
            });
        };
        let place = |name: &str| {
            head.lines()
                .position(|l| l.split_whitespace().any(|w| w == name))
                .map_or(1, |i| i + 1)
        };
        let mut known = operation.size_names();
        for name in tries.iter().map(|t| &t.0).chain(sizes.iter().map(|s| &s.0)) {
            if known.contains(&name.as_str()) {
                return Err(Mistake {
                    line: place(name),
                    kind: NameTaken,
                });
            }
            known.push(name);
        }
        let mut used = vec![];
        sizes.iter().for_each(|s| s.1.names(&mut used));
        only.iter()
            .for_each(|(a, b)| [a, b].iter().for_each(|e| e.names(&mut used)));
        if let Some(name) = used.iter().find(|n| !known.contains(n)) {
            return Err(Mistake {
                line: place(name),
                kind: UnknownName(name.to_string()),
            });
        }
        for name in &by_four {
            if !operation
                .ports
                .iter()
                .any(|p| p.name == *name && p.kind == Kind::Half)
            {
                return Err(Mistake {
                    line: place(name),
                    kind: UnknownValue,
                });
            }
        }
        let values = operation.ports.iter().map(|port| Value {
            name: port.name.clone(),
            place: Place::Memory {
                rows: port.rows.clone(),
            },
            kind: if by_four.contains(&port.name) {
                Kind::Half4
            } else {
                port.kind
            },
            row: port.row.clone(),
        });
        let start = Schedule {
            values: values.collect(),
            kernels: vec![kernel.clone()],
            ..Schedule::default()
        };
        let alone = start.read(rest, &known)?;
        Ok(Kernel {
            name: kernel.name,
            code: code.to_string(),
            operation,
            tries,
            sizes,
            only,
            alone,
        })
    }

    /// The schedule for these sizes. Nothing when one of them has no number.
    fn with(&self, sizes: &Sizes) -> Option<Schedule> {
        let same = |name: &str| name.to_string();
        let name = |name: &str| sizes.get(name)?.parse().ok().map(Expression::Number);
        let size = |size: &Expression| size.size(sizes);
        let mut schedule = Change {
            kernel: &same,
            value: &same,
            name: &name,
            size: &size,
        }
        .schedule(&self.alone)?;
        for value in schedule
            .kernels
            .iter_mut()
            .flat_map(|k| k.settings.values_mut())
        {
            if let Some(size) = sizes.get(value) {
                *value = size.clone();
            }
        }
        let whole = schedule
            .values
            .iter()
            .all(|v| v.row.is_multiple_of(v.kind.together()));
        whole.then_some(schedule)
    }

    /// Every choice of sizes, from those of the operation.
    fn choices(&self, sizes: &Sizes) -> Vec<Sizes> {
        let mut all = vec![sizes.clone()];
        for (name, tried) in &self.tries {
            let with = |sizes: &Sizes, tried: &u32| {
                let mut sizes = sizes.clone();
                sizes.insert(name.clone(), tried.to_string());
                sizes
            };
            all = all
                .iter()
                .flat_map(|s| tried.iter().map(|t| with(s, t)).collect::<Vec<_>>())
                .collect();
        }
        all.retain_mut(|sizes| {
            let calculated = self.sizes.iter().all(|(name, formula)| {
                let size = formula.size(sizes).filter(|s| *s > 0);
                size.map(|size| sizes.insert(name.clone(), size.to_string()))
                    .is_some()
            });
            calculated
                && self
                    .only
                    .iter()
                    .all(|(a, b)| a.size(sizes).is_some_and(|a| Some(a) == b.size(sizes)))
        });
        all
    }

    /// The schedules that do an operation of a program, on its values. Their kernels and
    /// their indexes have names that no other operation has.
    pub fn works(&self, program: &Program, number: usize) -> Vec<Schedule> {
        let applied = &program.operations[number];
        if applied.operation.name != self.operation.name {
            return vec![];
        }
        let ports = &self.operation.ports;
        let value = |name: &str| {
            let port = ports.iter().position(|p| p.name == name).unwrap();
            program.values[applied.values[port]].name.clone()
        };
        let own = |name: &str| format!("{name}_{number}");
        let index = |name: &str| Some(Expression::Name(own(name)));
        let change = Change {
            kernel: &own,
            value: &value,
            name: &index,
            size: &|n: &u32| Some(*n),
        };
        let sized = self
            .choices(&applied.sizes)
            .into_iter()
            .filter_map(|sizes| self.with(&sizes));
        sized
            .filter_map(|schedule| change.schedule(&schedule))
            .collect()
    }
}
