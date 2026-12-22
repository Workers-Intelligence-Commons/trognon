//! Writes the compositions of a graph by itself: each operation apart, and joined
//! wherever the pieces that the kernels declare match (ADR 0031).
//!
//! A kernel that can give any piece of its result on demand is placed right before the one
//! that reads it, or right after the one that writes what it needs. The value between them
//! never goes to memory. The proofs in `rewrites::pieces` say why this keeps the result.

use crate::{
    assembly::{Brick, Composition, Link, Place, Step, Value},
    graph::{Graph, Id, Passage},
};

/// How the numbers of a piece are shared between the threads of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    /// Each thread in turn has four numbers side by side.
    Turn,
    /// In any other way.
    Any,
}

/// A rectangle of a value. Its corner is given by two expressions on indexes.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub value: Id,
    pub row: String,
    pub column: String,
    pub rows: u32,
    pub columns: u32,
    pub spread: Spread,
}

/// A step of a kernel, with what the generator has to know to join it.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Run {
        brick: String,
        part: String,
        arguments: Vec<String>,
    },
    Each {
        index: String,
        from: u32,
        to: u32,
        by: u32,
        acts: Vec<Act>,
    },
    Wait,
    /// From here on, the group needs this piece. It may read it again until it is done with
    /// `kept`: the columns from the first one, a multiple of their number, that it still needs.
    Needs {
        piece: Piece,
        kept: (String, u32),
    },
    /// This piece is now ready.
    Gives(Piece),
}

/// One way to do an operation, as its kernel declares it.
#[derive(Debug, Clone)]
pub struct Work {
    pub bricks: Vec<Brick>,
    /// Where each value of the brick sits when everything is in memory.
    pub links: Vec<Link>,
    /// The groups when the kernel runs alone.
    pub groups: Vec<(String, u32)>,
    pub acts: Vec<Act>,
    /// When the kernel can give any piece of its result by itself: what to put for `AT_ROW`
    /// and `AT_COLUMN` in `acts` when it runs alone. Otherwise the acts never hold them.
    pub on_demand: Option<[String; 2]>,
}

/// The corner of the piece asked from a kernel that works on demand.
pub const AT_ROW: &str = "at_row";
pub const AT_COLUMN: &str = "at_column";

/// Puts an expression in place of an index, wherever it appears.
fn put(text: &str, index: &str, by: &str) -> String {
    let mut result = String::new();
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        match word == index {
            true if by.contains(' ') && text != index => result += &format!("({by})"),
            true => result += by,
            false => result += &word,
        }
        word.clear();
        result.push(c);
    }
    result.pop();
    result
}

fn put_in_acts(acts: &[Act], change: &impl Fn(&str) -> String) -> Vec<Act> {
    let piece = |p: &Piece| Piece {
        row: change(&p.row),
        column: change(&p.column),
        ..p.clone()
    };
    acts.iter()
        .map(|act| match act {
            Act::Run {
                brick,
                part,
                arguments,
            } => Act::Run {
                brick: brick.clone(),
                part: part.clone(),
                arguments: arguments.iter().map(|a| change(a)).collect(),
            },
            Act::Each {
                index,
                from,
                to,
                by,
                acts,
            } => Act::Each {
                index: index.clone(),
                from: *from,
                to: *to,
                by: *by,
                acts: put_in_acts(acts, change),
            },
            Act::Wait => Act::Wait,
            Act::Needs { piece: p, kept } => Act::Needs {
                piece: piece(p),
                kept: (change(&kept.0), kept.1),
            },
            Act::Gives(p) => Act::Gives(piece(p)),
        })
        .collect()
}

/// A kernel being built, with the values its groups keep for themselves.
#[derive(Clone)]
struct Kernel {
    work: Work,
    kept: Vec<(Id, Place, u32)>,
    operations: Vec<usize>,
}

impl Kernel {
    fn alone(operation: usize, work: &Work) -> Kernel {
        Kernel {
            work: work.clone(),
            kept: vec![],
            operations: vec![operation],
        }
    }

    /// Fixes which piece each group does, for a kernel that would do any.
    fn settle(&mut self) {
        if let Some([row, column]) = self.work.on_demand.take() {
            self.work.acts = put_in_acts(&self.work.acts, &|e| {
                put(&put(e, AT_ROW, &row), AT_COLUMN, &column)
            });
        }
    }

    /// Keeps `value` in the group, where its numbers are counted from a corner.
    fn keep(&mut self, graph: &Graph, value: Id, place: Place, columns: u32, corner: [&str; 2]) {
        let from = |at: &str, corner: &str| match corner {
            "0" => at.to_string(),
            _ => format!("{at} - ({corner})"),
        };
        for link in self
            .work
            .links
            .iter_mut()
            .filter(|l| l.value == graph.values[value].name)
        {
            // An own value is a single row.
            if place != Place::Own {
                link.at_row = from(&link.at_row, corner[0]);
            }
            link.at_column = from(&link.at_column, corner[1]);
        }
        self.kept.push((value, place, columns));
    }

