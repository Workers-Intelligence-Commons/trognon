//! Classes of equal writings, whatever the names of their indices: a slotted e-graph.
//!
//! The slots of a class are the indices that its value depends on. A use of a class says which index stands in each of its
//! slots, so f(i, j) and f(j, i) are two uses of one class.

use std::{collections::{BTreeMap, BTreeSet, HashMap, HashSet}, sync::Arc};
use trognon_user_program::{One, Two};

pub type Slot = u32;
pub type Class = usize;
/// Pairs in the order of their first number.
type Map = Vec<(Slot, Slot)>;

/// A table or a size in an abstract writing. It does not say which one of a program it is, so that the same maths with other
/// tables are the same. Only [`Numbering`] makes one, and it knows what is behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Nth(u32);

/// Numbers in the order in which they are asked for, and what is behind each one.
#[derive(Debug)]
pub struct Numbering<T> {
    all: Vec<T>,
    known: HashMap<T, Nth>,
}
impl<T> Default for Numbering<T> {
    fn default() -> Self {
        Numbering { all: vec![], known: HashMap::new() }
    }
}
impl<T: Clone + Eq + std::hash::Hash> Numbering<T> {
    pub fn of(&mut self, x: &T) -> Nth {
        if let Some(nth) = self.known.get(x) {
            return *nth;
        }
        let nth = Nth(self.all.len() as u32);
        self.all.push(x.clone());
        self.known.insert(x.clone(), nth);
        nth
    }
    pub fn behind(&self, x: Nth) -> &T {
        &self.all[x.0 as usize]
    }
}

/// An operation. `T` says what its tables and its sizes are: a step of a program, or a number that says nothing of the program.
/// The graph only takes the second one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Op<T = Nth> {
    /// The value of an index.
    Index,
    /// The value of a recursion before a step. Its slot is the one that the recursion binds for it.
    Before,
    /// A number, by its bits.
    Number(u64),
    One(One),
    Two(Two),
    /// 1 divided by a number.
    Inverse,
    /// 0 less a number.
    Opposite,
    If,
    /// Binds the step and the value before it. It is given how many steps there are, the start and the next value.
    ///
    /// When it goes from a function to the next one, it also binds the indices of the function. It is then also given the
    /// place where the last one is read, and the limit of each of these indices. `Before` is given a place too.
    Recursion,
    /// Reads this table. It is given the places.
    Table(T),
    /// In a writing with holes, reads one table, whichever it is. The same number stands for the same table everywhere.
    Unknown(Name),
    /// A number that does not change during a run, for example a size.
    Fixed(T),
}
impl<T> From<One> for Op<T> {
    fn from(x: One) -> Op<T> {
        Op::One(x)
    }
}
impl<T> From<Two> for Op<T> {
    fn from(x: Two) -> Op<T> {
        Op::Two(x)
    }
}
impl<T> From<f64> for Op<T> {
    fn from(x: f64) -> Op<T> {
        // Both zeros are the same exact number.
        Op::Number((x + 0.0).to_bits())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Use {
    class: Class,
    /// Which index stands in each slot of the class.
    slots: Map,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Arg {
    Slot(Slot),
    Use(Use),
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Node {
    op: Op,
    bound: Vec<Slot>,
    args: Vec<Arg>,
}

/// An index in a [`Shape`].
pub type Name = u32;
/// A writing with holes.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape<T = Nth> {
    /// Anything. With `on`, it depends on no other index than these. The same hole stands for the same thing everywhere.
    Hole { name: Name, on: Option<Vec<Name>> },
    /// Two writings can share their parts, so a copy costs nothing.
    Node { op: Op<T>, bound: Vec<Name>, args: Arc<[Inside<T>]> },
}
#[derive(Debug, Clone, PartialEq)]
pub enum Inside<T = Nth> {
    Name(Name),
    Shape(Shape<T>),
}

/// What the names and the holes of a shape are in one of its matches.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub names: BTreeMap<Name, Slot>,
    /// The indices in `on`, then what the hole is.
    pub holes: BTreeMap<Name, (Vec<Slot>, Use)>,
    /// The table behind each unknown one.
    pub tables: BTreeMap<Name, Nth>,
}

/// Two writings with the same value.
#[derive(Debug, Clone)]
pub struct Rule {
    pub from: Shape,
    pub to: Shape,
    /// The hole does not depend on this index.
    pub without: Vec<(Name, Name)>,
    /// Nothing turns the second writing back into the first one. Every program reaches the second one, and maybe not the first.
    pub is_one_way: bool,
}

#[derive(Clone, Debug, Default)]
struct Members {
    slots: BTreeSet<Slot>,
    nodes: BTreeSet<Node>,
    /// The ways to exchange the slots that leave the value as it is.
    symmetries: BTreeSet<Map>,
}

#[derive(Debug, Default, Clone)]
pub struct Graph {
    classes: Vec<Members>,
    /// The class that took the place of this one, and for each of its slots, the one here.
    parents: Vec<Option<(Class, Map)>>,
    known: HashMap<Node, (Class, Map)>,
    next: Slot,
}

fn get(map: &Map, slot: Slot) -> Option<Slot> {
    map.binary_search_by_key(&slot, |x| x.0).ok().map(|k| map[k].1)
}
fn sorted(all: impl IntoIterator<Item = (Slot, Slot)>) -> Map {
    let mut map: Map = all.into_iter().collect();
    map.sort_unstable();
    map
}
fn same(slots: &BTreeSet<Slot>) -> Map {
    slots.iter().map(|&s| (s, s)).collect()
}

/// Each number that a map has not met yet gets a new one.
struct Names<'a, F: FnMut() -> Slot>(&'a mut BTreeMap<Slot, Slot>, F);
impl<F: FnMut() -> Slot> Names<'_, F> {
    fn of(&mut self, slot: Slot) -> Slot {
        *self.0.entry(slot).or_insert_with(&mut self.1)
    }
    fn node(&mut self, node: &Node) -> Node {
        let bound = node.bound.iter().map(|&b| self.of(b)).collect();
        let args = node.args.iter().map(|arg| self.arg(arg)).collect();
        Node { op: node.op, bound, args }
    }
    fn arg(&mut self, arg: &Arg) -> Arg {
        match arg {
            Arg::Slot(slot) => Arg::Slot(self.of(*slot)),
            Arg::Use(x) => Arg::Use(Use { class: x.class, slots: x.slots.iter().map(|&(s, t)| (s, self.of(t))).collect() }),
        }
    }
}

