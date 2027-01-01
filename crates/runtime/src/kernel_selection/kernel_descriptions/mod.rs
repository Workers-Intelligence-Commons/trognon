//! Reads the description of a kernel, which says what the kernel calculates and how (ADR 0075). Everything that Trognon
//! knows of a kernel comes from here, and its code is never read (ADR 0061).
//!
//! `before` declares the settings, the sizes and the tables, `does` says how, and `what` says what.

pub mod how;
mod what;
pub mod words;

pub use what::{Gives, What};

use std::{collections::BTreeMap, fmt};
use trognon_user_program::{Format, Set};
use words::{Item, Word};

/// Why a description is refused, and the line that has the mistake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub line: usize,
    pub why: String,
}
impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "description.toml:{}: {}", self.line, self.why)
    }
}
fn refuse<T>(item: &Item, why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused { line: item.line, why: why.into() })
}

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
    pub sizes: Vec<Word>,
    /// What it holds, when it is always the same. The code can then know these numbers without reading them.
    pub numbers: Option<Vec<f64>>,
}

/// How a size is calculated from others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whole {
    Add,
    Subtract,
    Multiply,
    Quotient,
    QuotientUp,
    Remainder,
    Smallest,
    Largest,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Count {
    pub line: usize,
    pub name: String,
    pub how: Whole,
    pub of: [Word; 2],
}

#[derive(Debug, Clone)]
pub struct Description {
    pub kernel: String,
    /// The values that each setting can have.
    pub settings: BTreeMap<String, Vec<u64>>,
    /// The sizes that a program gives, with the only value that the kernel accepts when there is one.
    pub sizes: Vec<(String, Option<u64>)>,
    pub counts: Vec<Count>,
    /// The kernel accepts only sizes for which both are equal.
    pub musts: Vec<[Word; 2]>,
    pub tables: BTreeMap<String, Table>,
    /// The names of the tables, as they are declared.
    pub order: Vec<String>,
    /// The groups, the threads and their memory.
    machine: Vec<Item>,
    does: Vec<Item>,
    /// The sizes that only `what` needs.
    what_counts: Vec<Count>,
    what: Vec<Item>,
}

const PARTS: [&str; 3] = ["before", "does", "what"];
/// In the order in which `before` has them.
const DECLARES: [&str; 13] = ["setting", "size", "count", "must", "take", "known", "change", "give", "shared", "own", "team", "groups", "threads"];