    fn absorb(&mut self, other: Kernel) {
        self.work.bricks.extend(other.work.bricks);
        self.work.links.extend(other.work.links);
        self.kept.extend(other.kept);
        self.operations.extend(other.operations);
    }

    /// Places `giver`, which works on demand, before the point where this kernel needs `value`.
    fn pull(&mut self, graph: &Graph, giver: &Kernel, value: Id) -> Option<()> {
        self.settle();
        let given = gives(&giver.work.acts, value)?;
        let (needed, (from, columns)) = needs(&self.work.acts, value)?;
        if columns % given.columns != 0 {
            return None;
        }
        let same = needed.spread == Spread::Turn && given.spread == Spread::Turn;
        let own = same && (given.rows, needed.rows) == (1, 1) && given.columns == needed.columns;
        let ask = |row: &str, column: &str| {
            put_in_acts(&giver.work.acts, &|e| {
                put(&put(e, AT_ROW, row), AT_COLUMN, column)
            })
        };
        let (place, corner) = if own {
            let made = ask(&needed.row, &needed.column);
            replace(&mut self.work.acts, value, &made);
            (Place::Own, needed.row.clone())
        } else {
            // All the columns at once, whole pieces side by side.
            let index = format!("across_{value}");
            let make = |row: &str| {
                let column = if from == "0" {
                    index.clone()
                } else {
                    format!("{from} + {index}")
                };
                let acts = ask(row, &column);
                vec![
                    Act::Each {
                        index: index.clone(),
                        from: 0,
                        to: columns,
                        by: given.columns,
                        acts,
                    },
                    Act::Wait,
                ]
            };
            let corner = cut(&mut self.work, &needed, &given, &make)?;
            (Place::Here { rows: given.rows }, corner)
        };
        self.absorb(giver.clone());
        self.keep(graph, value, place, columns, [&corner, &from]);
        Some(())
    }

    /// Places `user`, which works on demand, right after the point where this kernel gives `value`.
    fn push(&mut self, graph: &Graph, user: &Kernel, value: Id) -> Option<()> {
        self.settle();
        let given = gives(&self.work.acts, value)?;
        let (needed, _) = needs(&user.work.acts, value)?;
        let same = needed.spread == Spread::Turn && given.spread == Spread::Turn;
        let fits = (needed.rows, given.rows) == (1, 1) && needed.columns == given.columns;
        // The user must do the very piece it is asked for, not another one of its input.
        if !same || !fits || needed.row != AT_ROW || needed.column != AT_COLUMN {
            return None;
        }
        let mut made = put_in_acts(&user.work.acts, &|e| {
            put(&put(e, AT_ROW, &given.row), AT_COLUMN, &given.column)
        });
        replace(&mut made, value, &[]);
        after(&mut self.work.acts, value, &made);
        self.absorb(user.clone());
        self.keep(
            graph,
            value,
            Place::Own,
            given.columns,
            [&given.row, &given.column],
        );
        Some(())
    }

    fn composition(mut self, graph: &Graph) -> Composition {
        self.settle();
        let mut values: Vec<Value> = vec![];
        for (id, value) in graph.values.iter().enumerate() {
            if let Some((_, place, row)) = self.kept.iter().find(|k| k.0 == id) {
                values.push(Value {
                    place: *place,
                    row: *row,
                    ..value.clone()
                });
            } else if self.work.links.iter().any(|l| l.value == value.name) {
                values.push(value.clone());
            }
        }
        Composition {
            bricks: self.work.bricks,
            values,
            links: self.work.links,
            groups: self.work.groups,
            steps: steps(&self.work.acts),
        }
    }
}

fn steps(acts: &[Act]) -> Vec<Step> {
    acts.iter()
        .filter_map(|act| match act.clone() {
            Act::Run {
                brick,
                part,
                arguments,
            } => Some(Step::Run {
                brick,
                part,
                arguments,
            }),
            Act::Each {
                index,
                from,
                to,
                by,
                acts,
            } => Some(Step::Each {
                index,
                from,
                to,
                by,
                steps: steps(&acts),
            }),
            Act::Wait => Some(Step::Wait),
            Act::Needs { .. } | Act::Gives(_) => None,
        })
        .collect()
}

