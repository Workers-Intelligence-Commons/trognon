//! Reads the description of a kernel, which says what the kernel needs, what it gives and what it calculates (ADR 0075).
//! Everything that Trognon knows of a kernel comes from here, and its code is never read (ADR 0076).
//!
//! A description is one tree, `(kernel ...)`, and each of its parts is one of these:
//!
//! - `(setting name 1 4 16)`: a whole number that the code can be started with. It never changes the result.
//! - `(sizes rows columns)`: what a run gives, in the order in which the code receives them.
//! - `(accept condition)`: the kernel does only the sizes for which this holds.
//! - `(take name real_32 rows columns)`: a table that the kernel reads.
//! - `(known name natural 1 16 256)`: the same, with the numbers that it always holds.
//! - `(give name real_32 value)`: a table that the kernel makes, and the number at each of its places.
//! - `(change name real_32 value)`: the same for a table that it reads before, and writes over.
//!
//! The kind of hardware that runs the kernel reads the others, for example `(threads 64)`.
//!
//! The code receives the tables in the order of the description. A size can be calculated from others with the operations of the
//! base, for example `(* heads key)`. [`What`] says how a value is written.

pub mod sizes;
mod what;

pub use sizes::Values;
pub use what::{Gives, What};

use crate::kernel_selection::trees::{Node, Refused, Tree, one, two};
use sizes::{NoValue, check, holds, size};
use std::{collections::BTreeMap, sync::Arc};
use trognon_user_program::{Format, Set};

/// What a kernel does with a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Take,
    /// It reads what was there and writes over it.
    Change,
    Give,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub line: usize,
    pub way: Way,
    pub set: Set,
    pub sizes: Vec<Tree>,
    /// What it holds, when it is always the same. The code can then know these numbers without reading them.
    pub numbers: Option<Vec<f64>>,
    /// The number at each place, when the kernel writes it.
    value: Option<Tree>,
}

#[derive(Debug, Clone)]
pub struct Description {
    pub kernel: String,
    /// The values that each setting can have.
    pub settings: BTreeMap<String, Vec<u64>>,
    /// The sizes, in the order in which the code receives them.
    pub sizes: Vec<String>,
    /// What has to hold for a size to be accepted.
    pub accepts: Vec<Tree>,
    pub tables: BTreeMap<String, Table>,
    /// The tables in the order in which the code receives them.
    pub order: Vec<String>,
    /// What only the hardware part understands.
    pub needs: Arc<Vec<Tree>>,
    /// The sizes that are calculated from others, each one after those that it needs. The writing of each one is its name.
    pub calculated: Vec<Tree>,
}

fn set(word: &str) -> Option<Set> {
    Some(match word {
        "real_4" => Set::Real(Format::Real4),
        "real_8" => Set::Real(Format::Real8),
        "real_16" => Set::Real(Format::Real16),
        "bfloat_16" => Set::Real(Format::Bfloat16),
        "real_32" => Set::Real(Format::Real32),
        "natural" => Set::Natural,
        _ => return None,
    })
}

/// The words of a value that are not operations on numbers.
const WORDS: [&str; 5] = ["for", "sum", "recursion", "let", "if"];

/// The name that this tree gives to something new.
fn new_name<'a>(tree: &'a Tree, is_known: &dyn Fn(&str) -> bool) -> Result<&'a str, Refused> {
    let is_right = |x: &str| x.starts_with(|c: char| c.is_ascii_lowercase()) && x.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    let Some(name) = tree.name().filter(|x| is_right(x)) else { return tree.refuse(format!("{tree} is not a name in small letters")) };
    if WORDS.contains(&name) || one(name).is_some() || two(name).is_some() || is_known(name) {
        return tree.refuse(format!("{name} already has a meaning"));
    }
    Ok(name)
}