impl Graph {
    pub fn new() -> Graph {
        Graph::default()
    }
    pub fn slot(&mut self) -> Slot {
        self.next += 1;
        self.next
    }
    /// How many writings there are.
    pub fn size(&self) -> usize {
        self.classes.iter().map(|x| x.nodes.len()).sum()
    }
    /// The indices that a value depends on.
    pub fn indices(&self, x: &Use) -> Vec<Slot> {
        self.find(x).slots.iter().map(|x| x.1).collect()
    }
    fn alive(&self) -> impl Iterator<Item = Class> + use<> {
        let alive: Vec<Class> = (0..self.classes.len()).filter(|&i| self.parents[i].is_none()).collect();
        alive.into_iter()
    }

    fn find(&self, x: &Use) -> Use {
        let Use { mut class, mut slots } = x.clone();
        while let Some((parent, map)) = &self.parents[class] {
            slots = map.iter().filter_map(|&(s, t)| Some((s, get(&slots, t)?))).collect();
            class = *parent;
        }
        slots.retain(|x| self.classes[class].slots.contains(&x.0));
        Use { class, slots }
    }

    /// The same node for every choice of names, and for each way to get it, the index behind each of its names.
    fn shape(&self, node: &Node) -> (Node, Vec<Map>) {
        let mut ways: Vec<Vec<Arg>> = vec![vec![]];
        for arg in &node.args {
            let choices: Vec<Arg> = match arg {
                Arg::Slot(_) => vec![arg.clone()],
                Arg::Use(x) => {
                    let x = self.find(x);
                    let symmetries = &self.classes[x.class].symmetries;
                    symmetries.iter().map(|p| Arg::Use(Use { class: x.class, slots: p.iter().filter_map(|&(s, t)| Some((s, get(&x.slots, t)?))).collect() })).collect()
                }
            };
            ways = ways.iter().flat_map(|way| choices.iter().map(|x| [&way[..], std::slice::from_ref(x)].concat())).collect();
        }
        let mut best: Option<(Node, Vec<Map>)> = None;
        for args in ways {
            let (mut names, mut count) = (BTreeMap::new(), 0);
            let next = || {
                count += 1;
                count - 1
            };
            let key = Names(&mut names, next).node(&Node { op: node.op, bound: node.bound.clone(), args });
            let back = sorted(names.into_iter().filter(|x| !node.bound.contains(&x.0)).map(|(s, n)| (n, s)));
            match &mut best {
                Some((least, _)) if key > *least => {}
                Some((least, backs)) if key == *least => {
                    if !backs.contains(&back) {
                        backs.push(back);
                    }
                }
                _ => best = Some((key, vec![back])),
            }
        }
        best.expect("a class has at least the symmetry that changes nothing")
    }

