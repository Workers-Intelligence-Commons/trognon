//! What a kernel calculates, as a program of Trognon, so that everything which reads a program can read it.

use super::{Description, Refused, Way, refuse, words::{Item, Word}};
use std::collections::{BTreeMap, HashMap, HashSet};
use trognon_user_program::{Id, One, Place, Program, Set, Two, Writing};

/// A result: its table, and the number that goes at these places for each value of the indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gives {
    pub table: String,
    pub places: Vec<Id>,
    pub value: Id,
    /// The indices that the value and its places depend on, in the order of `each`.
    pub along: Vec<Id>,
    /// The table of the value along these indices, which a run of the program can give.
    pub all: Id,
    /// The table of each place, in the order of `places`, along the same indices.
    pub at: Vec<Id>,
    /// The same tables, value first, only where [`What::asked`] says. Empty when the result has no index.
    pub some: Vec<Id>,
}

pub struct What {
    pub program: Program,
    /// The sizes and the counts that a run gives, by their names.
    pub sizes: BTreeMap<String, Id>,
    /// The tables that the kernel reads.
    pub tables: BTreeMap<String, Id>,
    pub each: Vec<(String, Id)>,
    pub results: Vec<Gives>,
    /// How many places are asked for, and the table that has the index of each one along each of `each`. A large result is
    /// long to calculate whole.
    pub asked: (Id, Id),
}

/// What a name stands for.
#[derive(Clone)]
enum Known {
    Number(Id),
    /// The value of a recursion before a step, inside of it.
    Before(Id, Vec<Id>),
    /// A recursion that is written.
    Done(Id, Vec<Id>),
}

/// A recursion that is being written.
struct Open {
    name: String,
    index: (String, Id),
    across: Vec<(String, Id)>,
    before: Option<Id>,
    is_done: bool,
    /// The names that were known outside.
    outside: HashMap<String, Known>,
}

struct Reader<'a> {
    of: &'a Description,
    w: Writing,
    names: HashMap<String, Known>,
    /// The names that somebody read, and the line of each one.
    used: HashSet<String>,
    lines: BTreeMap<String, usize>,
    tables: BTreeMap<String, Id>,
    each: Vec<(String, Id)>,
    results: Vec<(String, Vec<Id>, Id)>,
    open: Vec<Open>,
}

const OWN: [&str; 9] = ["each", "count", "recursion", "first", "next", "end", "write", "before", "last"];

fn one(word: &str) -> Option<One> {
    Some(match word {
        "exponential" => One::Exp,
        "logarithm" => One::Log,
        "sine" => One::Sin,
        "cosine" => One::Cos,
        "floor" => One::Floor,
        _ => return None,
    })
}
fn two(word: &str) -> Option<Two> {
    Some(match word {
        "add" => Two::Add,
        "subtract" => Two::Subtract,
        "multiply" => Two::Multiply,
        "divide" => Two::Divide,
        "less" => Two::Less,
        "same" => Two::Equal,
        _ => return None,
    })
}

impl Description {
    /// What the kernel calculates, for sizes that are at most `most`. The settings are not there, because they change how
    /// the kernel calculates and never what.
    pub fn what(&self, most: u32) -> Result<What, Refused> {
        let mut r = Reader {
            of: self,
            w: Writing::new(),
            names: HashMap::new(),
            used: HashSet::new(),
            lines: BTreeMap::new(),
            tables: BTreeMap::new(),
            each: vec![],
            results: vec![],
            open: vec![],
        };
        let mut sizes = BTreeMap::new();
        for (name, only) in &self.sizes {
            let id = match only {
                Some(x) => r.w.number(*x as f64),
                None => *sizes.entry(name.clone()).or_insert(r.w.at_most(most)),
            };
            r.names.insert(name.clone(), Known::Number(id));
        }
        // A count is a size too: its value comes from [`Description::accepted`], which refuses the sizes that give none.
        for count in self.counts.iter().chain(&self.what_counts).filter(|x| !self.depends_on_a_setting(x)) {
            let id = r.w.at_most(most);
            sizes.insert(count.name.clone(), id);
            r.names.insert(count.name.clone(), Known::Number(id));
        }
        for (name, table) in self.tables.iter().filter(|x| x.1.way != Way::Give) {
            r.is_at(table.line);
            let sizes: Option<Vec<Id>> = table.sizes.iter().map(|x| r.number(x)).collect();
            let Some(sizes) = sizes else { return Err(Refused { line: table.line, why: format!("the sizes of {name} depend on a setting") }) };
            let id = r.w.given(table.set, &sizes);
            r.tables.insert(name.clone(), id);
        }
        for item in &self.what {
            r.is_at(item.line);
            r.item(item)?;
        }
        r.end(sizes)
    }
}

