//! The maths of a value of a program, written as one [`Shape`].

use crate::kernel_selection::ir::graph::{Inside, Name, Op, Shape};
use std::collections::{BTreeMap, BTreeSet};
use trognon_user_program::{Id, Program, Step, Two};

/// Writes a value with the tables that the program is given. Each of its free indices has the number of its step as name.
///
/// A table that the program calculates is replaced by what it calculates, as many tables back as `most` steps allow. What is
/// left is read as a table with the number of its step, which is also true and says less.
pub fn maths(program: &Program, value: Id, most: usize) -> Shape {
    maths_and_pieces(program, value, Reach { itself: most, tables: most }, program.steps().len() as Name).0
}

/// How many steps of a program are followed.
#[derive(Debug, Clone, Copy)]
pub struct Reach {
    /// For what is written in the value itself.
    pub itself: usize,
    /// For the value with the tables that are replaced by what they calculate.
    pub tables: usize,
}

/// A part of the maths, and the step of the program that it comes from.
#[derive(Debug, Clone)]
pub struct Piece {
    pub shape: Shape,
    pub step: Id,
    /// What stands for each index of the program in it, when it is not the index itself.
    pub scope: Vec<(Id, Shape)>,
}
/// The same, with every part of it that stands alone, and the index of the program behind each name of a recursion. These
/// names begin at `next`.
pub fn maths_and_pieces(program: &Program, value: Id, most: Reach, next: Name) -> (Shape, Vec<Piece>, BTreeMap<Name, Id>) {
    // Each time, the tables that were met and left are replaced too, so that a long one does not keep the others from being
    // written. A table is replaced everywhere or nowhere, because what is written in two ways is not found equal.
    let (mut found, mut replaced) = (None, BTreeSet::new());
    loop {
        let left = if replaced.is_empty() { most.itself } else { most.tables };
        let mut maths = Maths { program, next, left, replaced: &replaced, met: BTreeSet::new(), open: vec![], around: BTreeMap::new(), across: BTreeMap::new(), pieces: vec![], names: BTreeMap::new() };
        let shape = maths.of(value, &BTreeMap::new());
        let (is_whole, is_too_long, met) = (maths.met.is_empty(), maths.left == 0, maths.met);
        if is_too_long && found.is_some() {
            break;
        }
        found = Some((shape, maths.pieces, maths.names));
        if is_whole || is_too_long {
            break;
        }
        replaced.extend(met);
    }
    found.expect("the first one is always kept")
}

/// What stands for an index, or for the value of a recursion before a step.
type Scope = BTreeMap<Id, Shape>;

struct Maths<'a> {
    program: &'a Program,
    next: Name,
    left: usize,
    /// The tables that are replaced by what they calculate.
    replaced: &'a BTreeSet<Id>,
    /// Those that could be, and are not.
    met: BTreeSet<Id>,
    /// The recursions being written, each with the others whose value before a step is known around it.
    open: Vec<(Id, BTreeSet<Id>)>,
    /// For each of them, what its free indices were where it begins.
    around: BTreeMap<Id, BTreeMap<Id, Shape>>,
    /// The indices at which a recursion reads its value before a step elsewhere than where it stands. It goes from a function
    /// of these indices to the next one.
    across: BTreeMap<Id, BTreeSet<Id>>,
    pieces: Vec<Piece>,
    names: BTreeMap<Name, Id>,
}

fn node(op: Op, args: Vec<Shape>) -> Shape {
    Shape::Node { op, bound: vec![], args: args.into_iter().map(Inside::Shape).collect() }
}
fn named(op: Op, name: Name) -> Shape {
    Shape::Node { op, bound: vec![], args: [Inside::Name(name)].into() }
}

