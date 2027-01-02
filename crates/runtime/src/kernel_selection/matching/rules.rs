//! The writings that are equal, and a short way to write them.

use crate::kernel_selection::matching::graph::{Inside, Name, Nth, Numbering, Op, Rule, Shape};
use crate::kernel_selection::trees::{Node, Tree, one, two};
use std::collections::HashMap;
use trognon_user_program::Two;

/// Each line is a writing, then an equal one, after `->` when nothing turns it back into the first one. Then come the holes that must not depend on an index, as `hole/index`,
/// or on the value of a sum so far, as `hole/so-far-index`.
/// `(sum k n x)` is the recursion that adds x for each k under n, and `(so-far k)` is its value before the step k.
const RULES: &[&str] = &[
    "(* ?a ?b) | (* ?b ?a)",
    "(+ ?a ?b) | (+ ?b ?a)",
    "(* ?a (* ?b ?c)) | (* (* ?a ?b) ?c)",
    "(/ ?a ?b) -> (* ?a (inverse ?b))",
    "(- ?a ?b) -> (+ ?a (opposite ?b))",
    "(opposite ?a) -> (* -1 ?a)",
    "(exp (+ ?a ?b)) -> (* (exp ?a) (exp ?b))",
    "(exp (* -1 ?a)) -> (inverse (exp ?a))",
    "(* (exp ?a) (inverse (exp ?a))) -> 1",
    "(inverse (* ?a ?b)) -> (* (inverse ?a) (inverse ?b))",
    "(inverse (inverse ?a)) -> ?a",
    "(* 1 ?a) -> ?a",
    "(+ 0 ?a) -> ?a",
    "(sum k ?n 1) -> ?n",
    "(sum k ?n (* ?c ?x)) | (* ?c (sum k ?n ?x)) | ?c/k ?c/so-far-k ?x/so-far-k",
    "(* ?c (sum k ?n ?x)) | (sum k ?n (* ?c ?x)) | ?x/so-far-k",
];

/// Reads a writing. The words that it does not know are indices, or tables when they come first in parentheses.
#[derive(Default)]
pub struct Reader {
    names: HashMap<String, Name>,
    tables: Numbering<String>,
}

impl Reader {
    /// The name behind this word.
    pub fn name(&mut self, word: &str) -> Name {
        let next = self.names.len() as Name;
        *self.names.entry(word.into()).or_insert(next)
    }

    /// The table behind this word.
    pub fn table(&mut self, word: &str) -> Nth {
        self.tables.of(&word.to_owned())
    }

    pub fn shape(&mut self, text: &str) -> Shape {
        self.of(&Tree::read(text).unwrap_or_else(|x| panic!("{text}: {x}")))
    }

    fn of(&mut self, tree: &Tree) -> Shape {
        let word = match &tree.node {
            Node::Number(x) => return Shape::node(*x, vec![]),
            Node::Name(x) if x.starts_with('?') => return Shape::Hole { name: self.name(x), on: None },
            Node::Name(x) => return Shape::index(self.name(x)),
            Node::List(_) => tree.call().expect("a word comes first in parentheses"),
        };
        match word {
            ("sum", [step, count, term]) => {
                let step = step.name().expect("a sum has an index");
                let before = self.name(&format!("before {step}"));
                let (step, count, term) = (self.name(step), self.of(count), self.of(term));
                let args = [count, Shape::node(0.0, vec![]), Shape::node(Two::Add, vec![Shape::before(before), term])];
                Shape::Node { op: Op::Recursion, bound: vec![step, before], args: args.map(Inside::Shape).into() }
            }
            ("so-far", [step]) => Shape::before(self.name(&format!("before {step}"))),
            (head, given) => {
                let op = match (one(head), two(head), head) {
                    (Some(what), ..) => what.into(),
                    (_, Some(what), _) => what.into(),
                    (.., "inverse") => Op::Inverse,
                    (.., "opposite") => Op::Opposite,
                    (.., "if") => Op::If,
                    _ => Op::Table(self.table(head)),
                };
                Shape::node(op, given.iter().map(|x| self.of(x)).collect())
            }
        }
    }
}

