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
//! uses matrices                             what the hardware must have, in the words of the backend
//! ```
//!
//! Then comes a schedule that runs the kernel alone, where names of sizes can stand for
//! numbers. After a line with the word `code`, the rest of the file is the kernel itself.
//!
//! The code of several kernels can stand in the same shader, so every name that the code gives to
//! something outside a function starts with `$`, which becomes a prefix of its own. For a port
//! `left`, `$left_at(row, term)` is where a number is in `$left_array`, and `$left_after(row, term,
//! packs)` is four numbers further, `packs` times. `$long` stands before a loop with many rounds,
//! which a driver could otherwise write out for ever.
//!
//! The kernel does not suit an operation when a size does not come out whole.

use crate::{
    mistake::{Mistake, MistakeKind::*, close},
    operation::{Operation, Operations, start},
    program::Program,
    schedule::{self, Change, Kind, Place, Schedule, Value},
    text::{Expression, Line, Sizes, Wrong, lines},
};
use std::sync::Arc;

const READ: &[u32] = &[1];

#[derive(Debug, Clone)]
pub struct Kernel {
    pub name: String,
    pub code: String,
    /// The line of the file where the code starts.
    pub code_line: usize,
    pub uses: Vec<String>,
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
    uses: Vec<String>,
    tries: Vec<(String, Vec<u32>)>,
    sizes: Vec<(String, Expression)>,
    only: Vec<(Expression, Expression)>,
}

impl Head {
    /// Whether the line belongs here. A schedule uses none of these words first.
    fn line(&mut self, line: &mut Line, operations: &Operations) -> Result<bool, Wrong> {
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
                formula: None,
            });
        } else if line.is("does") {
            let from = line.at();
            let name = line.operation()?;
            let Some(operation) = operations.get(&name) else {
                let close = close(&name, operations.keys().map(String::as_str));
                return Err(line.wrong(from..line.at(), UnknownOperation { name, close }));
            };
            self.operation = Some(operation.clone());
        } else if line.is("by") {
            if line.whole()? != 4 {
                return Err(Expected("`4`".to_string()).into());
            }
            while !line.is_done() {
                self.by_four.push(line.name()?);
            }
        } else if line.is("uses") {
            self.uses.push(line.name()?);
            while !line.is_done() {
                self.uses.push(line.name()?);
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
        let mut read = 0;
        let mut lines_with_ends = text.split_inclusive('\n').enumerate();
        let split = lines_with_ends.find_map(|(i, line)| {
            let head = read;
            read += line.len();
            (line.trim() == "code").then_some((i, head, read))
        });
        let (line, end, from) = split.unwrap_or((0, text.len(), text.len()));
        let (head, code, code_line) = (&text[..end], &text[from..], line + 2);
        let (mut top, mut rest) = (Head::default(), vec![]);
        let all = lines(head, "kernel", READ)?;
        for mut line in all.iter().cloned() {
            if !top
                .line(&mut line, operations)
                .map_err(|wrong| line.mistake(wrong))?
            {
                rest.push(line);
            }
        }
        let Head {
            kernel,
            operation,
            by_four,
            uses,
            tries,
            sizes,
            only,
        } = top;
        let (Some(kernel), Some(operation)) = (kernel, operation) else {
            return Err(Mistake::new(head, start(), NoOperation));
        };
        let mistake = |name: &str, kind| {
            let place = all.iter().find_map(|l| l.place_of(name));
            Mistake::new(head, place.unwrap_or(start()), kind)
        };
        let mut known = operation.size_names();
        for name in tries.iter().map(|t| &t.0).chain(sizes.iter().map(|s| &s.0)) {
            if known.contains(&name.as_str()) {
                return Err(mistake(name, NameTaken(name.clone())));
            }
            known.push(name);
        }
        let mut used = vec![];
        sizes.iter().for_each(|s| s.1.names(&mut used));
        only.iter()
            .for_each(|(a, b)| [a, b].iter().for_each(|e| e.names(&mut used)));
        if let Some(name) = used.iter().find(|n| !known.contains(n)) {
            return Err(mistake(name, UnknownName(name.to_string())));
        }
        for name in &by_four {
            if !operation
                .ports
                .iter()
                .any(|p| p.name == *name && p.kind == Kind::Half)
            {
                let half = operation.ports.iter().filter(|p| p.kind == Kind::Half);
                let close = close(name, half.map(|p| p.name.as_str()));
                let name = name.clone();
                return Err(mistake(&name.clone(), UnknownValue { name, close }));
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
            below: port.below.clone(),
            scaled: None,
        });
        let start = Schedule {
            values: values.collect(),
            kernels: vec![kernel.clone()],
            ..Schedule::default()
        };
        let alone = start.read(head, rest, &known)?;
        Ok(Kernel {
            name: kernel.name,
            code: code.to_string(),
            code_line,
            uses,
            operation,
            tries,
            sizes,
            only,
            alone,
        })
    }

    /// The same kernel, which schedules name otherwise.
    pub fn renamed(mut self, name: String) -> Kernel {
        for kernel in &mut self.alone.kernels {
            kernel.source.clone_from(&name);
        }
        self.name = name;
        self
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

    /// Whether the code reads this port only one place at a time. Trognon can then calculate what
    /// the kernel receives from the small numbers in memory.
    fn reads_each(&self, port: &str) -> bool {
        let array = format!("${port}_array");
        let mut after = self.code.split(array.as_str()).skip(1);
        after.all(|code| code.starts_with('['))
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
        let is_scaled = |port: usize| program.values[applied.values[port]].kind.is_scaled();
        if (0..ports.len()).any(|p| is_scaled(p) && !self.reads_each(&ports[p].name)) {
            return vec![];
        }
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
            .filter_map(|schedule| change.schedule(&schedule)?.with_values_once())
            .map(|schedule| schedule.stored_as(program))
            .collect()
    }
}

impl Schedule {
    /// The same schedule, where a value that several ports read is described once. Nothing when one
    /// port reads it one number at a time and another one four at a time.
    fn with_values_once(mut self) -> Option<Schedule> {
        let mut values: Vec<Value> = vec![];
        for value in self.values {
            match values.iter().find(|v| v.name == value.name) {
                Some(same) if same.kind != value.kind => return None,
                Some(_) => {}
                None => values.push(value),
            }
        }
        self.values = values;
        Some(self)
    }

    /// The same schedule, where each value of small numbers has the type it has in the program,
    /// and where its powers of two are in memory too.
    pub(crate) fn stored_as(mut self, program: &Program) -> Schedule {
        let find = |name: &str| program.named(name).map(|id| &program.values[id]);
        let mut values: Vec<Value> = vec![];
        for mut here in self.values {
            if let Some(value) = find(&here.name).filter(|v| v.kind.is_scaled()) {
                here.kind = value.kind.like(here.kind);
                here.scaled.clone_from(&value.scaled);
                let powers = value.scaled.as_deref().and_then(find);
                let powers = powers.expect("a value of the program");
                // A schedule only names what a line before describes.
                if values.iter().all(|v| v.name != powers.name) {
                    values.push(Value {
                        name: powers.name.clone(),
                        place: Place::Memory { rows: powers.rows },
                        kind: powers.kind,
                        row: powers.row,
                        below: None,
                        scaled: None,
                    });
                }
            }
            values.push(here);
        }
        self.values = values;
        self
    }
}