    fn add(&mut self, node: &Node) -> Use {
        let (key, backs) = self.shape(node);
        if let Some((class, map)) = self.known.get(&key) {
            let slots = map.iter().filter_map(|&(s, n)| Some((s, get(&backs[0], n)?))).collect();
            return self.find(&Use { class: *class, slots });
        }
        let class = self.classes.len();
        let (mut names, mut next) = (BTreeMap::new(), self.next);
        let own = Names(&mut names, || {
            next += 1;
            next
        })
        .node(&key);
        self.next = next;
        let slots: BTreeSet<Slot> = backs[0].iter().map(|x| names[&x.0]).collect();
        self.classes.push(Members { nodes: BTreeSet::from([own]), symmetries: BTreeSet::from([same(&slots)]), slots });
        self.parents.push(None);
        self.known.insert(key, (class, sorted(backs[0].iter().map(|x| (names[&x.0], x.0)))));
        Use { class, slots: sorted(backs[0].iter().map(|x| (names[&x.0], x.1))) }
    }

    /// Keeps only these slots. What does not matter for one writing does not matter for those that are equal to it.
    fn shrink(&mut self, class: Class, mut keep: BTreeSet<Slot>) {
        let of = &mut self.classes[class];
        loop {
            let less: BTreeSet<Slot> = keep.iter().copied().filter(|&s| of.symmetries.iter().all(|p| get(p, s).is_some_and(|t| keep.contains(&t)))).collect();
            if less == keep {
                break;
            }
            keep = less;
        }
        of.symmetries = of.symmetries.iter().map(|p| p.iter().copied().filter(|x| keep.contains(&x.0)).collect()).collect();
        of.slots = keep;
    }

    fn close(&mut self, class: Class) {
        let all = &mut self.classes[class].symmetries;
        loop {
            let more: Vec<Map> = all.iter().flat_map(|p| all.iter().map(|q| p.iter().filter_map(|&(s, t)| Some((s, get(q, t)?))).collect::<Map>())).filter(|x| !all.contains(x)).collect();
            if more.is_empty() {
                return;
            }
            all.extend(more);
        }
    }

    /// Says that two values are equal. Gives whether this was not known.
    pub fn join(&mut self, a: &Use, b: &Use) -> bool {
        let mut changed = false;
        let (a, b) = loop {
            let (a, b) = (self.find(a), self.find(b));
            if a == b {
                return changed;
            }
            // An index that one of them does not depend on changes neither.
            let of = |x: &Use| x.slots.iter().map(|x| x.1).collect::<BTreeSet<Slot>>();
            let both: BTreeSet<Slot> = &of(&a) & &of(&b);
            let mut is_smaller = false;
            for x in [&a, &b] {
                if both.len() < x.slots.len() {
                    self.shrink(x.class, x.slots.iter().filter(|x| both.contains(&x.1)).map(|x| x.0).collect());
                    is_smaller = true;
                }
            }
            if !is_smaller {
                break (a, b);
            }
            changed = true;
        };
        let back = sorted(a.slots.iter().map(|&(s, t)| (t, s)));
        // From the slots of `b` to those of `a`.
        let to = sorted(b.slots.iter().map(|&(s, t)| (s, get(&back, t).expect("both have the same indices"))));
        if a.class == b.class {
            changed |= self.classes[a.class].symmetries.insert(to);
            self.close(a.class);
            return changed;
        }
        self.parents[b.class] = Some((a.class, sorted(to.iter().map(|&(s, t)| (t, s)))));
        let old = std::mem::take(&mut self.classes[b.class]);
        let moved = old.symmetries.iter().map(|p| sorted(p.iter().filter_map(|&(s, t)| Some((get(&to, s)?, get(&to, t)?)))));
        self.classes[a.class].symmetries.extend(moved);
        self.close(a.class);
        for node in &old.nodes {
            // The slots that the class does not have keep their names, because no other class has them.
            let mut names: BTreeMap<Slot, Slot> = to.iter().copied().collect();
            let mut own = |s: Slot| *names.entry(s).or_insert(s);
            let bound = node.bound.iter().map(|&b| own(b)).collect();
            let args = node.args.iter().map(|x| match x {
                Arg::Slot(s) => Arg::Slot(own(*s)),
                Arg::Use(x) => Arg::Use(Use { class: x.class, slots: x.slots.iter().map(|&(s, t)| (s, own(t))).collect() }),
            });
            let args = args.collect();
            self.classes[a.class].nodes.insert(Node { op: node.op, bound, args });
        }
        true
    }

