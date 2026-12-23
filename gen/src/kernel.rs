//! What a kernel says of itself, in one file with its code. It is written once for all the
//! sizes that the kernel suits (ADR 0035).
//!
//! ```text
//! trognon kernel 1
//! kernel product height=tile                its name and its settings
//! does matrix_product                       the operation, whose values and sizes have the same names here
//! try tile 4 16 32                          a size that Trognon may choose
//! size down = rows / tile                   a size calculated from others
//! only width = 64                           a size that has to be this one
//! uses halves                               what the hardware must have, in the words of the backend
//! ```
//!
//! Then comes a schedule that runs the kernel alone, where names of sizes can stand for
//! numbers. After a line with the word `code`, the rest of the file is the kernel itself.
//!
//! The schedule has to say which piece of each value the kernel needs or gives, with `needs` and
//! `gives`. A kernel that leaves one out is refused (ADR 0031).
//!
//! The code of several kernels can stand in the same shader, so every name that the code gives to
//! something outside a function starts with `$`, which becomes a prefix of its own. For a port
//! `left(row, term)`, Trognon writes functions that read it, whatever the type and the place of its
//! numbers:
//!
//! ```text
//! $left(row, term)                 one number
//! $left4(row, t)                   four numbers, from the one at 4 * t
//! $left_mine(row, column, count)   the four of this thread, in a piece of `count` numbers whose
//!                                  threads have four each, in turn. `column` is its first one,
//!                                  and a multiple of 4
//! ```
//!
//! `$result_put`, `$result4_put` and `$result_mine_put` take what to write as one more argument. A port
//! can have a limit, as in `left(row, term below terms)`. When a port has no
//! limit and its last index is the column itself, as in `x(row, column) = x[row, column]`, the
//! limit is the end of the row. Past the limit, a kernel reads zeros, and what it writes is lost.
//!
//! `$left_array`, `$left_at(row, term)` and `$left_row` are for the instructions that read memory by
//! themselves: an array of four numbers in each place, the place of a number, and the places in a
//! row. A kernel that uses them suits only `half` values that are read whole, with a multiple of
//! 4 numbers in a row.
//!
//! `$long` stands before a loop with many rounds, which a driver could otherwise write out for ever.
//! `trognon_add(x, count)` adds one or four numbers between `count` threads that follow one another,
//! which is a power of two. `trognon_add_before(x)` adds the whole numbers of the threads before this
//! one. All the threads of the group have to call them. The mathematical functions are `trognon_exp`,
//! `trognon_log`, `trognon_sqrt` and `trognon_tanh`, for one number or for four.
//!
//! The kernel does not suit an operation when a size does not come out whole.

use crate::{
    join::forget,
    mistake::{Mistake, MistakeKind::*, close},
    operation::{Operation, Operations, Role, start},
    program::Program,
    schedule::{self, Change, Place, Schedule, Step, Value},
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
        let values = operation.ports.iter().map(|port| Value {
            name: port.name.clone(),
            place: Place::Memory {
                rows: port.rows.clone(),
            },
            kind: port.kind,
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
        let (mut needs, mut gives) = (vec![], vec![]);
        described(&alone.steps, &mut needs, &mut gives);
        for port in &operation.ports {
            let missing = |said: &[&str]| !said.contains(&port.name.as_str());
            let needs = port.role != Role::Gives && missing(&needs);
            if needs || port.role != Role::Takes && missing(&gives) {
                let (value, word) = (port.name.clone(), if needs { "needs" } else { "gives" });
                // The text may never name this value.
                let named = all.iter().any(|l| l.place_of(&port.name).is_some());
                let near = if named { &port.name } else { &kernel.name };
                return Err(mistake(near, NotDescribed { value, word }));
            }
        }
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

    /// The operation that it does.
    pub fn operation(&self) -> &Operation {
        &self.operation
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
        Some(schedule)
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

    /// Whether the code reads or writes the memory of this port by itself.
    fn takes_memory(&self, port: &str) -> bool {
        self.code.contains(&format!("${port}_array"))
    }

    /// Each number that a line `try` gives to a setting, under the name of the setting.
    pub fn tried(&self) -> Vec<(&str, u32)> {
        let settings = &self.alone.kernels[0].settings;
        let of = |size: &str| {
            let mut all = settings.iter();
            let found = all.find(|s| s.1 == size);
            found.map(|s| s.0.as_str())
        };
        let tries = self
            .tries
            .iter()
            .filter_map(|(size, all)| Some((of(size)?, all)));
        tries
            .flat_map(|(name, all)| all.iter().map(move |n| (name, *n)))
            .collect()
    }

    /// The schedules that do an operation of a program, on its values. Their kernels and
    /// their indexes have names that no other operation has.
    pub fn works(&self, program: &Program, number: usize) -> Vec<Schedule> {
        let applied = &program.operations[number];
        if applied.operation.name != self.operation.name {
            return vec![];
        }
        let ports = &self.operation.ports;
        let port = |name: &str| ports.iter().position(|p| p.name == name).unwrap();
        let value = |name: &str| program.values[applied.values[port(name)]].name.clone();
        let plain = |port: usize| {
            let value = &program.values[applied.values[port]];
            value.scaled.is_none() && value.row.is_multiple_of(4) && applied.views[port].is_whole()
        };
        if (0..ports.len()).any(|p| !plain(p) && self.takes_memory(&ports[p].name)) {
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
        let mut works = vec![];
        for sizes in self.choices(&applied.sizes) {
            let Some(before) = self.with(&sizes) else {
                continue;
            };
            let Some(mut work) = change.schedule(&before) else {
                continue;
            };
            work.values = program.memory(&applied.touches());
            for (link, before) in work.links.iter_mut().zip(&before.links) {
                let port = port(&before.value);
                let (id, view) = (applied.values[port], &applied.views[port]);
                let last = link.indexes.last().map(|i| Expression::name(i));
                if link.below.is_none() && Some(&link.at_column) == last.as_ref() {
                    let [row, _] = program.viewed(id, view);
                    link.below = row.map(Expression::Number);
                }
                [link.at_row, link.at_column] =
                    program.place(id, view, &link.at_row, &link.at_column);
            }
            // What is said of a value holds for the whole of it, not for what is chosen there.
            for id in applied
                .touches()
                .into_iter()
                .filter(|v| !applied.is_whole(*v))
            {
                forget(&mut work.steps, &program.values[id].name);
            }
            works.push(work);
        }
        works
    }
}

/// The values that these steps say something of.
fn described<'a, N>(steps: &'a [Step<N>], needs: &mut Vec<&'a str>, gives: &mut Vec<&'a str>) {
    for step in steps {
        match step {
            Step::Needs { piece, .. } => needs.push(&piece.value),
            Step::Gives(piece) => gives.push(&piece.value),
            Step::Each { steps, .. } => described(steps, needs, gives),
            Step::Run { .. } | Step::Wait => {}
        }
    }
}