impl Maths<'_> {
    /// A new name, so that what replaces an index never meets another one with the same name.
    fn name(&mut self) -> Name {
        self.next += 1;
        self.next - 1
    }

    fn index(&self, id: Id, scope: &Scope) -> Shape {
        scope.get(&id).cloned().unwrap_or_else(|| named(Op::Index, id.0))
    }

    /// The value as a table of its indices, without saying what is in it.
    fn closed(&self, id: Id, scope: &Scope) -> Shape {
        let places = self.program.known(id).free.iter().map(|&i| self.index(i, scope)).collect();
        node(Op::Table(id.0), places)
    }

    fn all(&mut self, ids: &[Id], scope: &Scope) -> Vec<Shape> {
        ids.iter().map(|&x| self.of(x, scope)).collect()
    }

    fn of(&mut self, id: Id, scope: &Scope) -> Shape {
        let shape = self.written(id, scope);
        // The value of a recursion before a step exists only inside of this recursion.
        let (p, free) = (self.program, &self.program.known(id).free);
        // Another recursion can be inside of the shape, so its name says which one it is.
        let is_inside = |(x, value): (&Id, &Shape)| match (p.step(*x), value) {
            (Step::Before { index, .. }, Shape::Node { args, .. }) => free.contains(index) && matches!(args[0], Inside::Name(name) if shape.names(name)),
            _ => false,
        };
        if !scope.iter().any(is_inside) {
            let scope = scope.iter().filter(|x| free.contains(x.0)).map(|(id, x)| (*id, x.clone())).collect();
            self.pieces.push(Piece { shape: shape.clone(), step: id, scope });
        }
        shape
    }
    fn written(&mut self, id: Id, scope: &Scope) -> Shape {
        let p = self.program;
        if self.left == 0 {
            return self.closed(id, scope);
        }
        self.left -= 1;
        match p.step(id) {
            // A person writes an infinite number or this division, and IEEE 754 makes them equal.
            Step::Number(x) if x.is_infinite() => node(Two::Divide.into(), vec![node(x.signum().into(), vec![]), node(0.0.into(), vec![])]),
            Step::Number(x) => node((*x).into(), vec![]),
            Step::AtMost(_) | Step::Runs => node(Op::Fixed(id.0), vec![]),
            Step::Index { .. } => self.index(id, scope),
            Step::SizeOf { index } => self.of(self.limit(*index), scope),
            Step::One(what, a) => node((*what).into(), self.all(&[*a], scope)),
            Step::Two(what, a, b) => node((*what).into(), self.all(&[*a, *b], scope)),
            Step::If { condition, yes, no } => node(Op::If, self.all(&[*condition, *yes, *no], scope)),
            Step::Before { index, .. } => match scope.get(&id) {
                Some(value) => self.before(id, value, scope),
                None if p.is_along_runs(id) => self.closed(id, scope),
                // The value before the step i is the one after i steps.
                None => {
                    let count = self.index(*index, scope);
                    self.recursion(id, count, scope)
                }
            },
            Step::Last { before } => {
                let Step::Before { index, .. } = p.step(*before) else { unreachable!("only a recursion has a last value") };
                let count = self.of(self.limit(*index), scope);
                self.recursion(*before, count, scope)
            }
            Step::At { table, places } => {
                let places = self.all(places, scope);
                match p.step(*table) {
                    // A table that only reads another one calculates nothing, so it is always replaced. A number that is read as it
                    // is and through such a table is then written the same way.
                    Step::ForAll { value, .. } if !self.replaced.contains(table) && !matches!(p.step(*value), Step::At { .. }) => {
                        self.met.insert(*table);
                        node(Op::Table(table.0), places)
                    }
                    Step::ForAll { value, indices } => {
                        let mut inside = scope.clone();
                        // A recursion along one of these indices is at another step there.
                        inside.retain(|x, _| !matches!(p.step(*x), Step::Before { index, .. } if indices.contains(index)));
                        inside.extend(indices.iter().copied().zip(places));
                        self.of(*value, &inside)
                    }
                    _ => node(Op::Table(table.0), places),
                }
            }
            Step::ForAll { .. } | Step::Given { .. } | Step::Constant { .. } | Step::Replace { .. } | Step::Copy { .. } => {
                unreachable!("a table is read at a place")
            }
        }
    }

    /// The value of a recursion before a step, at the place that the scope says.
    fn before(&mut self, id: Id, value: &Shape, scope: &Scope) -> Shape {
        let moved: Vec<Id> = self.around[&id].iter().filter(|x| self.index(*x.0, scope) != *x.1).map(|x| *x.0).collect();
        let across = self.across.entry(id).or_default();
        across.extend(moved);
        let places: Vec<Id> = across.iter().copied().collect();
        let Shape::Node { op, args, .. } = value else { unreachable!("it is a name") };
        let places = places.into_iter().map(|x| Inside::Shape(self.index(x, scope)));
        Shape::Node { op: *op, bound: vec![], args: args.iter().cloned().chain(places).collect() }
    }

    fn limit(&self, index: Id) -> Id {
        match self.program.step(index) {
            Step::Index { limit } => *limit,
            _ => unreachable!("only an index has a limit"),
        }
    }

    fn recursion(&mut self, before: Id, count: Shape, scope: &Scope) -> Shape {
        let p = self.program;
        let Step::Before { index, start, next: Some(next) } = p.step(before) else { unreachable!("a program that ended has them all") };
        let is_along = |x: &Id| matches!(p.step(*x), Step::Before { index: along, .. } if along == index);
        let known = scope.keys().filter(|x| matches!(p.step(**x), Step::Before { .. }) && !is_along(x)).copied().collect();
        // Two recursions that need each other have no writing one inside the other. A recursion that comes back with more
        // values known around it is not one of them, because it reads these values instead of writing them again.
        let this = (before, known);
        if self.open.contains(&this) {
            let mut at = scope.clone();
            at.insert(*index, count);
            return self.closed(before, &at);
        }
        let (left, pieces) = (self.left, self.pieces.len());
        loop {
            let across = self.across.get(&before).cloned().unwrap_or_default();
            let mut inside = scope.clone();
            let mut bound = vec![self.name(), self.name()];
            self.names.insert(bound[0], *index);
            for x in &across {
                bound.push(self.name());
                self.names.insert(bound[bound.len() - 1], *x);
                inside.insert(*x, named(Op::Index, bound[bound.len() - 1]));
            }
            let first = self.of(*start, &inside);
            inside.retain(|x, _| !is_along(x));
            let around = p.known(before).free.iter().filter(|x| *x != index).map(|x| (*x, self.index(*x, &inside))).collect();
            let around = self.around.insert(before, around);
            inside.insert(*index, named(Op::Index, bound[0]));
            inside.insert(before, named(Op::Before, bound[1]));
            self.open.push(this.clone());
            let next = self.of(*next, &inside);
            self.open.pop();
            around.map(|x| self.around.insert(before, x));
            if self.across.get(&before).is_some_and(|x| *x != across) {
                // Now the indices are known.
                self.left = left;
                self.pieces.truncate(pieces);
                continue;
            }
            let places = across.iter().map(|x| self.index(*x, scope)).collect::<Vec<_>>();
            let limits: Vec<Shape> = across.iter().map(|x| self.of(self.limit(*x), scope)).collect();
            let args = [count, first, next].into_iter().chain(places).chain(limits).map(Inside::Shape).collect();
            return Shape::Node { op: Op::Recursion, bound, args };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel_selection::ir::graph::{Found, Graph};
    use crate::kernel_selection::ir::rules::{Reader, rules};
    use trognon_user_program::{Format, Set, Two, Writing};

    const REAL: Set = Set::Real(Format::Real32);

    fn sum(w: &mut Writing, k: Id, term: Id) -> Id {
        let zero = w.number(0.0);
        let before = w.before(k, zero);
        let next = w.two(Two::Add, before, term);
        w.next(before, next);
        w.last(before)
    }
    fn end(mut w: Writing, value: Id, free: &[Id]) -> Program {
        w.for_all(value, free);
        w.end().unwrap_or_else(|x| panic!("{x:?}"))
    }

    /// Whether the value is found equal to this text, where each word is the step beside it.
    fn is(p: &Program, value: Id, text: &str, words: &[(&str, Id)]) -> bool {
        fn change(shape: &mut Shape, to: &BTreeMap<Name, Name>) {
            if let Shape::Node { op, args, .. } = shape {
                if let Op::Table(name) = op {
                    *name = to[name];
                }
                std::sync::Arc::make_mut(args).iter_mut().for_each(|x| if let Inside::Shape(x) = x { change(x, to) });
            }
        }
        let (mut graph, mut reader) = (Graph::new(), Reader::default());
        let (mut ours, mut theirs, mut tables) = (Found::default(), Found::default(), BTreeMap::new());
        for &(word, id) in words {
            let slot = graph.slot();
            ours.names.insert(id.0, slot);
            theirs.names.insert(reader.name(word), slot);
            tables.insert(reader.name(word), id.0);
        }
        let mut text = reader.shape(text);
        change(&mut text, &tables);
        let a = graph.build(&maths(p, value, 1000), &ours);
        let b = graph.build(&text, &theirs);
        graph.settle();
        graph.grow(&rules(), 4000);
        graph.is_same(&a, &b)
    }

    #[test]
    fn a_table_that_the_program_calculates_is_replaced_by_its_maths() {
        // y(i, j) = the sum over k of 2 a(i, k) b(k, j), where 2 a is a table of its own.
        let mut w = Writing::new();
        let size = w.number(3.0);
        let (a, b) = (w.given(REAL, &[size, size]), w.given(REAL, &[size, size]));
        let [i, j, k, r, c] = [(); 5].map(|_| w.within(size));
        let (two, read) = (w.number(2.0), w.read(a, &[r, c]));
        let twice = w.two(Two::Multiply, two, read);
        let table = w.for_all(twice, &[r, c]);
        let (x, y) = (w.read(table, &[i, k]), w.read(b, &[k, j]));
        let term = w.two(Two::Multiply, x, y);
        let value = sum(&mut w, k, term);
        let p = end(w, value, &[i, j]);
        let words = [("i", i), ("j", j), ("a", a), ("b", b)];
        assert!(is(&p, value, "(* 2 (sum k 3 (* (a i k) (b k j))))", &words));
        assert!(!is(&p, value, "(* 2 (sum k 3 (* (a k i) (b k j))))", &words));
        assert!(!is(&p, value, "(sum k 3 (* (a i k) (b k j)))", &words));
    }

    #[test]
    fn an_index_that_replaces_another_one_does_not_meet_that_of_a_sum() {
        // t(i) = the sum over k of a(i, k), read at the k of another sum: a(k, k) would be wrong.
        let mut w = Writing::new();
        let size = w.number(3.0);
        let a = w.given(REAL, &[size, size]);
        let (i, k) = (w.within(size), w.within(size));
        let read = w.read(a, &[i, k]);
        let row = sum(&mut w, k, read);
        let table = w.for_all(row, &[i]);
        let read = w.read(table, &[k]);
        let value = sum(&mut w, k, read);
        let p = end(w, value, &[]);
        assert!(is(&p, value, "(sum r 3 (sum c 3 (a r c)))", &[("a", a)]));
        assert!(!is(&p, value, "(sum r 3 (sum c 3 (a c c)))", &[("a", a)]));
    }

    /// Tables that each follow from the one before, more than can be followed. The last one is read as it is, and through a table
    /// that only reads it again: both have to stop at the same table to be written the same way.
    #[test]
    fn a_table_that_only_reads_another_one_does_not_change_the_writing() {
        let mut w = Writing::new();
        let size = w.number(3.0);
        let (i, k) = (w.within(size), w.within(size));
        let mut table = w.given(REAL, &[size]);
        for _ in 0..50 {
            let read = w.read(table, &[k]);
            let value = sum(&mut w, k, read);
            let next = w.two(Two::Multiply, value, i);
            table = w.for_all(next, &[i]);
        }
        let value = w.read(table, &[i]);
        let again = w.for_all(value, &[i]);
        let through = w.read(again, &[i]);
        let both = w.two(Two::Less, value, through);
        let p = end(w, both, &[i]);
        for most in [40, 100, 100_000] {
            let Shape::Node { args, .. } = maths(&p, both, most) else { unreachable!("it is a comparison") };
            let (mut graph, mut names) = (Graph::new(), Found::default());
            names.names.insert(i.0, graph.slot());
            // The indices of the sums have other names in each of the two.
            let sides: Vec<_> = args.iter().map(|x| if let Inside::Shape(x) = x { graph.build(x, &names) } else { unreachable!("it compares numbers") }).collect();
            graph.settle();
            assert!(graph.is_same(&sides[0], &sides[1]), "with {most} steps");
        }
    }

    /// The same tables, where the last one is read as it is, and in the calculation of another table.
    #[test]
    fn a_table_that_is_read_at_two_depths_has_one_writing() {
        let mut w = Writing::new();
        let size = w.number(3.0);
        let (i, k) = (w.within(size), w.within(size));
        let mut table = w.given(REAL, &[size]);
        for _ in 0..50 {
            let read = w.read(table, &[k]);
            let value = sum(&mut w, k, read);
            let next = w.two(Two::Multiply, value, i);
            table = w.for_all(next, &[i]);
        }
        let (value, one) = (w.read(table, &[i]), w.number(1.0));
        let more = w.two(Two::Add, value, one);
        let more = w.for_all(more, &[i]);
        let through = w.read(more, &[i]);
        let both = w.two(Two::Less, value, through);
        let p = end(w, both, &[i]);
        for most in [100, 200, 100_000] {
            let Shape::Node { args, .. } = maths(&p, both, most) else { unreachable!("it is a comparison") };
            let [Inside::Shape(direct), Inside::Shape(Shape::Node { op, args: added, .. })] = &args[..] else { unreachable!("it compares numbers") };
            assert_eq!(*op, Two::Add.into(), "the other table is replaced with {most} steps");
            let Inside::Shape(inside) = &added[0] else { unreachable!("it adds numbers") };
            let (mut graph, mut names) = (Graph::new(), Found::default());
            names.names.insert(i.0, graph.slot());
            let sides = [direct, inside].map(|x| graph.build(x, &names));
            graph.settle();
            assert!(graph.is_same(&sides[0], &sides[1]), "with {most} steps");
        }
    }

    #[test]
    fn a_recursion_read_in_the_middle_goes_to_that_step() {
        let mut w = Writing::new();
        let size = w.number(3.0);
        let a = w.given(REAL, &[size]);
        let k = w.within(size);
        let (zero, read) = (w.number(0.0), w.read(a, &[k]));
        let before = w.before(k, zero);
        let next = w.two(Two::Add, before, read);
        w.next(before, next);
        let p = end(w, before, &[k]);
        assert!(is(&p, before, "(sum n k (a n))", &[("k", k), ("a", a)]));
        assert!(!is(&p, before, "(sum n 3 (a n))", &[("k", k), ("a", a)]));
    }

    /// s(v) = the s(u) before the step, for another u, is not s(v) before the step.
    #[test]
    fn a_recursion_that_reads_itself_elsewhere_keeps_the_place() {
        let write = |turns: bool| {
            let mut w = Writing::new();
            let size = w.number(3.0);
            let a = w.given(REAL, &[size, size]);
            let [i, j, k, r, c] = [(); 5].map(|_| w.within(size));
            let start = w.read(a, &[r, c]);
            let before = w.before(k, start);
            let all = w.for_all(before, &[r, c]);
            let next = w.read(all, &if turns { [c, r] } else { [r, c] });
            let two = w.number(2.0);
            let next = w.two(Two::Multiply, two, next);
            w.next(before, next);
            let last = w.last(before);
            let all = w.for_all(last, &[r, c]);
            let value = w.read(all, &[i, j]);
            (end(w, value, &[i, j]), value, [i, j])
        };
        let mut graph = Graph::new();
        let mut names = Found::default();
        let [a, b, again] = [false, true, true].map(|turns| {
            let (p, value, free) = write(turns);
            for x in free {
                names.names.entry(x.0).or_insert_with(|| graph.slot());
            }
            graph.build(&maths(&p, value, 1000), &names)
        });
        graph.settle();
        graph.grow(&rules(), 1000);
        assert!(!graph.is_same(&a, &b), "one of them turns the table at each step");
        assert!(graph.is_same(&b, &again));
    }

    #[test]
    fn two_recursions_that_need_each_other_end() {
        let mut w = Writing::new();
        let size = w.number(3.0);
        let k = w.within(size);
        let (zero, one) = (w.number(0.0), w.number(1.0));
        let (a, b) = (w.before(k, zero), w.before(k, one));
        w.next(a, b);
        w.next(b, a);
        let value = w.last(a);
        let p = end(w, value, &[]);
        assert!(matches!(maths(&p, value, 1000), Shape::Node { op: Op::Recursion, .. }));
    }
}
