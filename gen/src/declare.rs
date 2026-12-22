//! What a brick says of itself: the composition that runs it alone, written once for every
//! size. The sizes live apart, in a small map made for each operation of a graph.
//!
//! ```text
//! operation mix                             the operation that the brick covers
//! try height 4 16 32                        a size that Trognon may choose
//! size parts = width / 256                  a size calculated from others
//! number floor                              what the operation says besides its values
//! ```
//!
//! What follows is a composition where the name of a size can stand for a number. Its values
//! in memory have the names that the operation gives them, and they fix the other sizes. The
//! brick does not suit an operation when a size does not come out whole, or when a value has
//! other sizes than the ones declared.

use crate::{
    assembly::{
        Composition, Kept, Mistake,
        MistakeKind::{NameTaken, NotUnderstood},
        Piece, Step, change_names,
    },
    graph::Graph,
};
use std::collections::BTreeMap;

/// The number of each named size, as it is written.
pub type Sizes = BTreeMap<String, String>;

#[derive(Debug, Clone)]
pub struct Declaration {
    pub operation: String,
    tries: Vec<(String, Vec<String>)>,
    /// Each size with its formula, in the order they are calculated.
    formulas: Vec<(String, String)>,
    numbers: Vec<String>,
    /// The values in memory: name, type, numbers in a row, rows.
    values: Vec<[String; 4]>,
    /// The composition, on the same lines as in the declaration.
    body: String,
}

impl Declaration {
    pub fn parse(text: &str) -> Result<Declaration, Mistake> {
        let mut declaration = Declaration {
            operation: String::new(),
            tries: vec![],
            formulas: vec![],
            numbers: vec![],
            values: vec![],
            body: String::new(),
        };
        for (i, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            let words: Vec<&str> = line.split_whitespace().collect();
            let mut own = true;
            match words.as_slice() {
                ["operation", name] => declaration.operation = name.to_string(),
                ["try", name, values @ ..] if !values.is_empty() => {
                    let values = values.iter().map(|v| v.to_string()).collect();
                    declaration.tries.push((name.to_string(), values));
                }
                ["size", name, "=", _, ..] => {
                    let formula = line.split_once(" = ").unwrap().1.to_string();
                    declaration.formulas.push((name.to_string(), formula));
                }
                ["number", name] => declaration.numbers.push(name.to_string()),
                ["operation" | "try" | "size" | "number", ..] => {
                    return Err(Mistake {
                        line: i + 1,
                        kind: NotUnderstood,
                    });
                }
                ["memory", name, kind, row, "x", rows] => {
                    declaration
                        .values
                        .push([name, kind, row, rows].map(|w| w.to_string()));
                    own = false;
                }
                _ => own = false,
            }
            declaration.body += if own { "" } else { line };
            declaration.body += "\n";
        }
        // One name for a size and a value would leave no way to tell them apart.
        let taken = text.lines().position(|line| {
            let mut words = line.split_whitespace();
            words.next() == Some("memory")
                && words.next().is_some_and(|name| declaration.is_size(name))
        });
        if let Some(i) = taken {
            return Err(Mistake {
                line: i + 1,
                kind: NameTaken,
            });
        }
        // Any number shows the mistakes, so whoever writes a brick sees them at once.
        let mut sizes: Sizes = declaration
            .free()
            .map(|n| (n.clone(), "1".to_string()))
            .collect();
        let named = declaration
            .tries
            .iter()
            .map(|t| &t.0)
            .chain(declaration.formulas.iter().map(|f| &f.0))
            .chain(&declaration.numbers);
        sizes.extend(named.map(|n| (n.clone(), "1".to_string())));
        declaration.with(&sizes)?;
        Ok(declaration)
    }

    fn is_size(&self, name: &str) -> bool {
        self.free().any(|n| n == name)
            || self.tries.iter().any(|t| t.0 == name)
            || self.formulas.iter().any(|f| f.0 == name)
            || self.numbers.iter().any(|n| n == name)
    }

    /// The sizes that the values of an operation fix.
    fn free(&self) -> impl Iterator<Item = &String> {
        let known = |n: &String| {
            self.tries.iter().any(|t| t.0 == *n) || self.formulas.iter().any(|f| f.0 == *n)
        };
        let sizes = self.values.iter().flat_map(|[_, _, row, rows]| [row, rows]);
        sizes.filter(move |s| s.starts_with(|c: char| c.is_ascii_lowercase()) && !known(s))
    }