/// The rules of the maths. They hold for exact numbers, so they only serve to recognize (ADR 0060).
pub fn rules() -> Vec<Rule> {
    let read = |line: &&str| {
        let mut reader = Reader::default();
        let is_one_way = line.contains(" -> ");
        let line = line.replace(" -> ", " | ");
        let mut parts = line.split(" | ");
        let mut shape = || parts.next().map(|x| reader.shape(x)).expect("a rule has two writings");
        let (from, to) = (shape(), shape());
        let pair = |x: &str| x.split_once('/').map(|(hole, index)| (hole.to_owned(), index.to_owned())).expect("a hole, then an index");
        let without: Vec<_> = parts.flat_map(str::split_whitespace).map(pair).collect();
        let mut index = |word: &str| match word.strip_prefix("so-far-") {
            Some(step) => reader.name(&format!("before {step}")),
            None => reader.name(word),
        };
        let without: Vec<_> = without.iter().map(|(hole, word)| (index(hole), index(word))).collect();
        Rule { from, to, without, is_one_way }
    };
    RULES.iter().map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel_selection::matching::graph::{Arg, Found, Graph};
    use std::collections::BTreeMap;

    /// Whether the second writing is found equal to the first one. `i`, `j` and `m` are free.
    fn is_equal(a: &str, b: &str) -> bool {
        let (mut graph, mut reader) = (Graph::new(), Reader::default());
        let mut free = Found::default();
        for word in ["i", "j", "m"] {
            free.names.insert(reader.name(word), graph.slot());
        }
        let (a, b) = (reader.shape(a), reader.shape(b));
        let (a, b) = (graph.build(&a, &free), graph.build(&b, &free));
        graph.settle();
        graph.grow(&rules(), 4000);
        graph.is_same(&a, &b)
    }

    #[test]
    fn equal_writings_are_found() {
        for (a, b) in [
            // The name of an index says nothing.
            ("(sum k m (* (a i k) (b k j)))", "(sum l m (* (a i l) (b l j)))"),
            ("(sum k m (* (a i k) (b k j)))", "(sum k m (* (b k j) (a i k)))"),
            ("(* 2 (sum k m (a i k)))", "(sum k m (* (a i k) 2))"),
            ("(sum k m (/ (a i k) (c i)))", "(/ (sum k m (a i k)) (c i))"),
            ("(- (a i j) (b i j))", "(+ (* -1 (b i j)) (a i j))"),
            // The largest score can be taken away from all of them.
            ("(/ (exp (- (s i j) (t i))) (sum k m (exp (- (s i k) (t i)))))", "(/ (exp (s i j)) (sum k m (exp (s i k))))"),
            ("(sum k m (exp (- (a i k) (c i))))", "(* (exp (opposite (c i))) (sum k m (exp (a i k))))"),
            ("(sum k m (* (exp (- (a i k) (c i))) (b k j)))", "(* (exp (opposite (c i))) (sum k m (* (exp (a i k)) (b k j))))"),
            ("(/ (* (exp (a i j)) (b i j)) (* (exp (a i j)) (c i)))", "(/ (b i j) (c i))"),
            ("(/ 1 (/ 1 (a i j)))", "(a i j)"),
            ("(sum k m 1)", "m"),
            ("(* 0.5 4)", "2"),
        ] {
            assert!(is_equal(a, b), "{a} is {b}");
        }
    }

    /// Each rule gives its own equality, and nothing that is false, without the help of the others.
    #[test]
    fn a_rule_about_sums_works_alone() {
        for (a, b, wrong) in [
            ("(sum k m (* (c i) (a i k)))", "(* (c i) (sum k m (a i k)))", "(* (c i) (sum k m (a i m)))"),
        ] {
            let alone = |rule: &Rule, b: &str| {
                let (mut graph, mut reader) = (Graph::new(), Reader::default());
                let mut free = Found::default();
                for word in ["i", "j", "m"] {
                    free.names.insert(reader.name(word), graph.slot());
                }
                let (a, b) = (reader.shape(a), reader.shape(b));
                let (a, b) = (graph.build(&a, &free), graph.build(&b, &free));
                graph.settle();
                assert!(graph.grow(std::slice::from_ref(rule), 1000));
                graph.is_same(&a, &b)
            };
            assert!(rules().iter().any(|x| alone(x, b)), "{a} is {b}");
            assert!(!rules().iter().any(|x| alone(x, wrong)), "{a} is not {wrong}");
        }
    }

    #[test]
    fn other_writings_are_not_taken_for_equal() {
        for (a, b) in [
            ("(sum k m (* (a i k) (b k j)))", "(sum k m (* (a k i) (b k j)))"),
            ("(sum k m (* (a i k) (b k j)))", "(sum k m (* (a i k) (b j k)))"),
            ("(sum k m (* (a k i) (c k)))", "(* (c m) (sum k m (a k i)))"),
            ("(- (a i j) (b i j))", "(- (b i j) (a i j))"),
            ("(a i j)", "(a j i)"),
            ("(sum k m (exp (a k i)))", "(exp (sum k m (a k i)))"),
            ("(sum k m (exp (- (a i k) (c i))))", "(* (exp (opposite (c i))) (sum k m (exp (a i i))))"),
            ("(sum k m (* (exp (- (a i k) (c i))) (b k j)))", "(* (exp (opposite (c i))) (sum k m (* (exp (a i k)) (b i j))))"),
            // Only what is never 0 can leave both sides of a division.
            ("(/ (* (a i j) (b i j)) (* (a i j) (c i)))", "(/ (b i j) (c i))"),
            // A term that depends on the sum so far: with m = 2, one gives 8 and the other 6.
            ("(sum k m (* 2 (+ (so-far k) 1)))", "(* 2 (sum k m (+ (so-far k) 1)))"),
            ("(sum k m (* (so-far k) (a k)))", "(* (sum k m (so-far k)) (sum k m (a k)))"),
            // 64 bits round these to equal numbers.
            ("(+ 1 1e-30)", "1"),
            ("(* 3 (/ 1 3))", "0.9999999999999999"),
        ] {
            assert!(!is_equal(a, b), "{a} is not {b}");
        }
    }

    /// What a hole is in one try: a number, plus each index that it can depend on times another number.
    type Holes = BTreeMap<Name, (f64, BTreeMap<Name, f64>)>;

    fn value(shape: &Shape, names: &BTreeMap<Name, f64>, holes: &Holes) -> f64 {
        let (op, bound, args) = match shape {
            Shape::Hole { name, .. } => {
                let (start, times) = &holes[name];
                return start + times.iter().map(|(name, x)| x * names[name]).sum::<f64>();
            }
            Shape::Node { op, bound, args } => (*op, bound, args),
        };
        let of = |k: usize, names: &BTreeMap<Name, f64>| match &args[k] {
            Inside::Name(name) => names[name],
            Inside::Shape(shape) => value(shape, names, holes),
        };
        let x = |k: usize| of(k, names);
        match op {
            Op::Index | Op::Before => x(0),
            Op::Number(bits) => f64::from_bits(bits),
            Op::Inverse => 1.0 / x(0),
            Op::Opposite => -x(0),
            Op::Recursion => (0..x(0) as u32).fold(x(1), |before, step| {
                let mut inside = names.clone();
                inside.extend([(bound[0], f64::from(step)), (bound[1], before)]);
                of(2, &inside)
            }),
            Op::One(what) => what.of(x(0)),
            Op::Two(what) => what.of(x(0), x(1)),
            _ => panic!("no rule uses {op:?} yet, so say here how to calculate it"),
        }
    }

    /// The indices that each hole of a writing can depend on, and the holes that say how many steps there are.
    fn scopes(shape: &Shape, inside: &[Name], scopes: &mut BTreeMap<Name, Vec<Name>>, counts: &mut Vec<Name>) {
        match shape {
            Shape::Hole { name, .. } => scopes.entry(*name).or_insert_with(|| inside.to_vec()).retain(|x| inside.contains(x)),
            Shape::Node { op, bound, args } => {
                for (k, arg) in args.iter().enumerate() {
                    let Inside::Shape(arg) = arg else { continue };
                    if let (Op::Recursion, 0, Shape::Hole { name, .. }) = (op, k, arg) {
                        counts.push(*name);
                    }
                    let within = if *op == Op::Recursion && k == 2 { [inside, bound].concat() } else { inside.to_vec() };
                    self::tests::scopes(arg, &within, scopes, counts);
                }
            }
        }
    }

    /// Whether both writings of a rule have the same value in every try.
    fn holds(rule: &Rule) -> bool {
        let (mut free, mut counts) = (BTreeMap::new(), vec![]);
        scopes(&rule.from, &[], &mut free, &mut counts);
        let mut state = 1u64;
        let mut random = || {
            // The generator xorshift64 of Marsaglia.
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        (0..200).all(|k| {
            let mut hole = |(&name, on): (&Name, &Vec<Name>)| {
                if counts.contains(&name) {
                    return (name, (f64::from(k % 5), BTreeMap::new()));
                }
                let on = on.iter().filter(|index| !rule.without.contains(&(name, **index)));
                (name, (random(), on.map(|&index| (index, random())).collect()))
            };
            let holes: Holes = free.iter().map(&mut hole).collect();
            let (a, b) = (value(&rule.from, &BTreeMap::new(), &holes), value(&rule.to, &BTreeMap::new(), &holes));
            // Far more than 64 bits round in so few steps, and far less than what a false rule changes.
            (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
        })
    }

    /// A rule that the others already give only makes the search longer. Two lines that say one equality in both directions are one rule.
    #[test]
    fn no_rule_follows_from_the_others() {
        let sides = |text: &str| text.replace(" -> ", " | ").split(" | ").take(2).map(str::to_owned).collect::<std::collections::BTreeSet<String>>();
        for (rule, text) in rules().iter().zip(RULES) {
            let others: Vec<Rule> = rules().into_iter().zip(RULES).filter(|x| sides(x.1) != sides(text)).map(|x| x.0).collect();
            let (mut on, mut graph, mut found) = (BTreeMap::new(), Graph::new(), Found::default());
            let mut tables = Numbering::default();
            scopes(&rule.from, &[], &mut on, &mut vec![]);
            // Each hole is a table that nothing is known of, along every index that it can depend on.
            for (hole, mut on) in on {
                on.retain(|x| !rule.without.contains(&(hole, *x)));
                let slots: Vec<_> = on.iter().map(|x| *found.names.entry(*x).or_insert_with(|| graph.slot())).collect();
                let places = slots.into_iter().map(|x| Arg::Use(graph.put(Op::Index, vec![], vec![Arg::Slot(x)]))).collect();
                let table = graph.put(Op::Table(tables.of(&hole)), vec![], places);
                found.holes.insert(hole, (vec![], table));
            }
            let (from, to) = (graph.build(&rule.from, &found), graph.build(&rule.to, &found));
            graph.settle();
            graph.grow(&others, 4000);
            assert!(!graph.is_same(&from, &to), "{text} follows from the others");
        }
    }

    #[test]
    fn every_rule_holds_and_needs_each_of_its_conditions() {
        for (rule, text) in rules().iter().zip(RULES) {
            assert!(holds(rule), "{text}");
            for k in 0..rule.without.len() {
                let mut less = rule.clone();
                less.without.remove(k);
                // Without its condition, a hole can hold an index that the other writing does not have.
                let is_seen = std::panic::catch_unwind(|| !holds(&less)).unwrap_or(true);
                assert!(is_seen, "{text} does not need its condition {k}");
            }
        }
    }
}