/// The only place where the value is needed, or nothing when there are several.
fn needs(acts: &[Act], value: Id) -> Option<(Piece, (String, u32))> {
    let mut found = vec![];
    visit(acts, &mut |act| {
        if let Act::Needs { piece, kept } = act
            && piece.value == value
        {
            found.push((piece.clone(), kept.clone()));
        }
    });
    (found.len() == 1).then(|| found.remove(0))
}

fn gives(acts: &[Act], value: Id) -> Option<Piece> {
    let mut found = vec![];
    visit(acts, &mut |act| {
        if let Act::Gives(piece) = act
            && piece.value == value
        {
            found.push(piece.clone());
        }
    });
    (found.len() == 1).then(|| found.remove(0))
}

fn visit(acts: &[Act], see: &mut impl FnMut(&Act)) {
    for act in acts {
        see(act);
        if let Act::Each { acts, .. } = act {
            visit(acts, see);
        }
    }
}

fn needs_here(act: &Act, value: Id) -> bool {
    matches!(act, Act::Needs { piece, .. } if piece.value == value)
}

/// Puts other acts where the value was needed.
fn replace(acts: &mut Vec<Act>, value: Id, by: &[Act]) {
    if let Some(at) = acts.iter().position(|a| needs_here(a, value)) {
        acts.splice(at..=at, by.iter().cloned());
    }
    for act in acts {
        if let Act::Each { acts, .. } = act {
            replace(acts, value, by);
        }
    }
}

fn after(acts: &mut Vec<Act>, value: Id, then: &[Act]) {
    if let Some(at) = acts
        .iter()
        .position(|a| matches!(a, Act::Gives(p) if p.value == value))
    {
        acts.splice(at + 1..at + 1, then.iter().cloned());
        return;
    }
    for act in acts {
        if let Act::Each { acts, .. } = act {
            after(acts, value, then);
        }
    }
}

/// Makes the value before the kernel needs it, by the rows a piece has. The loop over the rows
/// is cut in blocks, each one after its piece. Gives the first row that the group keeps.
fn cut(
    work: &mut Work,
    needed: &Piece,
    given: &Piece,
    make: &impl Fn(&str) -> Vec<Act>,
) -> Option<String> {
    let at = work.acts.iter().position(|act| {
        matches!(act, Act::Each { index, by, acts, .. }
            if *index == needed.row && *by == needed.rows && acts.first().is_some_and(|a| needs_here(a, needed.value)))
    })?;
    let Act::Each {
        index,
        from,
        to,
        by,
        acts,
    } = work.acts.remove(at)
    else {
        unreachable!()
    };
    if (to - from) % given.rows != 0 || given.rows % by != 0 {
        return None;
    }
    let (first, next) = (format!("{index}_first"), format!("{index}_next"));
    let row = format!("{first} + {next}");
    let change = |e: &str| put(e, &index, &row);
    for link in &mut work.links {
        (link.at_row, link.at_column) = (change(&link.at_row), change(&link.at_column));
    }
    let mut block = make(&first);
    let acts = put_in_acts(&acts[1..], &change);
    block.push(Act::Each {
        index: next,
        from: 0,
        to: given.rows,
        by,
        acts,
    });
    // Nobody may still read this block when the next one takes its place.
    block.push(Act::Wait);
    work.acts.insert(
        at,
        Act::Each {
            index: first.clone(),
            from,
            to,
            by: given.rows,
            acts: block,
        },
    );
    Some(first)
}

/// Joins the operations linked by these passages, or gives nothing when their pieces do not match.
fn kernels(graph: &Graph, works: &[&Work], joined: &[Passage]) -> Option<Vec<Kernel>> {
    let mut kernels: Vec<Option<Kernel>> = works
        .iter()
        .enumerate()
        .map(|(o, w)| Some(Kernel::alone(o, w)))
        .collect();
    let mut home: Vec<usize> = (0..works.len()).collect();
    let mut left = joined.to_vec();
    while !left.is_empty() {
        // Only a kernel that works on demand can move to another, so grow from one that does
        // not, or that already holds others. Without any, the last operation is as good.
        let single = |o: usize| {
            let kernel = kernels[home[o]].as_ref().unwrap();
            kernel.operations.len() == 1 && kernel.work.on_demand.is_some()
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
        if pulls {
            kernel.pull(graph, &moving, value)?
        } else {
            kernel.push(graph, &moving, value)?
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
        let touches =
            |o: &crate::graph::Operation, v: &Id| o.reads().contains(v) || o.writes().contains(v);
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
pub fn variants(graph: &Graph, works: &[Vec<Work>]) -> Vec<Vec<Composition>> {
    let passages = graph.passages();
    let mut found = vec![];
    let mut chosen: Vec<Vec<&Work>> = vec![vec![]];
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
                found.push(kernels.into_iter().map(|k| k.composition(graph)).collect());
            }
        }
    }
    found
}