    /// Joins the classes whose writings became the same.
    pub fn settle(&mut self) {
        let mut changed = true;
        while changed {
            changed = false;
            self.known.clear();
            for class in self.alive() {
                let old: Vec<Node> = self.classes[class].nodes.iter().cloned().collect();
                let mut kept = BTreeMap::new();
                for node in &old {
                    if self.parents[class].is_some() {
                        break;
                    }
                    let (key, backs) = self.shape(node);
                    kept.entry(key.clone()).or_insert_with(|| node.clone());
                    for back in backs {
                        let used: BTreeSet<Slot> = back.iter().map(|x| x.1).collect();
                        if !self.classes[class].slots.is_subset(&used) {
                            let keep = &self.classes[class].slots & &used;
                            self.shrink(class, keep);
                            changed = true;
                        }
                        let slots = &self.classes[class].slots;
                        if let Some((other, map)) = self.known.get(&key) {
                            let slots_there = map.iter().filter_map(|&(s, n)| Some((s, get(&back, n)?))).collect();
                            let (here, there) = (Use { class, slots: same(slots) }, Use { class: *other, slots: slots_there });
                            changed |= self.join(&here, &there);
                        } else {
                            let map = sorted(back.iter().filter(|x| slots.contains(&x.1)).map(|&(n, s)| (s, n)));
                            self.known.insert(key.clone(), (class, map));
                        }
                        if self.parents[class].is_some() {
                            break;
                        }
                    }
                }
                if self.parents[class].is_none() {
                    let nodes = &mut self.classes[class].nodes;
                    nodes.retain(|x| !old.contains(x));
                    nodes.extend(kept.into_values());
                }
            }
        }
    }

    /// Whether two values are known to be equal.
    pub fn is_same(&self, a: &Use, b: &Use) -> bool {
        let (a, b) = (self.find(a), self.find(b));
        a.class == b.class && self.classes[a.class].symmetries.iter().any(|p| p.iter().all(|&(s, t)| get(&a.slots, s) == get(&b.slots, t)))
    }

    /// Adds a writing. Its names and its holes are those of `found`, and each other name is a new index.
    pub fn build(&mut self, shape: &Shape, found: &Found) -> Use {
        match shape {
            Shape::Hole { name, .. } => found.holes[name].1.clone(),
            Shape::Node { op, bound, args } => {
                let mut own = None;
                for &b in bound {
                    // What the holes hold already uses the index that this name was found to be.
                    let slot = found.names.get(&b).copied().unwrap_or_else(|| self.slot());
                    own.get_or_insert_with(|| found.clone()).names.insert(b, slot);
                }
                let inside = own.as_ref().unwrap_or(found);
                let args = args.iter().map(|x| match x {
                    Inside::Name(name) => Arg::Slot(inside.names[name]),
                    Inside::Shape(shape) => Arg::Use(self.build(shape, inside)),
                });
                let args = args.collect();
                self.add(&Node { op: *op, bound: bound.iter().map(|b| inside.names[b]).collect(), args })
            }
        }
    }

    /// Adds one operation on what is there.
    pub fn put(&mut self, op: Op, bound: Vec<Slot>, args: Vec<Arg>) -> Use {
        self.add(&Node { op, bound, args })
    }
    /// The class of a value. Two values that were found equal have the same one.
    pub fn class(&self, x: &Use) -> Class {
        let mut class = x.class;
        while let Some((parent, _)) = &self.parents[class] {
            class = *parent;
        }
        class
    }

