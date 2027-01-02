//! What a kernel calculates, as a program of Trognon, so that everything which reads a program can read it.

use super::{Description, Way, index, lines, new_name};
use crate::kernel_selection::trees::{Node, Refused, Tree, one, two};
use std::collections::{BTreeMap, HashMap, HashSet};
use trognon_user_program::{Id, Place, Program, Set, Two, Writing};

/// A result: its table, and the number that goes at these places for each value of the indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gives {
    pub table: String,
    pub places: Vec<Id>,
    pub value: Id,
    /// The indices that say where the value goes, in the order of `each`.
    pub along: Vec<Id>,
    /// The table of the value along these indices, which a run of the program can give.
    pub all: Id,
    /// The table of each place, in the order of `places`, along the same indices.
    pub at: Vec<Id>,
    /// The same tables, value first, only where [`What::asked`] says. Empty when the result has no index.
    pub some: Vec<Id>,
}

/// A value is a number, a size, an index, a number of a table as `(left r k)`, an operation as `(+ a b)`, or one of these:
///
/// - `(if condition yes no)`;
/// - `(sum (k terms) value)`, which adds the value for each k under `terms`;
/// - `(recursion (k steps) (before start) next)`, where `next` uses `before` for the value of the step before;
/// - `(let (name value) rest)`, where `rest` uses the same value several times.
///
/// The value that a recursion keeps can have indices, as `(for (v rows) (i width) value)`. It is then read as a table.
pub struct What {
    pub program: Program,
    /// The sizes that a run gives and those that are calculated, by their names.
    pub sizes: BTreeMap<String, Id>,
    /// The tables that the kernel reads.
    pub tables: BTreeMap<String, Id>,
    pub each: Vec<(String, Id)>,
    /// What it gives comes first, then what it changes.
    pub results: Vec<Gives>,
    /// How many places are asked for, and the table that has the index of each one along each of `each`. A large result is
    /// long to calculate whole.
    pub asked: (Id, Id),
}

/// What a name stands for.
#[derive(Clone)]
enum Known {
    Number(Id),
    /// The value that a recursion keeps, with the indices that it has.
    Kept(Id, Vec<Id>),
}

struct Reader<'a> {
    of: &'a Description,
    w: Writing,
    names: HashMap<String, Known>,
    /// The names that somebody read.
    used: HashSet<String>,
    sizes: BTreeMap<String, Id>,
    tables: BTreeMap<String, Id>,
    /// The indices of the results, with their limits.
    each: Vec<(String, Id, Tree)>,
}

impl Description {
    /// What the kernel calculates, for sizes that are at most `most`. The settings are not there, because they change how
    /// the kernel calculates and never what.
    pub fn what(&self, most: u32) -> Result<What, Refused> {
        let mut r = Reader { of: self, w: Writing::new(), names: HashMap::new(), used: HashSet::new(), sizes: BTreeMap::new(), tables: BTreeMap::new(), each: vec![] };
        // A size that is calculated is a size too: its value comes from [`Description::accepted`], which refuses the sizes that
        // give none.
        for name in self.sizes.iter().cloned().chain(self.calculated.iter().map(Tree::to_string)) {
            let id = r.w.at_most(most);
            r.sizes.insert(name, id);
        }
        for (name, table) in self.tables.iter().filter(|x| x.1.way != Way::Give) {
            r.is_at(table.line);
            let sizes = table.sizes.iter().map(|x| r.value(x)).collect::<Result<Vec<Id>, Refused>>()?;
            let id = r.w.given(table.set, &sizes);
            r.tables.insert(name.clone(), id);
        }
        let mut results = vec![];
        for way in [Way::Give, Way::Change] {
            for name in self.order.iter().filter(|x| self.tables[*x].way == way) {
                let (places, value, along) = r.result(self.tables[name].value.as_ref().expect("the kernel writes it"))?;
                results.push((name.clone(), places, value, along));
            }
        }
        r.end(results)
    }
}