fn whole(word: &str) -> Option<Whole> {
    Some(match word {
        "add" => Whole::Add,
        "subtract" => Whole::Subtract,
        "multiply" => Whole::Multiply,
        "quotient" => Whole::Quotient,
        "quotient_up" => Whole::QuotientUp,
        "remainder" => Whole::Remainder,
        "smallest" => Whole::Smallest,
        "largest" => Whole::Largest,
        _ => return None,
    })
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

impl Whole {
    /// None when the result is not a whole number from 0, or does not exist.
    pub fn of(self, a: u64, b: u64) -> Option<u64> {
        match self {
            Whole::Add => a.checked_add(b),
            Whole::Subtract => a.checked_sub(b),
            Whole::Multiply => a.checked_mul(b),
            Whole::Quotient => a.checked_div(b),
            Whole::QuotientUp => (b > 0).then(|| a.div_ceil(b)),
            Whole::Remainder => a.checked_rem(b),
            Whole::Smallest => Some(a.min(b)),
            Whole::Largest => Some(a.max(b)),
        }
    }
}

/// The value of each setting, size and count, by its name.
pub type Values = BTreeMap<String, u64>;

/// The value of a word that a description declared.
pub fn value(word: &Word, values: &Values) -> Option<u64> {
    match word {
        Word::Whole(x) => Some(*x),
        Word::Name(x) => values.get(x).copied(),
        Word::Real(_) => None,
    }
}

impl Description {
    pub fn every_count(&self) -> impl Iterator<Item = &Count> {
        self.counts.iter().chain(&self.what_counts)
    }
    /// The ways to run the kernel with these sizes: every choice of its settings that it accepts, with the counts that
    /// follow. There is none when the kernel cannot do these sizes.
    pub fn accepted(&self, sizes: &Values) -> Vec<Values> {
        let all = self.settings.iter().fold(vec![Values::new()], |all, (name, values)| {
            all.iter().flat_map(|x| values.iter().map(|&y| x.clone().into_iter().chain([(name.clone(), y)]).collect())).collect()
        });
        all.iter().filter_map(|chosen| self.accepted_with(sizes, chosen)).collect()
    }
    /// The same for one choice of the settings.
    pub fn accepted_with(&self, sizes: &Values, chosen: &Values) -> Option<Values> {
        let mut values = chosen.clone();
        for (name, only) in &self.sizes {
            let size = *sizes.get(name)?;
            if only.is_some_and(|x| x != size) {
                return None;
            }
            values.insert(name.clone(), size);
        }
        for count in self.every_count() {
            let [a, b] = [0, 1].map(|k| value(&count.of[k], &values));
            values.insert(count.name.clone(), count.how.of(a?, b?)?);
        }
        self.musts.iter().all(|[a, b]| value(a, &values) == value(b, &values)).then_some(values)
    }
    /// Whether these values, where some sizes can be missing, already show that the kernel refuses them.
    pub fn refuses(&self, some: &Values) -> bool {
        let mut values = some.clone();
        for count in self.every_count() {
            if let [Some(a), Some(b)] = [0, 1].map(|k| value(&count.of[k], &values)) {
                let Some(x) = count.how.of(a, b) else { return true };
                values.insert(count.name.clone(), x);
            }
        }
        self.musts.iter().any(|[a, b]| value(a, &values).zip(value(b, &values)).is_some_and(|(a, b)| a != b))
    }
    /// Whether this size only says how long tables are. What the kernel calculates does not depend on it, but its steps can look at
    /// it so that they do not read too far.
    pub fn is_only_a_length(&self, name: &str) -> bool {
        let counts = self.every_count().flat_map(|x| &x.of).chain(self.musts.iter().flatten());
        let mut words = counts.chain(self.machine.iter().chain(&self.what).flat_map(|x| &x.words));
        !words.any(|x| matches!(x, Word::Name(x) if x == name))
    }
    /// The whole numbers with which the kernel is written.
    pub fn numbers_in_it(&self) -> impl Iterator<Item = u64> {
        let counts = self.counts.iter().flat_map(|x| &x.of).chain(self.musts.iter().flatten());
        let words = counts.chain(self.machine.iter().chain(&self.does).flat_map(|x| &x.words));
        words.filter_map(|x| if let Word::Whole(x) = x { Some(*x) } else { None })
    }

    /// `folder` is the name of the folder of the kernel, which is its name too.
    pub fn read(text: &str, folder: &str) -> Result<Description, Refused> {
        let text = words::read(text)?;
        let first = |why: String| Refused { line: 1, why };
        if text.kernel != folder {
            return Err(first(format!("the kernel is named {} and its folder {folder}", text.kernel)));
        }
        let mut parts = BTreeMap::new();
        for (name, items) in text.parts {
            if !PARTS.contains(&&*name) {
                return Err(Refused { line: items.first().map_or(1, |x| x.line), why: format!("{name} is not a part of a description") });
            }
            parts.insert(name, items);
        }
        let mut part = |name: &str| parts.remove(name).filter(|x| !x.is_empty()).ok_or_else(|| first(format!("the part {name} is missing")));
        let (before, does, what) = (part("before")?, part("does")?, part("what")?);
        let mut new = Description {
            kernel: text.kernel,
            settings: BTreeMap::new(),
            sizes: vec![],
            counts: vec![],
            musts: vec![],
            tables: BTreeMap::new(),
            order: vec![],
            machine: vec![],
            does,
            what_counts: vec![],
            what: vec![],
        };
        let mut stage = 0;
        for item in before {
            let here = match &item.words[0] {
                Word::Name(x) => DECLARES.iter().position(|y| x == y),
                _ => None,
            };
            let Some(here) = here else { return refuse(&item, "this declares nothing that a description has") };
            if here < stage {
                return refuse(&item, format!("{} comes before {}", DECLARES[here], DECLARES[stage]));
            }
            stage = here;
            new.declare(item)?;
        }
        for item in what {
            if item.words[0] == Word::Name("count".into()) {
                let count = new.count(&item)?;
                if new.depends_on_a_setting(&count) {
                    return refuse(&item, "a setting never changes what a kernel calculates");
                }
                new.what_counts.push(count);
            } else {
                new.what.push(item);
            }
        }
        // It is read once now, so that a mistake is seen before anybody asks.
        new.what(u32::MAX)?;
        new.how()?;
        Ok(new)
    }

    /// Whether something declared before has this name.
    fn is_known(&self, name: &str) -> bool {
        self.is_number(name) || self.tables.contains_key(name)
    }
    fn is_number(&self, name: &str) -> bool {
        self.settings.contains_key(name) || self.sizes.iter().any(|x| x.0 == name) || self.every_count().any(|x| x.name == name)
    }

    fn declare(&mut self, item: Item) -> Result<(), Refused> {
        let words = item.words.clone();
        let word = |k: usize| if let Some(Word::Name(x)) = words.get(k) { Some(x.as_str()) } else { None };
        let Some(kind) = word(0) else { unreachable!("it was just looked for") };
        if kind == "must" {
            let [_, a, b] = &words[..] else { return refuse(&item, "must takes two numbers") };
            self.numbers(&item, &words[1..])?;
            self.musts.push([a.clone(), b.clone()]);
            return Ok(());
        }
        let Some(name) = word(1).map(str::to_owned) else { return refuse(&item, format!("{kind} needs a name")) };
        if self.is_known(&name) {
            return refuse(&item, format!("{name} is declared twice"));
        }
        let rest = &words[2..];
        match kind {
            "setting" => {
                let values: Vec<u64> = rest.iter().filter_map(|x| if let Word::Whole(x) = x { Some(*x) } else { None }).collect();
                let is_twice = values.iter().enumerate().any(|(k, x)| values[..k].contains(x));
                if values.is_empty() || values.len() != rest.len() || is_twice {
                    return refuse(&item, "a setting takes different whole numbers");
                }
                self.settings.insert(name, values);
            }
            "size" => {
                let only = match rest {
                    [] => None,
                    [Word::Whole(x)] if *x > 0 => Some(*x),
                    _ => return refuse(&item, "a size takes nothing, or the only value that it can have"),
                };
                self.sizes.push((name, only));
            }
            "count" => {
                let count = self.count(&item)?;
                self.counts.push(count);
            }
            "take" | "change" | "give" => {
                let Some(set) = word(2).and_then(set) else { return refuse(&item, "the set of the numbers of this table is not known") };
                self.numbers(&item, &rest[1..])?;
                let way = match kind {
                    "take" => Way::Take,
                    "change" => Way::Change,
                    _ => Way::Give,
                };
                self.order.push(name.clone());
                self.tables.insert(name, Table { line: item.line, way, set, sizes: rest[1..].to_vec(), numbers: None });
            }
            "known" => {
                let Some(set) = word(2).and_then(set) else { return refuse(&item, "the set of the numbers of this table is not known") };
                let number = |x: &Word| match x {
                    Word::Whole(x) => Some(*x as f64),
                    Word::Real(x) if set != Set::Natural => Some(f64::from_bits(*x)),
                    _ => None,
                };
                let numbers = rest[1..].iter().map(number).collect::<Option<Vec<f64>>>();
                let is_exact = |x: &f64| match set {
                    Set::Natural => *x <= u32::MAX as f64,
                    _ => *x as f32 as f64 == *x,
                };
                let numbers = numbers.filter(|x| !x.is_empty() && matches!(set, Set::Natural | Set::Real(Format::Real32)) && x.iter().all(is_exact));
                let Some(numbers) = numbers else { return refuse(&item, "a known table takes the numbers that it holds, each one exact in 32 bits") };
                self.order.push(name.clone());
                self.tables.insert(name, Table { line: item.line, way: Way::Take, set, sizes: vec![Word::Whole(numbers.len() as u64)], numbers: Some(numbers) });
            }
            _ => self.machine.push(item),
        }
        Ok(())
    }
    fn count(&self, item: &Item) -> Result<Count, Refused> {
        let [_, Word::Name(name), Word::Name(how), a, b] = &item.words[..] else { return refuse(item, "a count takes a name, an operation and two numbers") };
        let Some(how) = whole(how) else { return refuse(item, format!("{how} does not calculate a size")) };
        if self.is_known(name) {
            return refuse(item, format!("{name} is declared twice"));
        }
        self.numbers(item, &[a.clone(), b.clone()])?;
        Ok(Count { line: item.line, name: name.clone(), how, of: [a.clone(), b.clone()] })
    }
    fn depends_on_a_setting(&self, count: &Count) -> bool {
        count.of.iter().any(|x| {
            let Word::Name(x) = x else { return false };
            self.settings.contains_key(x) || self.every_count().any(|y| y.name == *x && self.depends_on_a_setting(y))
        })
    }
    fn numbers(&self, item: &Item, words: &[Word]) -> Result<(), Refused> {
        for word in words {
            if let Word::Name(x) = word
                && !self.is_number(x)
            {
                return refuse(item, format!("{x} is not a size, a count or a setting"));
            }
        }
        Ok(())
    }
}