/// The indices of a value with their limits, in each direction of its table, and the number for each of them.
struct Lines<'a> {
    directions: Vec<Vec<(&'a Tree, &'a Tree)>>,
    value: &'a Tree,
}
/// Reads `(for (r rows) ((h heads) (j width)) value)`. In a direction with several indices, the last one moves the fastest.
fn lines(tree: &Tree) -> Result<Lines<'_>, Refused> {
    let Some(("for", given)) = tree.call() else { return Ok(Lines { directions: vec![], value: tree }) };
    let Some((value, all)) = given.split_last().filter(|x| !x.1.is_empty()) else { return tree.refuse("for takes indices, then a value") };
    let mut directions = vec![];
    for x in all {
        let Node::List(parts) = &x.node else { return x.refuse(format!("{x} is not an index with its limit")) };
        let indices = if parts.first().is_some_and(|x| x.name().is_none()) { &parts[..] } else { std::slice::from_ref(x) };
        directions.push(indices.iter().map(index).collect::<Result<Vec<_>, Refused>>()?);
    }
    Ok(Lines { directions, value })
}
/// Reads `(r rows)`.
fn index(tree: &Tree) -> Result<(&Tree, &Tree), Refused> {
    match &tree.node {
        Node::List(parts) if parts.len() == 2 && parts[0].name().is_some() => Ok((&parts[0], &parts[1])),
        _ => tree.refuse(format!("{tree} is not an index with its limit")),
    }
}
/// How many places a direction with these limits has. `(* (/ a b) b)` is a.
fn product(limits: &[(&Tree, &Tree)]) -> Tree {
    let mut all = limits.iter().map(|x| x.1.clone());
    let first = all.next().expect("a direction has an index");
    all.fold(first, |all, x| match all.call() {
        Some(("/", [whole, by])) if *by == x => whole.clone(),
        _ => Tree { line: all.line, node: Node::List(vec![Tree { line: x.line, node: Node::Name("*".into()) }, all, x]) },
    })
}

impl Description {
    /// The ways to run the kernel with these sizes: every choice of its settings that it accepts, with the sizes that follow.
    /// There is none when the kernel cannot do these sizes.
    pub fn accepted(&self, sizes: &Values) -> Vec<Values> {
        self.choices().iter().filter_map(|chosen| self.accepted_with(sizes, chosen)).collect()
    }
    /// Every choice of the settings, whatever the sizes are.
    pub fn choices(&self) -> Vec<Values> {
        self.settings.iter().fold(vec![Values::new()], |all, (name, values)| {
            all.iter().flat_map(|x| values.iter().map(|&y| x.clone().into_iter().chain([(name.clone(), y)]).collect())).collect()
        })
    }
    /// The same as [`Description::accepted`] for one choice of the settings.
    pub fn accepted_with(&self, sizes: &Values, chosen: &Values) -> Option<Values> {
        let mut values = chosen.clone();
        for name in &self.sizes {
            values.insert(name.clone(), *sizes.get(name)?);
        }
        for x in &self.calculated {
            values.insert(x.to_string(), size(x, &values).ok()?);
        }
        self.accepts.iter().all(|x| holds(x, &values) == Ok(true)).then_some(values)
    }
    /// Whether these values, where some sizes can be missing, already show that the kernel refuses them.
    pub fn refuses(&self, some: &Values) -> bool {
        self.calculated.iter().any(|x| size(x, some) == Err(NoValue::Never)) || self.accepts.iter().any(|x| matches!(holds(x, some), Ok(false) | Err(NoValue::Never)))
    }
    /// Whether this size only says how long tables are, so that nothing else depends on it. What the kernel accepts can still ask
    /// that it is long enough.
    pub fn is_only_a_length(&self, name: &str) -> bool {
        let tables = self.tables.values().filter(|x| x.value.is_none()).flat_map(|x| &x.sizes).filter(|x| x.name().is_none());
        !self.needs.iter().chain(self.tables.values().filter_map(|x| x.value.as_ref())).chain(tables).flat_map(Tree::leaves).any(|x| x.name() == Some(name))
    }
    /// Everything that is written in it about sizes and about what the kernel calculates.
    pub fn written(&self) -> impl Iterator<Item = &Tree> {
        self.accepts.iter().chain(self.needs.iter()).chain(self.tables.values().flat_map(|x| x.sizes.iter().chain(&x.value)))
    }