impl Reader<'_> {
    /// What is written next comes from this line.
    fn is_at(&mut self, line: usize) {
        self.w.is_at(Place { file: "description.toml".into(), line: line as i32, column: 0 });
    }
    fn number(&mut self, word: &Word) -> Option<Id> {
        match word {
            Word::Whole(x) => Some(self.w.number(*x as f64)),
            Word::Real(_) => None,
            Word::Name(x) => {
                let Some(Known::Number(id)) = self.names.get(x) else { return None };
                self.used.insert(x.clone());
                Some(*id)
            }
        }
    }
    fn get(&mut self, item: &Item, word: &Word) -> Result<Id, Refused> {
        match (self.number(word), word) {
            (Some(id), _) => Ok(id),
            (None, Word::Name(x)) if self.of.settings.contains_key(x) => refuse(item, format!("{x} is a setting, and a setting never changes what a kernel calculates")),
            (None, x) => refuse(item, format!("{} is not a number that is known here", said(x))),
        }
    }
    fn all(&mut self, item: &Item, words: &[Word]) -> Result<Vec<Id>, Refused> {
        words.iter().map(|x| self.get(item, x)).collect()
    }
    fn declare(&mut self, item: &Item, name: &str, what: Known) -> Result<(), Refused> {
        let is_word = OWN.contains(&name) || one(name).is_some() || two(name).is_some() || ["number", "read", "choose", "minus_infinity"].contains(&name);
        if is_word || self.names.contains_key(name) || self.of.is_known(name) {
            return refuse(item, format!("{name} cannot be a new name"));
        }
        // A name can be used again once the recursion where it lived has ended.
        self.used.remove(name);
        self.lines.insert(name.to_owned(), item.line);
        self.names.insert(name.to_owned(), what);
        Ok(())
    }
    fn are_used<'b>(&self, mut names: impl Iterator<Item = &'b String>) -> Result<(), Refused> {
        match names.find(|x| self.lines.contains_key(*x) && !self.used.contains(*x)) {
            Some(x) => Err(Refused { line: self.lines[x], why: format!("{x} is never used") }),
            None => Ok(()),
        }
    }

    fn item(&mut self, item: &Item) -> Result<(), Refused> {
        let names: Vec<&str> = item.words.iter().map(|x| if let Word::Name(x) = x { x.as_str() } else { "" }).collect();
        let words = &item.words[..];
        match names[..] {
            ["each", name, _] => {
                if !self.results.is_empty() || !self.open.is_empty() {
                    return refuse(item, "an index of the results comes before what they need");
                }
                let limit = self.get(item, &words[2])?;
                let index = self.w.within(limit);
                self.declare(item, name, Known::Number(index))?;
                self.each.push((name.to_owned(), index));
            }
            ["recursion", name, index, _, ..] if words.len() % 2 == 0 => {
                let limit = self.get(item, &words[3])?;
                let step = self.w.within(limit);
                let outside = self.names.clone();
                let mut across = vec![];
                for k in (4..words.len()).step_by(2) {
                    let limit = self.get(item, &words[k + 1])?;
                    let id = self.w.within(limit);
                    self.declare(item, names[k], Known::Number(id))?;
                    across.push((names[k].to_owned(), id));
                }
                // Looked at now, declared once the start is known, because the start does not depend on them.
                for x in [name, index] {
                    if x.is_empty() || self.names.contains_key(x) || self.of.is_known(x) {
                        return refuse(item, format!("{x} cannot be a new name"));
                    }
                }
                self.open.push(Open { name: name.to_owned(), index: (index.to_owned(), step), across, before: None, is_done: false, outside });
            }
            ["first", name, _] if self.open.last().is_some_and(|x| x.name == name && x.before.is_none()) => {
                let start = self.get(item, &words[2])?;
                let open = self.open.last().expect("it was just there");
                let (index, across) = (open.index.clone(), open.across.iter().map(|x| x.1).collect());
                let before = self.w.before(index.1, start);
                self.declare(item, &index.0, Known::Number(index.1))?;
                // The recursion can turn without looking at which step it is.
                self.used.insert(index.0);
                self.declare(item, name, Known::Before(before, across))?;
                self.open.last_mut().expect("it was just there").before = Some(before);
            }
            ["next", name, _] if self.open.last().is_some_and(|x| x.name == name && x.before.is_some() && !x.is_done) => {
                let value = self.get(item, &words[2])?;
                let open = self.open.last_mut().expect("it was just there");
                self.w.next(open.before.expect("it was just looked at"), value);
                open.is_done = true;
            }
            ["end"] if self.open.last().is_some_and(|x| x.is_done) => {
                let open = self.open.pop().expect("it was just there");
                // An index that goes across can also be there only for the shape of the result.
                self.used.extend(open.across.iter().map(|x| x.0.clone()));
                self.are_used(self.names.keys().filter(|x| !open.outside.contains_key(*x)))?;
                self.names = open.outside;
                let last = self.w.last(open.before.expect("it is done"));
                self.declare(item, &open.name, Known::Done(last, open.across.iter().map(|x| x.1).collect()))?;
            }
            ["write", table, ..] if words.len() >= 3 && self.open.is_empty() => {
                let Some(found) = self.of.tables.get(table).filter(|x| x.way != Way::Take) else { return refuse(item, format!("{table} is not a table that this kernel writes")) };
                if words.len() != found.sizes.len() + 3 {
                    return refuse(item, format!("{table} has {} directions", found.sizes.len()));
                }
                if self.results.iter().any(|x| x.0 == table) {
                    return refuse(item, format!("{table} is written twice"));
                }
                let mut all = self.all(item, &words[2..])?;
                let value = all.pop().expect("there are three words or more");
                self.results.push((table.to_owned(), all, value));
            }
            [name, how, ..] if !name.is_empty() && !OWN.contains(&name) => {
                let id = self.value(item, how, &words[2..])?;
                self.declare(item, name, Known::Number(id))?;
            }
            _ => return refuse(item, "this is not understood here"),
        }
        Ok(())
    }

    fn value(&mut self, item: &Item, how: &str, given: &[Word]) -> Result<Id, Refused> {
        match (how, given) {
            ("number", [Word::Whole(x)]) => return Ok(self.w.number(*x as f64)),
            ("minus_infinity", []) => {
                let (less, zero) = (self.w.number(-1.0), self.w.number(0.0));
                return Ok(self.w.two(Two::Divide, less, zero));
            }
            ("read", [Word::Name(table), places @ ..]) => {
                let Some(&id) = self.tables.get(table) else { return refuse(item, format!("{table} is not a table that this kernel reads")) };
                let needed = self.of.tables[table].sizes.len();
                if places.len() != needed {
                    return refuse(item, format!("{table} has {needed} directions"));
                }
                self.used.insert(table.clone());
                let places = self.all(item, places)?;
                return Ok(self.w.read(id, &places));
            }
            ("before" | "last", [Word::Name(name), places @ ..]) => {
                let (id, across) = match (how, self.names.get(name)) {
                    ("before", Some(Known::Before(id, across))) | ("last", Some(Known::Done(id, across))) => (*id, across.clone()),
                    _ => return refuse(item, format!("{name} is not a recursion that has this value here")),
                };
                self.used.insert(name.clone());
                if places.len() != across.len() {
                    return refuse(item, format!("{name} goes across {} indices", across.len()));
                }
                let places = self.all(item, places)?;
                if places == across {
                    return Ok(id);
                }
                let all = self.w.for_all(id, &across);
                return Ok(self.w.read(all, &places));
            }
            _ => {}
        }
        let given = self.all(item, given)?;
        match (one(how), two(how), &given[..]) {
            (Some(what), _, &[a]) => Ok(self.w.one(what, a)),
            (_, Some(what), &[a, b]) => Ok(self.w.two(what, a, b)),
            (None, None, &[a, b, c]) if how == "choose" => Ok(self.w.choose(a, b, c)),
            _ => refuse(item, format!("{how} is not an operation that takes this")),
        }
    }

    fn end(mut self, sizes: BTreeMap<String, Id>) -> Result<What, Refused> {
        let line = self.of.what.last().map_or(1, |x| x.line);
        if !self.open.is_empty() {
            return Err(Refused { line, why: "the end of a recursion is missing".into() });
        }
        self.are_used(self.names.keys())?;
        if let Some((name, _)) = self.of.tables.iter().find(|(name, x)| x.way != Way::Give && !self.used.contains(*name)) {
            return Err(Refused { line, why: format!("{name} is never read") });
        }
        if let Some((name, _)) = self.of.tables.iter().find(|(name, x)| x.way != Way::Take && self.results.iter().all(|y| y.0 != **name)) {
            return Err(Refused { line, why: format!("{name} is never written") });
        }
        // The rules of a program hold here too.
        let end = |w: Writing| w.end().map_err(|x| Refused { line: x.place.line as usize, why: format!("what the kernel calculates is not a program: {}", x.wrong) });
        // It ends once to know what each result depends on, then again with the tables of the results.
        let free = end(self.w.clone())?;
        let mut results = vec![];
        let many = self.w.at_most(u32::MAX);
        let directions = self.w.number(self.each.len() as f64);
        let asked = self.w.given(Set::Natural, &[many, directions]);
        let one = self.w.within(many);
        for (table, places, value) in std::mem::take(&mut self.results) {
            let is_needed = |x: &Id| places.iter().chain([&value]).any(|y| free.known(*y).free.contains(x));
            let along: Vec<Id> = self.each.iter().map(|x| x.1).filter(is_needed).collect();
            let mut table_of = |x: Id| if along.is_empty() { x } else { self.w.for_all(x, &along) };
            let (all, at): (Id, Vec<Id>) = (table_of(value), places.iter().map(|&x| table_of(x)).collect());
            let mut some = vec![];
            if !along.is_empty() {
                let mut to = vec![];
                for (k, _) in self.each.iter().enumerate().filter(|x| along.contains(&x.1.1)) {
                    let k = self.w.number(k as f64);
                    to.push(self.w.read(asked, &[one, k]));
                }
                for &x in [all].iter().chain(&at) {
                    let x = self.w.read(x, &to);
                    some.push(self.w.for_all(x, &[one]));
                }
            }
            results.push(Gives { table, places, value, along, all, at, some });
        }
        let program = end(self.w)?;
        Ok(What { program, sizes, tables: self.tables, each: self.each, results, asked: (many, asked) })
    }
}

fn said(word: &Word) -> String {
    match word {
        Word::Name(x) => x.clone(),
        Word::Whole(x) => x.to_string(),
        Word::Real(x) => f64::from_bits(*x).to_string(),
    }
}