impl Reader<'_> {
    /// What is written next comes from this line.
    fn is_at(&mut self, line: usize) {
        self.w.is_at(Place { file: "description.lisp".into(), line: line as i32, column: 0 });
    }
    fn declare(&mut self, tree: &Tree, what: Known) -> Result<(), Refused> {
        let is_known = |x: &str| self.names.contains_key(x) || self.of.settings.contains_key(x) || self.of.tables.contains_key(x) || self.sizes.contains_key(x);
        let name = new_name(tree, &is_known)?.to_owned();
        // A name can be used again once the value where it lived has ended.
        self.used.remove(&name);
        self.names.insert(name, what);
        Ok(())
    }
    /// The end of the value where these names live.
    fn forget(&mut self, all: &[&Tree], have_to_serve: bool) -> Result<(), Refused> {
        for x in all {
            let name = x.name().expect("it was declared");
            self.names.remove(name);
            if have_to_serve && !self.used.contains(name) {
                return x.refuse(format!("{name} is never used"));
            }
        }
        Ok(())
    }

    /// The places of a result, its value and its indices.
    fn result(&mut self, tree: &Tree) -> Result<(Vec<Id>, Id, Vec<Id>), Refused> {
        let lines = lines(tree)?;
        let (mut along, mut directions) = (vec![], vec![]);
        for direction in &lines.directions {
            let mut ids: Vec<(Id, Id)> = vec![];
            for (name, limit) in direction {
                let to = self.value(limit)?;
                let word = name.name().unwrap_or_default();
                // The same index can serve for several results.
                let same = self.each.iter().find(|x| x.0 == word && x.2 == **limit).map(|x| x.1);
                let id = same.unwrap_or_else(|| self.w.within(to));
                self.declare(name, Known::Number(id))?;
                if same.is_none() {
                    self.each.push((word.into(), id, Tree::clone(limit)));
                }
                along.push(id);
                ids.push((id, to));
            }
            directions.push(ids);
        }
        let mut places = vec![];
        for ids in directions {
            let place = ids.into_iter().reduce(|(all, _), (id, limit)| {
                let far = self.w.two(Two::Multiply, all, limit);
                (self.w.two(Two::Add, far, id), limit)
            });
            places.push(place.expect("a direction has an index").0);
        }
        let value = self.value(lines.value)?;
        self.forget(&lines.directions.iter().flatten().map(|x| x.0).collect::<Vec<_>>(), true)?;
        along.sort_by_key(|x| self.each.iter().position(|y| y.1 == *x));
        Ok((places, value, along))
    }

    /// A value with indices, for these indices when they are known already, and the indices.
    fn kept<'t>(&mut self, tree: &'t Tree, known: Option<&[(Id, &Tree)]>) -> Result<(Id, Vec<(Id, &'t Tree)>), Refused> {
        let lines = lines(tree)?;
        if known.is_some_and(|x| x.len() != lines.directions.len()) {
            return tree.refuse("a recursion keeps as many numbers as it starts with");
        }
        let mut all = vec![];
        for (k, direction) in lines.directions.iter().enumerate() {
            let [(name, limit)] = direction[..] else { return tree.refuse("only a result has a direction with several indices") };
            let id = match known.map(|x| x[k]) {
                Some((id, old)) if old == limit => id,
                Some(_) => return limit.refuse("a recursion keeps as many numbers as it starts with"),
                None => {
                    let to = self.value(limit)?;
                    self.w.within(to)
                }
            };
            self.declare(name, Known::Number(id))?;
            all.push((id, limit));
        }
        let value = self.value(lines.value)?;
        // An index can also be there only for the shape.
        self.forget(&lines.directions.iter().flatten().map(|x| x.0).collect::<Vec<_>>(), false)?;
        Ok((value, all))
    }

    /// Writes a recursion, and gives its last value with its indices.
    fn recursion(&mut self, tree: &Tree) -> Result<Known, Refused> {
        let Some(("recursion", [turn, first, next])) = tree.call() else { return tree.refuse("a recursion takes an index, a start and the next value") };
        let ((step, limit), (before, start)) = (index(turn)?, index(first)?);
        let limit = self.value(limit)?;
        let id = self.w.within(limit);
        let (start, along) = self.kept(start, None)?;
        let kept = self.w.before(id, start);
        let indices: Vec<Id> = along.iter().map(|x| x.0).collect();
        self.declare(step, Known::Number(id))?;
        self.declare(before, if indices.is_empty() { Known::Number(kept) } else { Known::Kept(kept, indices.clone()) })?;
        let (next, _) = self.kept(next, Some(&along))?;
        self.w.next(kept, next);
        self.forget(&[before], true)?;
        // The recursion can turn without looking at which step it is.
        self.forget(&[step], false)?;
        let last = self.w.last(kept);
        Ok(if indices.is_empty() { Known::Number(last) } else { Known::Kept(last, indices) })
    }

    fn all(&mut self, trees: &[Tree]) -> Result<Vec<Id>, Refused> {
        trees.iter().map(|x| self.value(x)).collect()
    }
    /// A number of what a recursion keeps.
    fn read(&mut self, tree: &Tree, kept: Id, along: &[Id], places: &[Tree]) -> Result<Id, Refused> {
        if places.len() != along.len() {
            return tree.refuse(format!("the recursion keeps numbers along {} indices", along.len()));
        }
        let places = self.all(places)?;
        if places == along {
            return Ok(kept);
        }
        let all = self.w.for_all(kept, along);
        Ok(self.w.read(all, &places))
    }

    fn value(&mut self, tree: &Tree) -> Result<Id, Refused> {
        self.is_at(tree.line);
        let parts = match &tree.node {
            Node::Number(x) => return Ok(self.w.number(*x)),
            Node::Name(x) => {
                self.used.insert(x.clone());
                return match (self.names.get(x), self.sizes.get(x)) {
                    (Some(Known::Number(id)), _) | (None, Some(id)) => Ok(*id),
                    (Some(Known::Kept(..)), _) => tree.refuse(format!("{x} has indices")),
                    _ if self.of.settings.contains_key(x) => tree.refuse(format!("{x} is a setting, and a setting never changes what a kernel calculates")),
                    _ if self.of.tables.contains_key(x) => tree.refuse(format!("{x} is a table, and a number of it is read as ({x} ...)")),
                    _ => tree.refuse(format!("{x} is not known here")),
                };
            }
            Node::List(parts) => parts,
        };
        if let Some(id) = self.sizes.get(&tree.to_string()) {
            return Ok(*id);
        }
        // What a recursion keeps can be read where it is written.
        if let Some((first @ Tree { node: Node::List(_), .. }, places)) = parts.split_first() {
            let Known::Kept(last, along) = self.recursion(first)? else { return first.refuse("this recursion has no index") };
            return self.read(tree, last, &along, places);
        }
        let Some((word, given)) = tree.call() else { return tree.refuse("an operation or a table comes first in parentheses") };
        if let Some(Known::Kept(kept, along)) = self.names.get(word).cloned() {
            self.used.insert(word.into());
            return self.read(tree, kept, &along, given);
        }
        if let Some(&table) = self.tables.get(word) {
            let needed = self.of.tables[word].sizes.len();
            if given.len() != needed {
                return tree.refuse(format!("{word} has {needed} directions"));
            }
            self.used.insert(word.into());
            let places = self.all(given)?;
            self.is_at(tree.line);
            return Ok(self.w.read(table, &places));
        }
        match (word, given) {
            ("sum", [turn, term]) => {
                let (name, limit) = index(turn)?;
                let limit = self.value(limit)?;
                let id = self.w.within(limit);
                let zero = self.w.number(0.0);
                let before = self.w.before(id, zero);
                self.declare(name, Known::Number(id))?;
                let term = self.value(term)?;
                self.forget(&[name], false)?;
                let next = self.w.two(Two::Add, before, term);
                self.w.next(before, next);
                return Ok(self.w.last(before));
            }
            ("recursion", _) => match self.recursion(tree)? {
                Known::Number(id) => return Ok(id),
                Known::Kept(..) => return tree.refuse("what this recursion keeps has indices, so it is read as ((recursion ...) ...)"),
            },
            ("let", [named, rest]) => {
                let (name, value) = index(named)?;
                let id = self.value(value)?;
                self.declare(name, Known::Number(id))?;
                let rest = self.value(rest)?;
                self.forget(&[name], true)?;
                return Ok(rest);
            }
            _ => {}
        }
        let is_operation = word == "if" || one(word).is_some() || two(word).is_some();
        if !is_operation {
            return tree.refuse(format!("{word} is not an operation of the base or a table that this kernel reads"));
        }
        let all = self.all(given)?;
        self.is_at(tree.line);
        match (one(word), two(word), &all[..]) {
            (Some(what), _, &[a]) => Ok(self.w.one(what, a)),
            (_, Some(what), &[a, b]) => Ok(self.w.two(what, a, b)),
            (None, None, &[a, b, c]) => Ok(self.w.choose(a, b, c)),
            _ => tree.refuse(format!("{word} does not take {} numbers", all.len())),
        }
    }

    fn end(mut self, results: Vec<(String, Vec<Id>, Id, Vec<Id>)>) -> Result<What, Refused> {
        if let Some((name, table)) = self.of.tables.iter().find(|(name, x)| x.way != Way::Give && !self.used.contains(*name)) {
            return Err(Refused { line: table.line, why: format!("{name} is never read") });
        }
        let many = self.w.at_most(u32::MAX);
        let directions = self.w.number(self.each.len() as f64);
        let asked = self.w.given(Set::Natural, &[many, directions]);
        let one = self.w.within(many);
        let mut all_results = vec![];
        for (table, places, value, along) in results {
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
            all_results.push(Gives { table, places, value, along, all, at, some });
        }
        // The rules of a program hold here too.
        let program = self.w.end().map_err(|x| Refused { line: x.place.line as usize, why: format!("what the kernel calculates is not a program: {}", x.wrong) })?;
        Ok(What { program, sizes: self.sizes, tables: self.tables, each: self.each.into_iter().map(|x| (x.0, x.1)).collect(), results: all_results, asked: (many, asked) })
    }
}