    /// The composition for these sizes.
    pub fn with(&self, sizes: &Sizes) -> Result<Composition, Mistake> {
        let mut text = String::new();
        for (i, word) in split_names(&self.body) {
            // What follows a dot names a port or a part, and what touches `=` names a setting.
            let other =
                self.body[..i].ends_with('.') || self.body[i + word.len()..].starts_with('=');
            text += sizes
                .get(word)
                .filter(|_| !other)
                .map_or(word, String::as_str);
        }
        Composition::parse(&text)
    }

    /// Every choice of sizes for an operation whose values have these types, rows and numbers
    /// in a row. `numbers` holds what the operation says besides its values.
    fn sizes(&self, given: &[(&str, &str, u32, u32)], numbers: &[(&str, &str)]) -> Vec<Sizes> {
        let mut fixed: Sizes = numbers
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect();
        if !self.numbers.iter().all(|n| fixed.contains_key(n)) {
            return vec![];
        }
        let free: Vec<&String> = self.free().collect();
        for [name, kind, row, rows] in &self.values {
            let Some(value) = given.iter().find(|g| g.0 == name) else {
                return vec![];
            };
            if value.1 != kind {
                return vec![];
            }
            for (size, number) in [(row, value.2), (rows, value.3)] {
                if free.contains(&size) {
                    fixed.insert(size.clone(), number.to_string());
                }
            }
        }
        let mut all = vec![fixed];
        for (name, tried) in &self.tries {
            let with = |sizes: &Sizes, v: &String| {
                let mut sizes = sizes.clone();
                sizes.insert(name.clone(), v.clone());
                sizes
            };
            all = all
                .iter()
                .flat_map(|s| tried.iter().map(|v| with(s, v)))
                .collect();
        }
        all.retain_mut(|sizes| {
            for (name, formula) in &self.formulas {
                let Some(number) = calculate(formula, sizes) else {
                    return false;
                };
                sizes.insert(name.clone(), number.to_string());
            }
            let is = |size: &String, number: u32| calculate(size, sizes) == Some(number);
            self.values.iter().all(|[name, _, row, rows]| {
                given
                    .iter()
                    .any(|g| g.0 == name && is(row, g.2) && is(rows, g.3))
            })
        });
        all
    }

    /// The compositions that do an operation of a graph, on its values. Their bricks and
    /// their indexes have names that no other operation has.
    pub fn works(&self, graph: &Graph, number: usize) -> Result<Vec<Composition>, Mistake> {
        let operation = &graph.operations[number];
        if operation.name() != self.operation {
            return Ok(vec![]);
        }
        let ports = operation.values();
        let given: Vec<_> = ports
            .iter()
            .map(|(name, id)| {
                (
                    *name,
                    graph.values[*id].kind.name(),
                    graph.row(*id),
                    graph.rows(*id),
                )
            })
            .collect();
        let value = |name: &str| {
            let port = ports.iter().find(|p| p.0 == name);
            port.map_or(name.to_string(), |p| graph.values[p.1].name.clone())
        };
        let all = self.sizes(&given, &operation.numbers());
        all.iter()
            .map(|sizes| Ok(self.with(sizes)?.renamed(number, &value)))
            .collect()
    }
}

/// Cuts a text between its names and the rest, each piece with where it starts.
fn split_names(text: &str) -> Vec<(usize, &str)> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (mut pieces, mut start, mut before) = (vec![], 0, None);
    for (i, c) in text.char_indices() {
        if before.is_some_and(|b| b != in_name(c)) {
            pieces.push((start, &text[start..i]));
            start = i;
        }
        before = Some(in_name(c));
    }
    pieces.push((start, &text[start..]));
    pieces
}

/// The whole number that a formula gives. Nothing when a division leaves a rest, when a name
/// is unknown, or when the result is not a size.
fn calculate(formula: &str, sizes: &Sizes) -> Option<u32> {
    let text = change_names(formula, |name| sizes.get(name).cloned());
    let text = text.replace('(', " ( ").replace(')', " ) ");
    let mut words = text.split_whitespace().peekable();
    let result = sum(&mut words)?;
    (words.next().is_none() && result > 0).then_some(result)
}