    /// `folder` is the name of the folder of the kernel, which is its name too.
    pub fn read(text: &str, folder: &str) -> Result<Description, Refused> {
        let text = Tree::read(text)?;
        let Some(("kernel", parts)) = text.call() else { return text.refuse("a description begins with (kernel") };
        let mut new = Description {
            kernel: folder.into(),
            settings: BTreeMap::new(),
            sizes: vec![],
            accepts: vec![],
            tables: BTreeMap::new(),
            order: vec![],
            needs: Arc::default(),
            calculated: vec![],
        };
        for part in parts {
            new.declare(part)?;
        }
        if new.tables.values().all(|x| x.value.is_none()) {
            return text.refuse("the kernel gives nothing");
        }
        // The order of the parts says nothing, so the names are looked at once all of them are known.
        let is_number = |x: &str| new.settings.contains_key(x) || new.sizes.iter().any(|y| y == x);
        new.accepts.iter().try_for_each(|x| check(x, &is_number))?;
        let mut calculated = vec![];
        for (name, table) in new.order.iter().map(|x| (x, &new.tables[x])) {
            for x in &table.sizes {
                new.size(name, x, &mut calculated)?;
            }
            if let Some(value) = &table.value {
                for (_, limit) in lines(value)?.directions.iter().flatten() {
                    new.size(name, limit, &mut calculated)?;
                }
            }
        }
        new.calculated = calculated;
        // It is read once now, so that a mistake is seen before anybody asks.
        new.what(u32::MAX)?;
        Ok(new)
    }
    /// Looks at a size of this table, and keeps it when it is calculated.
    fn size(&self, table: &str, tree: &Tree, all: &mut Vec<Tree>) -> Result<(), Refused> {
        check(tree, &|x| self.settings.contains_key(x) || self.sizes.iter().any(|y| y == x))?;
        if let Some(x) = tree.leaves().iter().find(|x| x.name().is_some_and(|x| self.settings.contains_key(x))) {
            return x.refuse(format!("{x} is a setting, and a setting never changes the sizes of {table}"));
        }
        // What is only added and multiplied is always whole, so each part is a size too.
        fn is_sum(x: &Tree) -> bool {
            x.name().is_some() || matches!(x.node, Node::Number(x) if x >= 0.0) || x.call().is_some_and(|(sign, all)| ["+", "*"].contains(&sign) && all.iter().all(is_sum))
        }
        fn keep(tree: &Tree, all: &mut Vec<Tree>) {
            let Some((_, parts)) = tree.call() else { return };
            parts.iter().filter(|x| is_sum(x)).for_each(|x| keep(x, all));
            if !all.contains(tree) {
                all.push(tree.clone());
            }
        }
        keep(tree, all);
        Ok(())
    }

    fn declare(&mut self, part: &Tree) -> Result<(), Refused> {
        let Some((kind, given)) = part.call() else { return part.refuse("a part of a description is in parentheses, with its kind first") };
        let settings = self.settings.keys().chain(&self.sizes).chain(&self.order).cloned().collect::<Vec<_>>();
        let is_known = |x: &str| settings.iter().any(|y| y == x);
        match (kind, given) {
            ("setting", [name, values @ ..]) => {
                let name = new_name(name, &is_known)?;
                let all: Vec<u64> = values.iter().filter_map(|x| if let Node::Number(x) = x.node { (x >= 0.0 && x.fract() == 0.0 && x <= u32::MAX as f64).then_some(x as u64) } else { None }).collect();
                let is_twice = all.iter().enumerate().any(|(k, x)| all[..k].contains(x));
                if all.is_empty() || all.len() != values.len() || is_twice {
                    return part.refuse("a setting takes different whole numbers");
                }
                self.settings.insert(name.into(), all);
            }
            ("sizes", names) => {
                for x in names {
                    let name = new_name(x, &|x| is_known(x) || self.sizes.iter().any(|y| y == x))?;
                    self.sizes.push(name.into());
                }
            }
            ("accept", [condition]) => self.accepts.push(condition.clone()),
            ("take" | "known" | "give" | "change", [name, format, rest @ ..]) => {
                let name = new_name(name, &is_known)?;
                let Some(set) = format.name().and_then(set) else { return format.refuse(format!("{format} is not a format or a set of numbers")) };
                let (way, sizes, numbers, value) = match (kind, rest) {
                    ("take", sizes) => (Way::Take, sizes.to_vec(), None, None),
                    ("known", numbers) => {
                        let numbers = known(set, numbers).ok_or_else(|| Refused { line: part.line, why: "a known table takes the numbers that it holds, each one exact in 32 bits".into() })?;
                        (Way::Take, vec![Tree { line: part.line, node: Node::Number(numbers.len() as f64) }], Some(numbers), None)
                    }
                    (_, [value]) => {
                        let way = if kind == "give" { Way::Give } else { Way::Change };
                        (way, lines(value)?.directions.iter().map(|x| product(x)).collect(), None, Some(value.clone()))
                    }
                    _ => return part.refuse(format!("{kind} takes a name, a format and a value")),
                };
                self.order.push(name.into());
                self.tables.insert(name.into(), Table { line: part.line, way, set, sizes, numbers, value });
            }
            ("setting" | "accept" | "take" | "known" | "give" | "change", _) => return part.refuse(format!("{kind} does not take this")),
            _ => Arc::make_mut(&mut self.needs).push(part.clone()),
        }
        Ok(())
    }
}

/// The numbers of a table that is always the same. None when one of them is not exact.
fn known(set: Set, all: &[Tree]) -> Option<Vec<f64>> {
    let is_exact = |x: f64| match set {
        Set::Natural => x >= 0.0 && x.fract() == 0.0 && x <= u32::MAX as f64,
        Set::Real(Format::Real32) => x as f32 as f64 == x,
        Set::Real(_) => false,
    };
    let number = |x: &Tree| if let Node::Number(x) = x.node { Some(x).filter(|x| is_exact(*x)) } else { None };
    all.iter().map(number).collect::<Option<Vec<f64>>>().filter(|x| !x.is_empty())
}
