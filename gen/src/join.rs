//! Joins the schedules of several operations into one, wherever the pieces that the kernels declare match (ADR 0031, ADR 0036).
//!
//! A kernel that can give any piece of its result on demand is placed right before the one
//! that reads it, or right after the one that writes what it needs. The value between them
//! never goes to memory. The proofs in `rewrites::pieces` say why this keeps the result.

use crate::{
    program::{Passage, Program},
    schedule::{Change, Kept, Piece, Place, Schedule, Spread, Step},
    text::{Expression, Sign},
};
use std::collections::BTreeMap;

/// Puts expressions in place of indexes, wherever they appear.
fn by_name<'a>(
    changes: &'a [(&'a str, &'a Expression)],
) -> impl Fn(&str) -> Option<Expression> + 'a {
    |name| changes.iter().find(|c| c.0 == name).map(|c| c.1.clone())
}

fn put_in_steps(steps: &[Step], changes: &[(&str, &Expression)]) -> Vec<Step> {
    let same = |name: &str| name.to_string();
    let change = Change {
        kernel: &same,
        value: &same,
        name: &by_name(changes),
        size: &|n: &u32| Some(*n),
    };
    change.steps(steps).expect("each size is a number already")
}

impl Schedule {
    /// The same, where each group does the piece that is its own when nobody asks for another.
    pub fn alone(&self) -> Schedule {
        let asks: Vec<_> = self.asks.iter().map(|(a, b)| (a.as_str(), b)).collect();
        Schedule {
            steps: put_in_steps(&self.steps, &asks),
            asks: vec![],
            ..self.clone()
        }
    }

    /// The steps that do the piece with this corner. Nothing when they cannot do any piece.
    fn asked(&self, row: &Expression, column: &Expression) -> Option<Vec<Step>> {
        let [(r, _), (c, _)] = self.asks.as_slice() else {
            return None;
        };
        Some(put_in_steps(&self.steps, &[(r, row), (c, column)]))
    }
}

/// A schedule being built, and the operations it does.
#[derive(Clone)]
struct Draft {
    work: Schedule,
    operations: Vec<usize>,
}

impl Draft {
    /// Keeps a value in the group, where its numbers are counted from a corner.
    fn keep(&mut self, value: &str, place: Place, columns: u32, corner: [&Expression; 2]) {
        let from = |at: &Expression, corner: &Expression| match corner {
            Expression::Number(0) => at.clone(),
            _ => Expression::pair(at.clone(), Sign::Minus, corner.clone()),
        };
        for link in self.work.links.iter_mut().filter(|l| l.value == value) {
            // An own value is a single row.
            if place != Place::Own {
                link.at_row = from(&link.at_row, corner[0]);
            }
            link.at_column = from(&link.at_column, corner[1]);
        }
        for kept in self.work.values.iter_mut().filter(|v| v.name == value) {
            (kept.place, kept.row) = (place, columns);
        }
        // The value no longer leaves the group, so there is nothing left to join there.
        forget(&mut self.work.steps, value);
    }

    /// Nothing when the two read the same value by different numbers at once.
    fn absorb(&mut self, other: Draft) -> Option<()> {
        self.work.kernels.extend(other.work.kernels);
        self.work.links.extend(other.work.links);
        for value in other.work.values {
            match self.work.values.iter().find(|v| v.name == value.name) {
                Some(same) if same.kind != value.kind => return None,
                Some(_) => {}
                None => self.work.values.push(value),
            }
        }
        self.operations.extend(other.operations);
        Some(())
    }

    /// Places `giver`, which works on demand, before the point where this kernel needs `value`.
    fn pull(&mut self, giver: &Draft, value: &str) -> Option<()> {
        self.work = self.work.alone();
        let given = gives(&giver.work.steps, value)?;
        let (needed, Kept { from, columns }) = needs(&self.work.steps, value)?;
        if columns % given.columns != 0 {
            return None;
        }
        let same = needed.spread == Spread::Turn && given.spread == Spread::Turn;
        let own = same && (given.rows, needed.rows) == (1, 1) && given.columns == needed.columns;
        let (place, corner) = if own {
            let made = giver.work.asked(&needed.row, &needed.column)?;
            replace(&mut self.work.steps, value, &made);
            (Place::Own, needed.row.clone())
        } else {
            // All the columns at once, whole pieces side by side.
            let index = format!("{value}_across");
            let make = |row: &Expression| {
                let across = Expression::name(&index);
                let column = match from {
                    Expression::Number(0) => across,
                    _ => Expression::pair(from.clone(), Sign::Plus, across),
                };
                let steps = giver.work.asked(row, &column)?;
                let (from, to, by) = (0, columns, given.columns);
                Some(vec![
                    Step::Each {
                        index: index.clone(),
                        from,
                        to,
                        by,
                        steps,
                    },
                    Step::Wait,
                ])
            };
            let corner = cut(&mut self.work, &needed, &given, &make)?;
            (Place::Here { rows: given.rows }, corner)
        };
        self.absorb(giver.clone())?;
        self.keep(value, place, columns, [&corner, &from]);
        Some(())
    }