type Words<'a> = std::iter::Peekable<std::str::SplitWhitespace<'a>>;

fn sum(words: &mut Words) -> Option<u32> {
    let mut left = product(words)?;
    while let Some(sign) = words.next_if(|w| ["+", "-"].contains(w)) {
        let right = product(words)?;
        left = if sign == "+" {
            left.checked_add(right)?
        } else {
            left.checked_sub(right)?
        };
    }
    Some(left)
}

fn product(words: &mut Words) -> Option<u32> {
    let mut left = single(words)?;
    while let Some(sign) = words.next_if(|w| ["*", "/"].contains(w)) {
        let right = single(words)?;
        left = match sign {
            "*" => left.checked_mul(right)?,
            _ if right != 0 && left % right == 0 => left / right,
            _ => return None,
        };
    }
    Some(left)
}

fn single(words: &mut Words) -> Option<u32> {
    match words.next()? {
        "(" => sum(words).filter(|_| words.next() == Some(")")),
        word => word.parse().ok(),
    }
}

impl Composition {
    /// Puts `number` after the name of each brick and each index, and changes the values.
    fn renamed(mut self, number: usize, value: &impl Fn(&str) -> String) -> Composition {
        let brick = |name: &str| format!("{name}_{number}");
        let mut indexes: Vec<String> = self.groups.iter().map(|g| g.0.clone()).collect();
        indexes.extend(self.asks.iter().map(|a| a.0.clone()));
        fn find(steps: &[Step], indexes: &mut Vec<String>) {
            for step in steps {
                if let Step::Each { index, steps, .. } = step {
                    indexes.push(index.clone());
                    find(steps, indexes);
                }
            }
        }
        find(&self.steps, &mut indexes);
        let index = |name: &str| {
            indexes
                .iter()
                .any(|i| i == name)
                .then(|| format!("{name}_{number}"))
        };
        let expression = |text: &str| change_names(text, index);
        for b in &mut self.bricks {
            b.name = brick(&b.name);
        }
        for v in &mut self.values {
            v.name = value(&v.name);
        }
        for link in &mut self.links {
            // Inside a link, its own indexes come before those of the steps.
            let own = |name: &str| {
                if link.indexes.iter().any(|i| i == name) {
                    None
                } else {
                    index(name)
                }
            };
            link.at_row = change_names(&link.at_row, own);
            link.at_column = change_names(&link.at_column, own);
            link.brick = brick(&link.brick);
            link.value = value(&link.value);
        }
        for group in &mut self.groups {
            group.0 = expression(&group.0);
        }
        for (asked, alone) in &mut self.asks {
            (*asked, *alone) = (expression(asked), expression(alone));
        }
        self.steps = self
            .steps
            .iter()
            .map(|s| s.changed(&brick, value, &expression))
            .collect();
        self
    }
}

impl Step {
    /// The same step with other bricks, other values and other expressions.
    pub fn changed(
        &self,
        brick: &impl Fn(&str) -> String,
        value: &impl Fn(&str) -> String,
        expression: &impl Fn(&str) -> String,
    ) -> Step {
        let piece = |p: &Piece| Piece {
            value: value(&p.value),
            row: expression(&p.row),
            column: expression(&p.column),
            ..p.clone()
        };
        match self {
            Step::Run {
                brick: b,
                part,
                arguments,
            } => Step::Run {
                brick: brick(b),
                part: part.clone(),
                arguments: arguments.iter().map(|a| expression(a)).collect(),
            },
            Step::Each {
                index,
                from,
                to,
                by,
                steps,
            } => Step::Each {
                index: expression(index),
                from: *from,
                to: *to,
                by: *by,
                steps: steps
                    .iter()
                    .map(|s| s.changed(brick, value, expression))
                    .collect(),
            },
            Step::Wait => Step::Wait,
            Step::Needs { piece: p, kept } => Step::Needs {
                piece: piece(p),
                kept: Kept {
                    from: expression(&kept.from),
                    columns: kept.columns,
                },
            },
            Step::Gives(p) => Step::Gives(piece(p)),
        }
    }
}
