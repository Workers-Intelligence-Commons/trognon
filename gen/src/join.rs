//! Writes the compositions of a graph by itself: each operation apart, and joined
//! wherever the pieces that the kernels declare match (ADR 0031).
//!
//! A kernel that can give any piece of its result on demand is placed right before the one
//! that reads it, or right after the one that writes what it needs. The value between them
//! never goes to memory. The proofs in `rewrites::pieces` say why this keeps the result.

use crate::{
    assembly::{Composition, Kept, Piece, Place, Spread, Step, change_names},
    graph::{Graph, Id, Operation, Passage},
};

/// Puts expressions in place of indexes, wherever they appear.
fn put(text: &str, changes: &[(&str, &str)]) -> String {
    change_names(text, |name| {
        let (_, by) = changes.iter().find(|c| c.0 == name)?;
        let alone = !by.contains(' ') || text == name;
        Some(if alone {
            by.to_string()
        } else {
            format!("({by})")
        })
    })
}

fn put_in_steps(steps: &[Step], changes: &[(&str, &str)]) -> Vec<Step> {
    let same = |name: &str| name.to_string();
    let change = |text: &str| put(text, changes);
    steps
        .iter()
        .map(|s| s.changed(&same, &same, &change))
        .collect()
}

impl Composition {
    /// The same, where each group does the piece that is its own when nobody asks for another.
    pub fn alone(&self) -> Composition {
        let asks: Vec<_> = self
            .asks
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        Composition {
            steps: put_in_steps(&self.steps, &asks),
            asks: vec![],
            ..self.clone()
        }
    }

    /// The steps that do the piece with this corner. Nothing when they cannot do any piece.
    fn asked(&self, row: &str, column: &str) -> Option<Vec<Step>> {
        let [(r, _), (c, _)] = self.asks.as_slice() else {
            return None;
        };
        Some(put_in_steps(&self.steps, &[(r, row), (c, column)]))
    }
}

/// A kernel being built, and the operations it does.
#[derive(Clone)]
struct Kernel {
    work: Composition,
    operations: Vec<usize>,
}