    /// Places `user`, which works on demand, right after the point where this kernel gives `value`.
    fn push(&mut self, user: &Draft, value: &str) -> Option<()> {
        self.work = self.work.alone();
        let given = gives(&self.work.steps, value)?;
        let (needed, _) = needs(&user.work.steps, value)?;
        let [row, column] = user.work.asks.as_slice() else {
            return None;
        };
        let same = needed.spread == Spread::Turn && given.spread == Spread::Turn;
        let fits = (needed.rows, given.rows) == (1, 1) && needed.columns == given.columns;
        // The user must do the very piece it is asked for, not another one of its input.
        if !same
            || !fits
            || [&needed.row, &needed.column]
                != [row, column]
                    .map(|asked| Expression::name(&asked.0))
                    .each_ref()
        {
            return None;
        }
        let mut made = user.work.asked(&given.row, &given.column)?;
        replace(&mut made, value, &[]);
        after(&mut self.work.steps, value, &made);
        self.absorb(user.clone())?;
        self.keep(
            value,
            Place::Own,
            given.columns,
            [&given.row, &given.column],
        );
        Some(())
    }
}

/// The only place where the value is needed, or nothing when there are several.
fn needs(steps: &[Step], value: &str) -> Option<(Piece, Kept)> {
    let mut found = vec![];
    visit(steps, &mut |step| {
        if let Step::Needs { piece, kept } = step
            && piece.value == value
        {
            found.push((piece.clone(), kept.clone()));
        }
    });
    (found.len() == 1).then(|| found.remove(0))
}

fn gives(steps: &[Step], value: &str) -> Option<Piece> {
    let mut found = vec![];
    visit(steps, &mut |step| {
        if let Step::Gives(piece) = step
            && piece.value == value
        {
            found.push(piece.clone());
        }
    });
    (found.len() == 1).then(|| found.remove(0))
}

fn visit(steps: &[Step], see: &mut impl FnMut(&Step)) {
    for step in steps {
        see(step);
        if let Step::Each { steps, .. } = step {
            visit(steps, see);
        }
    }
}

fn needs_here(step: &Step, value: &str) -> bool {
    matches!(step, Step::Needs { piece, .. } if piece.value == value)
}

/// Puts other steps where the value was needed.
fn replace(steps: &mut Vec<Step>, value: &str, by: &[Step]) {
    if let Some(at) = steps.iter().position(|a| needs_here(a, value)) {
        steps.splice(at..=at, by.iter().cloned());
    }
    for step in steps {
        if let Step::Each { steps, .. } = step {
            replace(steps, value, by);
        }
    }
}

fn after(steps: &mut Vec<Step>, value: &str, then: &[Step]) {
    if let Some(at) = steps
        .iter()
        .position(|a| matches!(a, Step::Gives(p) if p.value == value))
    {
        steps.splice(at + 1..at + 1, then.iter().cloned());
        return;
    }
    for step in steps {
        if let Step::Each { steps, .. } = step {
            after(steps, value, then);
        }
    }
}

/// Removes what is said of a value to join it.
fn forget(steps: &mut Vec<Step>, value: &str) {
    steps.retain(
        |s| !matches!(s, Step::Needs { piece, .. } | Step::Gives(piece) if piece.value == value),
    );
    for step in steps {
        if let Step::Each { steps, .. } = step {
            forget(steps, value);
        }
    }
}