    /// How the indices of one use of a class are those of another use of the same class. None when they are not of one class.
    pub fn between(&self, from: &Use, to: &Use) -> Option<BTreeMap<Slot, Slot>> {
        let (from, to) = (self.find(from), self.find(to));
        (from.class == to.class).then(|| from.slots.iter().filter_map(|&(s, t)| Some((t, get(&to.slots, s)?))).collect())
    }

    /// The two values of each product, or of each quotient, that this value is equal to.
    pub fn sides(&self, x: &Use, of: Two) -> Vec<[Use; 2]> {
        let x = self.find(x);
        let there = |side: &Use| {
            let side = self.find(side);
            let slots = side.slots.iter().map(|&(s, t)| Some((s, get(&x.slots, t)?))).collect::<Option<Map>>()?;
            Some(Use { class: side.class, slots })
        };
        let both = |node: &Node| match &node.args[..] {
            [Arg::Use(a), Arg::Use(b)] if node.op == Op::Two(of) => Some([there(a)?, there(b)?]),
            _ => None,
        };
        self.classes[x.class].nodes.iter().filter_map(both).collect()
    }

    /// Every way to read a shape in a value.
    pub fn read(&mut self, shape: &Shape, x: &Use, found: &Found) -> Vec<Found> {
        let x = self.find(x);
        match shape {
            Shape::Hole { name, on } => {
                let here: Vec<Slot> = on.iter().flatten().map(|x| found.names[x]).collect();
                if on.is_some() && !x.slots.iter().all(|x| here.contains(&x.1)) {
                    return vec![];
                }
                if let Some((there, old)) = found.holes.get(name) {
                    let to: BTreeMap<Slot, Slot> = there.iter().copied().zip(here).collect();
                    let slots = old.slots.iter().map(|&(s, t)| (s, to.get(&t).copied().unwrap_or(t))).collect();
                    let is_same = self.is_same(&Use { class: old.class, slots }, &x);
                    return if is_same { vec![found.clone()] } else { vec![] };
                }
                let mut found = found.clone();
                found.holes.insert(*name, (here, x));
                return vec![found];
            }
            Shape::Node { .. } => {}
        }
        let Members { nodes, symmetries, .. } = self.classes[x.class].clone();
        nodes.iter().flat_map(|node| self.read_node(shape, &x, node, &symmetries, found)).collect()
    }
    /// The same for one writing of this value.
    fn read_node(&mut self, shape: &Shape, x: &Use, node: &Node, symmetries: &BTreeSet<Map>, found: &Found) -> Vec<Found> {
        let Shape::Node { op, bound, args } = shape else { return vec![] };
        let is_op = |there: Op| match (*op, there) {
            (Op::Unknown(name), Op::Table(table)) => found.tables.get(&name).is_none_or(|x| *x == table),
            (here, there) => here == there,
        };
        let mut all = vec![];
        if is_op(node.op) && node.args.len() == args.len() && node.bound.len() == bound.len() {
            for p in symmetries {
                let mut names: BTreeMap<Slot, Slot> = p.iter().filter_map(|&(s, t)| Some((s, get(&x.slots, t)?))).collect();
                let mut next = self.next;
                let node = Names(&mut names, || {
                    next += 1;
                    next
                })
                .node(node);
                self.next = next;
                let mut start = found.clone();
                if let (Op::Unknown(name), Op::Table(table)) = (*op, node.op) {
                    start.tables.insert(name, table);
                }
                start.names.extend(bound.iter().copied().zip(node.bound.iter().copied()));
                let mut ways = vec![start];
                for (inside, arg) in args.iter().zip(&node.args) {
                    ways = match (inside, arg) {
                        (Inside::Name(name), Arg::Slot(slot)) => ways.into_iter().filter(|x| x.names.get(name) == Some(slot)).collect(),
                        (Inside::Shape(shape), Arg::Use(x)) => ways.iter().flat_map(|found| self.read(shape, x, found)).collect(),
                        _ => vec![],
                    };
                }
                all.extend(ways);
            }
        }
        all
    }

    /// Whether the holes of a match do not depend on what the rule forbids.
    fn allows(&self, rule: &Rule, found: &Found) -> bool {
        rule.without.iter().all(|(hole, name)| !self.indices(&found.holes[hole].1).contains(&found.names[name]))
    }