impl Kernel {
    /// Keeps a value in the group, where its numbers are counted from a corner.
    fn keep(&mut self, value: &str, place: Place, columns: u32, corner: [&str; 2]) {
        let from = |at: &str, corner: &str| match corner {
            "0" => at.to_string(),
            _ => format!("{at} - ({corner})"),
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

    fn absorb(&mut self, other: Kernel) {
        self.work.bricks.extend(other.work.bricks);
        self.work.links.extend(other.work.links);
        for value in other.work.values {
            if !self.work.values.iter().any(|v| v.name == value.name) {
                self.work.values.push(value);
            }
        }
        self.operations.extend(other.operations);
    }

    /// Places `giver`, which works on demand, before the point where this kernel needs `value`.
    fn pull(&mut self, giver: &Kernel, value: &str) -> Option<()> {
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
            let make = |row: &str| {
                let column = if from == "0" {
                    index.clone()
                } else {
                    format!("{from} + {index}")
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
        self.absorb(giver.clone());
        self.keep(value, place, columns, [&corner, &from]);
        Some(())
    }

    /// Places `user`, which works on demand, right after the point where this kernel gives `value`.
    fn push(&mut self, user: &Kernel, value: &str) -> Option<()> {
        self.work = self.work.alone();
        let given = gives(&self.work.steps, value)?;
        let (needed, _) = needs(&user.work.steps, value)?;
        let [row, column] = user.work.asks.as_slice() else {
            return None;
        };
        let same = needed.spread == Spread::Turn && given.spread == Spread::Turn;
        let fits = (needed.rows, given.rows) == (1, 1) && needed.columns == given.columns;
        // The user must do the very piece it is asked for, not another one of its input.
        if !same || !fits || [&needed.row, &needed.column] != [&row.0, &column.0] {
            return None;
        }
        let mut made = user.work.asked(&given.row, &given.column)?;
        replace(&mut made, value, &[]);
        after(&mut self.work.steps, value, &made);
        self.absorb(user.clone());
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
    work: &mut Composition,
    needed: &Piece,
    given: &Piece,
    make: &impl Fn(&str) -> Option<Vec<Step>>,
) -> Option<String> {
    let at = work.steps.iter().position(|step| {
        matches!(step, Step::Each { index, by, steps, .. }
            if *index == needed.row && *by == needed.rows && steps.first().is_some_and(|a| needs_here(a, &needed.value)))
    })?;
    let Step::Each {
        index,
        from,
        to,
        by,
        steps,
    } = work.steps.remove(at)
    else {
        unreachable!()
    };
    if (to - from) % given.rows != 0 || given.rows % by != 0 {
        return None;
    }
    let (first, next) = (format!("{index}_first"), format!("{index}_next"));
    let row = format!("{first} + {next}");
    let change = |e: &str| put(e, &[(&index, &row)]);
    for link in &mut work.links {
        (link.at_row, link.at_column) = (change(&link.at_row), change(&link.at_column));
    }
    let mut block = make(&first)?;
    let steps = put_in_steps(&steps[1..], &[(&index, &row)]);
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
            index: first.clone(),
            from,
            to,
            by: given.rows,
            steps: block,
        },
    );
    Some(first)
}

/// Joins the operations linked by these passages, or gives nothing when their pieces do not match.
fn kernels(graph: &Graph, works: &[&Composition], joined: &[Passage]) -> Option<Vec<Kernel>> {
    let mut kernels: Vec<Option<Kernel>> = works
        .iter()
        .enumerate()
        .map(|(o, w)| {
            Some(Kernel {
                work: (*w).clone(),
                operations: vec![o],
            })
        })
        .collect();
    let mut home: Vec<usize> = (0..works.len()).collect();
    let mut left = joined.to_vec();
    while !left.is_empty() {
        // Only a kernel that works on demand can move to another, so grow from one that does
        // not, or that already holds others. Without any, the last operation is as good.
        let single = |o: usize| {
            let kernel = kernels[home[o]].as_ref().unwrap();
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
        let (guest, host) = (home[guest], home[host]);
        let moving = kernels[guest].take()?;
        let kernel = kernels[host].as_mut()?;
        // Inside a kernel, groups run in any order. Only the value that passes may be written
        // by one operation and used by the other.
        let apart = |a: &usize, b: &usize| {
            let (a, b) = (&graph.operations[*a], &graph.operations[*b]);
            a.writes()
                .iter()
                .all(|v| *v == value || !(b.reads().contains(v) || b.writes().contains(v)))
        };
        let quiet = |a: &Kernel, b: &Kernel| {
            a.operations
                .iter()
                .all(|a| b.operations.iter().all(|b| apart(a, b)))
        };
        if !quiet(&moving, kernel) || !quiet(kernel, &moving) {
            return None;
        }
        let value = graph.values[value].name.as_str();
        if pulls {
            kernel.pull(&moving, value)?
        } else {
            kernel.push(&moving, value)?
        }
        home.iter_mut()
            .filter(|h| **h == guest)
            .for_each(|h| *h = host);
    }
    in_order(graph, kernels.into_iter().flatten().collect())
}

/// Each kernel after those it needs. Nothing when two need each other.
fn in_order(graph: &Graph, mut waiting: Vec<Kernel>) -> Option<Vec<Kernel>> {
    let mut done: Vec<Kernel> = vec![];
    // Two operations that touch the same value, one of them changing it, keep their order.
    let before = |a: usize, b: usize| {
        let (first, second) = (&graph.operations[a], &graph.operations[b]);
        let touches = |o: &Operation, v: &Id| o.reads().contains(v) || o.writes().contains(v);
        a < b
            && (first.writes().iter().any(|v| touches(second, v))
                || second.writes().iter().any(|v| touches(first, v)))
    };
    while !waiting.is_empty() {
        let ready = (0..waiting.len()).find(|k| {
            (0..waiting.len()).filter(|other| other != k).all(|other| {
                let (first, second) = (&waiting[other].operations, &waiting[*k].operations);
                !first.iter().any(|a| second.iter().any(|b| before(*a, *b)))
            })
        })?;
        done.push(waiting.remove(ready));
    }
    Some(done)
}

/// Every way to calculate the graph: with each choice of works, and each choice of what is
/// joined. `works` holds the ways to do each operation. Each result runs in order.
pub fn variants(graph: &Graph, works: &[Vec<Composition>]) -> Vec<Vec<Composition>> {
    let passages = graph.passages();
    let mut found = vec![];
    let mut chosen: Vec<Vec<&Composition>> = vec![vec![]];
    for ways in works {
        chosen = chosen
            .iter()
            .flat_map(|c| ways.iter().map(|w| [&c[..], &[w]].concat()))
            .collect();
    }
    for works in &chosen {
        for set in 0..1u32 << passages.len() {
            let joined: Vec<_> = (0..passages.len())
                .filter(|p| set >> p & 1 == 1)
                .map(|p| passages[p])
                .collect();
            if let Some(kernels) = kernels(graph, works, &joined) {
                found.push(kernels.into_iter().map(|k| k.work.alone()).collect());
            }
        }
    }
    found
}