/// Makes the value before the kernel needs it, by the rows a piece has. The loop over the rows
/// is cut in blocks, each one after its piece. Gives the first row that the group keeps.
fn cut(
    work: &mut Schedule,
    needed: &Piece,
    given: &Piece,
    make: &impl Fn(&Expression) -> Option<Vec<Step>>,
) -> Option<Expression> {
    // A kernel says what it needs of each value before it does anything else.
    let first = |steps: &[Step]| {
        let mut needs = steps.iter().take_while(|s| matches!(s, Step::Needs { .. }));
        needs.any(|s| needs_here(s, &needed.value))
    };
    let at = work.steps.iter().position(|step| {
        matches!(step, Step::Each { index, by, steps, .. }
            if Expression::name(index) == needed.row && *by == needed.rows && first(steps))
    })?;
    let Step::Each {
        index,
        from,
        to,
        by,
        mut steps,
    } = work.steps.remove(at)
    else {
        unreachable!()
    };
    if (to - from) % given.rows != 0 || given.rows % by != 0 {
        return None;
    }
    let (first, next) = (format!("{index}_first"), format!("{index}_next"));
    let start = Expression::name(&first);
    let row = Expression::pair(start.clone(), Sign::Plus, Expression::name(&next));
    let changes = [(index.as_str(), &row)];
    for link in &mut work.links {
        (link.at_row, link.at_column) = (
            link.at_row.put(&by_name(&changes)),
            link.at_column.put(&by_name(&changes)),
        );
    }
    let mut block = make(&start)?;
    replace(&mut steps, &needed.value, &[]);
    let steps = put_in_steps(&steps, &changes);
    block.push(Step::Each {
        index: next,
        from: 0,
        to: given.rows,
        by,
        steps,
    });
    // Nobody may still read this block when the next one takes its place.
    block.push(Step::Wait);
    work.steps.insert(
        at,
        Step::Each {
            index: first,
            from,
            to,
            by: given.rows,
            steps: block,
        },
    );
    Some(start)
}

/// One schedule for these operations, each done by the schedule beside it, where all these
/// passages are joined. Nothing when their pieces do not match.
pub fn join(
    program: &Program,
    works: &[(usize, &Schedule)],
    joined: &[Passage],
) -> Option<Schedule> {
    let alone = |(o, work): &(usize, &Schedule)| {
        Some(Draft {
            work: (*work).clone(),
            operations: vec![*o],
        })
    };
    let mut drafts: Vec<Option<Draft>> = works.iter().map(alone).collect();
    let mut home: BTreeMap<usize, usize> =
        works.iter().enumerate().map(|(i, w)| (w.0, i)).collect();
    let mut left = joined.to_vec();
    while !left.is_empty() {
        // Only a kernel that works on demand can move to another, so grow from one that does
        // not, or that already holds others. Without any, the last operation is as good.
        let single = |o: usize| {
            let kernel = drafts[home[&o]].as_ref().unwrap();
            kernel.operations.len() == 1 && !kernel.work.asks.is_empty()
        };
        let at = left
            .iter()
            .position(|p| single(p.from) != single(p.to))
            .or_else(|| left.iter().rposition(|p| single(p.from) && single(p.to)))?;
        let Passage { from, to, value } = left.remove(at);
        let (guest, host, pulls) = if single(from) {
            (from, to, true)
        } else {
            (to, from, false)
        };
        let (guest, host) = (home[&guest], home[&host]);
        let moving = drafts[guest].take()?;
        let kernel = drafts[host].as_mut()?;
        // Inside a kernel, groups run in any order. Only the value that passes may be written
        // by one operation and used by the other.
        let apart = |a: &usize, b: &usize| {
            let (a, b) = (&program.operations[*a], &program.operations[*b]);
            a.writes()
                .iter()
                .all(|v| *v == value || !(b.reads().contains(v) || b.writes().contains(v)))
        };
        let quiet = |a: &Draft, b: &Draft| {
            a.operations
                .iter()
                .all(|a| b.operations.iter().all(|b| apart(a, b)))
        };
        if !quiet(&moving, kernel) || !quiet(kernel, &moving) {
            return None;
        }
        let value = program.values[value].name.as_str();
        if pulls {
            kernel.pull(&moving, value)?
        } else {
            kernel.push(&moving, value)?
        }
        home.values_mut()
            .filter(|h| **h == guest)
            .for_each(|h| *h = host);
    }
    // Two operations can already be in the same schedule when their passage comes.
    let mut done = drafts.into_iter().flatten();
    let only = done.next()?;
    done.next().is_none().then(|| only.work.alone())
}