    /// The writing that every equal one is turned into: it has the fewest parts that a rule in one way replaces, then the fewest
    /// operations. `names` gives the name of each index that the value depends on.
    pub fn simplest(&mut self, x: &Use, names: &BTreeMap<Slot, Name>, rules: &[Rule]) -> Shape {
        let mut replaced: HashSet<(Class, Node)> = HashSet::new();
        for class in self.alive() {
            let Members { slots, nodes, symmetries } = self.classes[class].clone();
            let here = Use { class, slots: same(&slots) };
            for node in nodes {
                let is_replaced = |rule: &Rule| self.read_node(&rule.from, &here, &node, &symmetries, &Found::default()).iter().any(|found| self.allows(rule, found));
                if rules.iter().filter(|x| x.is_one_way).any(is_replaced) {
                    replaced.insert((class, node));
                }
            }
        }
        let mut best: BTreeMap<Class, ((usize, usize), &Node)> = BTreeMap::new();
        loop {
            let mut changed = false;
            for class in self.alive() {
                for node in &self.classes[class].nodes {
                    // A writing can name an index that its value does not depend on. An equal one does not.
                    let is_known = |s: &Slot| self.classes[class].slots.contains(s) || node.bound.contains(s);
                    let is_known = |x: &Arg| match x {
                        Arg::Slot(s) => is_known(s),
                        Arg::Use(x) => self.find(x).slots.iter().all(|x| is_known(&x.1)),
                    };
                    if !node.args.iter().all(is_known) {
                        continue;
                    }
                    let of = |x: &Arg| match x {
                        Arg::Slot(_) => Some((0, 0)),
                        Arg::Use(x) => best.get(&self.find(x).class).map(|x| x.0),
                    };
                    let is_replaced = replaced.contains(&(class, node.clone()));
                    let more = |all: (usize, usize), x| of(x).map(|x| (all.0.saturating_add(x.0), all.1.saturating_add(x.1)));
                    let Some(cost) = node.args.iter().try_fold((is_replaced as usize, 1), more) else { continue };
                    if best.get(&class).is_none_or(|x| cost < x.0) {
                        best.insert(class, (cost, node));
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let mut next = names.values().max().map_or(0, |x| x + 1);
        self.written(x, names, &best, &mut next)
    }
    fn written(&self, x: &Use, names: &BTreeMap<Slot, Name>, best: &BTreeMap<Class, ((usize, usize), &Node)>, next: &mut Name) -> Shape {
        let x = self.find(x);
        let node = best[&x.class].1;
        let mut inside: BTreeMap<Slot, Name> = x.slots.iter().map(|(s, t)| (*s, names[t])).collect();
        let bound = node.bound.iter().map(|&b| {
            *next += 1;
            inside.insert(b, *next - 1);
            *next - 1
        });
        let bound = bound.collect();
        let args = node.args.iter().map(|x| match x {
            Arg::Slot(s) => Inside::Name(inside[s]),
            Arg::Use(x) => {
                // What this class does not depend on needs no name.
                let x = self.find(x);
                Inside::Shape(self.written(&x, &inside, best, next))
            }
        });
        Shape::Node { op: node.op, bound, args: args.collect() }
    }

    /// The number that a class is, when it is one.
    pub fn number(&self, x: &Use) -> Option<f64> {
        self.classes[self.find(x).class].nodes.iter().find_map(|x| if let Op::Number(bits) = x.op { Some(f64::from_bits(bits)) } else { None })
    }

    /// Adds equal writings until there is nothing to add. Some have no end, so it also stops when there are as many new ones as
    /// if each rule served once at each place that is written. Gives whether all were found.
    pub fn grow_enough(&mut self, rules: &[Rule]) -> bool {
        let size = self.size();
        self.grow(rules, size.saturating_add(size.saturating_mul(rules.len())))
    }

    /// Adds equal writings until there is nothing to add, or more than `most` writings. Gives whether all were found.
    ///
    /// Each rule has the same share of `most` in a round. One that finds more, for example that a product can be turned, waits
    /// for some rounds, then has twice as much, so that it does not keep the others from making the writings shorter.
    pub fn grow(&mut self, rules: &[Rule], most: usize) -> bool {
        let mut done = HashSet::new();
        let share = most.div_ceil(rules.len().max(1));
        // How often each rule found too much, and the round when it comes back.
        let mut waits = vec![(0u32, 0usize); rules.len()];
        for round in 0.. {
            let mut found_by: Vec<Vec<(Use, Found)>> = vec![vec![]; rules.len()];
            let mut is_whole = true;
            for class in self.alive() {
                let x = Use { class, slots: same(&self.classes[class].slots) };
                for (k, rule) in rules.iter().enumerate() {
                    let (times, back) = waits[k];
                    if round < back {
                        is_whole = false;
                        continue;
                    }
                    let Shape::Node { op, .. } = &rule.from else { unreachable!("a rule begins with an operation") };
                    if !self.classes[class].nodes.iter().any(|n| n.op == *op) {
                        continue;
                    }
                    for found in self.read(&rule.from, &x, &Found::default()) {
                        if self.allows(rule, &found) {
                            found_by[k].push((x.clone(), found));
                        }
                    }
                    if found_by[k].len() > share << times.min(usize::BITS / 2) {
                        waits[k] = (times + 1, round + 2 + times as usize);
                        found_by[k].clear();
                        is_whole = false;
                    }
                }
                let nodes: Vec<Node> = self.classes[class].nodes.iter().cloned().collect();
                for node in nodes.iter().filter(|x| x.bound.is_empty()) {
                    let args: Option<Vec<f64>> = node.args.iter().map(|x| if let Arg::Use(x) = x { self.number(x) } else { None }).collect();
                    if let Some(number) = args.and_then(|x| exact(node.op, &x))
                        && done.insert((class, number.to_bits()))
                    {
                        let number = self.add(&Node { op: number.into(), bound: vec![], args: vec![] });
                        self.join(&x, &number);
                    }
                }
            }
            let mut changed = false;
            for (rule, (x, found)) in rules.iter().zip(found_by).flat_map(|(rule, all)| all.into_iter().map(move |x| (rule, x))) {
                let new = self.build(&rule.to, &found);
                changed |= self.join(&x, &new);
                if self.size() > most {
                    self.settle();
                    return false;
                }
            }
            self.settle();
            if !changed && is_whole {
                return true;
            }
        }
        unreachable!("the rounds have no end of their own")
    }
}

/// The result, only when 64 bits hold it without rounding, because the writings are equal for exact numbers.
fn exact(op: Op, x: &[f64]) -> Option<f64> {
    // The product of two numbers of 53 bits has at most 106 bits. From here on, the last of them is not under the smallest
    // number of the format, so `mul_add` sees everything that the rounding lost.
    let least = f64::MIN_POSITIVE * 2f64.powi(f64::MANTISSA_DIGITS as i32);
    let is_product = |a: f64, b: f64, p: f64| a == 0.0 || b == 0.0 || (p.abs() >= least && a.mul_add(b, -p) == 0.0);
    let quotient = |a: f64, b: f64| Some(a / b).filter(|q| b != 0.0 && is_product(*q, b, a) && (*q != 0.0 || a == 0.0));
    let sum = |a: f64, b: f64| {
        let s = a + b;
        let rest = s - a;
        Some(s).filter(|_| (a - (s - rest)) + (b - rest) == 0.0)
    };
    let result = match (op, x) {
        (Op::Inverse, &[a]) => quotient(1.0, a),
        (Op::Opposite, &[a]) => Some(-a),
        (Op::Two(Two::Add), &[a, b]) => sum(a, b),
        (Op::Two(Two::Subtract), &[a, b]) => sum(a, -b),
        (Op::Two(Two::Multiply), &[a, b]) => Some(a * b).filter(|p| is_product(a, b, *p)),
        (Op::Two(Two::Divide), &[a, b]) => quotient(a, b),
        _ => None,
    };
    result.filter(|x| x.is_finite())
}

impl<T: Copy> Op<T> {
    pub fn with<U>(self, to: &mut impl FnMut(T) -> U) -> Op<U> {
        match self {
            Op::Table(x) => Op::Table(to(x)),
            Op::Fixed(x) => Op::Fixed(to(x)),
            Op::Index => Op::Index,
            Op::Before => Op::Before,
            Op::Number(x) => Op::Number(x),
            Op::One(x) => Op::One(x),
            Op::Two(x) => Op::Two(x),
            Op::Inverse => Op::Inverse,
            Op::Opposite => Op::Opposite,
            Op::If => Op::If,
            Op::Recursion => Op::Recursion,
            Op::Unknown(x) => Op::Unknown(x),
        }
    }
}

impl<T: Copy + PartialEq> Shape<T> {
    /// The same writing, where each table and each size becomes what this says.
    pub fn with<U>(&self, to: &mut impl FnMut(T) -> U) -> Shape<U> {
        let (op, bound, args) = match self {
            Shape::Hole { name, on } => return Shape::Hole { name: *name, on: on.clone() },
            Shape::Node { op, bound, args } => (op, bound.clone(), args),
        };
        let op = op.with(to);
        let args = args.iter().map(|x| match x {
            Inside::Name(x) => Inside::Name(*x),
            Inside::Shape(x) => Inside::Shape(x.with(to)),
        });
        Shape::Node { op, bound, args: args.collect() }
    }
    pub fn node(op: impl Into<Op<T>>, args: Vec<Shape<T>>) -> Shape<T> {
        Shape::Node { op: op.into(), bound: vec![], args: args.into_iter().map(Inside::Shape).collect() }
    }
    pub fn index(name: Name) -> Shape<T> {
        Shape::Node { op: Op::Index, bound: vec![], args: [Inside::Name(name)].into() }
    }
    pub fn before(name: Name) -> Shape<T> {
        Shape::Node { op: Op::Before, bound: vec![], args: [Inside::Name(name)].into() }
    }
    pub fn number(&self) -> Option<f64> {
        if let Shape::Node { op: Op::Number(bits), .. } = self { Some(f64::from_bits(*bits)) } else { None }
    }
    /// Both sides, when it is this operation.
    pub fn sides(&self, of: Two) -> Option<[&Shape<T>; 2]> {
        match self {
            Shape::Node { op, args, .. } if *op == Op::Two(of) => match &args[..] {
                [Inside::Shape(a), Inside::Shape(b)] => Some([a, b]),
                _ => None,
            },
            _ => None,
        }
    }
    /// How many operations are written.
    pub fn length(&self) -> usize {
        match self {
            Shape::Hole { .. } => 1,
            Shape::Node { args, .. } => 1 + args.iter().map(|x| if let Inside::Shape(x) = x { x.length() } else { 0 }).sum::<usize>(),
        }
    }
    /// At how many places it has a hole or reads a table.
    pub fn reads(&self) -> usize {
        match self {
            Shape::Hole { .. } => 1,
            Shape::Node { op, args, .. } => {
                let inside = args.iter().map(|x| if let Inside::Shape(x) = x { x.reads() } else { 0 }).sum::<usize>();
                inside + matches!(op, Op::Unknown(_)) as usize
            }
        }
    }
    /// Whether it depends on this index: it names it elsewhere than inside of a recursion that goes over it.
    pub fn depends_on(&self, name: Name) -> bool {
        let Shape::Node { bound, args, .. } = self else { return false };
        !bound.contains(&name) && args.iter().any(|x| match x {
            Inside::Name(x) => *x == name,
            Inside::Shape(x) => x.depends_on(name),
        })
    }
    /// Whether this name is somewhere in the writing.
    pub fn names(&self, name: Name) -> bool {
        match self {
            Shape::Hole { on, .. } => on.iter().flatten().any(|x| *x == name),
            Shape::Node { args, .. } => args.iter().any(|x| match x {
                Inside::Name(x) => *x == name,
                Inside::Shape(x) => x.names(name),
            }),
        }
    }
}

/// As the rules are written, with a number for each index, table and hole.
impl<T: Copy + PartialEq + std::fmt::Debug> std::fmt::Display for Shape<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (op, bound, args) = match self {
            Shape::Hole { name, on } => return write!(f, "?{name}{:?}", on.as_deref().unwrap_or_default()),
            Shape::Node { op: Op::Index, args, .. } | Shape::Node { op: Op::Before, args, .. } if matches!(args[..], [Inside::Name(_)]) => {
                let Inside::Name(name) = args[0] else { unreachable!("it was just looked at") };
                return write!(f, "{}{name}", if matches!(self, Shape::Node { op: Op::Before, .. }) { "before" } else { "i" });
            }
            Shape::Node { op: Op::Number(bits), .. } => return write!(f, "{}", f64::from_bits(*bits)),
            Shape::Node { op, bound, args } => (op, bound, args),
        };
        write!(f, "({op:?}")?;
        bound.iter().try_for_each(|x| write!(f, " i{x}"))?;
        for x in args.iter() {
            match x {
                Inside::Name(x) => write!(f, " i{x}")?,
                Inside::Shape(x) => write!(f, " {x}")?,
            }
        }
        write!(f, ")")
    }
}
