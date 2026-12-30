//! Says whether a place is always inside of a table, with what the conditions around it say.

use crate::{Id, One, Program, Range, Size, Step, Two, end};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// A number, and how many times each step is in a sum.
type Sum = (HashMap<Id, f64>, f64);

/// The conditions around some steps, each list as its last condition and the list before it. A step deep inside of others has
/// as many conditions as it is deep, so writing each list whole would take the square of this.
#[derive(Default)]
struct Around {
    /// The list before, how many conditions there are with this one, and this one. The empty list is number 0, and the first
    /// one here is number 1.
    lists: Vec<(usize, usize, (Id, bool))>,
    known: HashMap<(usize, (Id, bool)), usize>,
    /// The list of each step.
    of: Vec<usize>,
}
impl Around {
    fn count(&self, list: usize) -> usize {
        if list == 0 { 0 } else { self.lists[list - 1].1 }
    }
    fn with(&mut self, list: usize, condition: (Id, bool)) -> usize {
        let count = self.count(list) + 1;
        *self.known.entry((list, condition)).or_insert_with(|| {
            self.lists.push((list, count, condition));
            self.lists.len()
        })
    }
    /// The conditions that are in both lists.
    fn both(&mut self, mut a: usize, mut b: usize) -> usize {
        if a == 0 || b == 0 {
            return 0;
        }
        let (mut only_a, mut only_b) = (vec![], HashSet::new());
        while a != b {
            if self.count(a) >= self.count(b) {
                only_a.push(self.lists[a - 1].2);
                a = self.lists[a - 1].0;
            } else {
                only_b.insert(self.lists[b - 1].2);
                b = self.lists[b - 1].0;
            }
        }
        only_a.into_iter().rev().filter(|x| only_b.contains(x)).fold(a, |all, x| self.with(all, x))
    }
    /// The ranks in `lists` of the conditions around this step, the nearest one first.
    fn all(&self, id: Id) -> impl Iterator<Item = usize> {
        std::iter::successors(self.of[id.at()].checked_sub(1), |x| self.lists[*x].0.checked_sub(1))
    }
}

impl Program {
    /// Whether two numbers are written the same way.
    pub fn is_same(&self, a: Id, b: Id) -> bool {
        let limit = |index: &Id| match self.step(*index) {
            Step::Index { limit } => *limit,
            _ => unreachable!("only indices have a size"),
        };
        // Steps that serve several times are compared once.
        let (mut seen, mut left) = (HashSet::new(), vec![(a, b)]);
        while let Some((a, b)) = left.pop() {
            if a == b || !seen.insert((a, b)) {
                continue;
            }
            match (self.step(a), self.step(b)) {
                (Step::Number(x), Step::Number(y)) if x == y => {}
                (Step::SizeOf { index }, _) => left.push((limit(index), b)),
                (_, Step::SizeOf { index }) => left.push((a, limit(index))),
                (Step::One(f, x), Step::One(g, y)) if f == g => left.push((*x, *y)),
                (Step::Two(f, x, y), Step::Two(g, z, w)) if f == g => left.extend([(*x, *z), (*y, *w)]),
                _ => return false,
            }
        }
        true
    }

    /// For each step, the first one that is written the same way, as [`Program::is_same`] says it.
    fn same(&self) -> Vec<Id> {
        #[derive(PartialEq, Eq, Hash)]
        enum Written {
            Number(u64),
            One(One, Id),
            Two(Two, Id, Id),
        }
        let (mut all, mut known) = (Vec::<Id>::with_capacity(self.steps().len()), HashMap::new());
        for id in self.ids() {
            let of = |x: &Id| all[x.at()];
            let written = match self.step(id) {
                // 0 and -0 are the same number.
                Step::Number(x) => Written::Number((x + 0.0).to_bits()),
                Step::One(what, a) => Written::One(*what, of(a)),
                Step::Two(what, a, b) => Written::Two(*what, of(a), of(b)),
                Step::SizeOf { index } => {
                    let Step::Index { limit } = self.step(*index) else { unreachable!("only indices have a size") };
                    all.push(of(limit));
                    continue;
                }
                _ => {
                    all.push(id);
                    continue;
                }
            };
            all.push(*known.entry(written).or_insert(id));
        }
        all
    }

    /// For each step, whether calculating it reads outside of no table for sure: only a step that reads has places to look at.
    pub fn is_always_inside(&self) -> Vec<bool> {
        self.is_inside_when().into_iter().map(|x| x.is_some()).collect()
    }
    /// The conditions of the program that each step needs around it to read outside of no table. Whoever calculates it where one
    /// of them is not as said has to look at its places. None when even they are not enough.
    pub fn is_inside_when(&self) -> Vec<Option<Vec<(Id, bool)>>> {
        let (around, same) = (self.conditions(), self.same());
        let said: Vec<Vec<(Id, Range)>> = around.lists.iter().map(|x| self.facts(x.2.0, x.2.1).into_iter().map(|(id, range)| (same[id.at()], range)).collect()).collect();
        let is_sure = |id: Id| match self.step(id) {
            Step::At { table, places } if !self.is_along_runs(*table) => {
                let is_so = |facts: &[(Id, Range)]| places.iter().zip(&self.known(*table).sizes).all(|(&place, size)| matches!(size, Size::Of(size) if self.is_inside(place, *size, facts)));
                if is_so(&[]) {
                    return Some(vec![]);
                }
                // A result has no index, so a condition that goes with an index is never left out.
                if self.known(id).free.is_empty() {
                    return None;
                }
                // Only what is said of a part of the places or of the sizes can help. The nearest conditions come first, and mostly
                // the first one is enough.
                let sizes = self.known(*table).sizes.iter().filter_map(|x| if let Size::Of(x) = x { Some(*x) } else { None });
                let parts: BTreeSet<Id> = self.parts(places.iter().copied().chain(sizes)).into_iter().map(|x| same[x.at()]).collect();
                let (mut needed, mut facts) = (vec![], BTreeMap::new());
                for k in around.all(id) {
                    let mut is_needed = false;
                    for (x, range) in said[k].iter().filter(|x| parts.contains(&x.0)) {
                        let there = facts.entry(*x).or_insert(Range::ALL);
                        let new = Range::new(there.low.max(range.low), there.high.min(range.high));
                        // One that says no more than the nearer ones is not needed.
                        if new != *there {
                            *there = new;
                            is_needed = true;
                        }
                    }
                    if !is_needed {
                        continue;
                    }
                    needed.push(around.lists[k].2);
                    // Looked at each time that there are twice as many.
                    if needed.len().is_power_of_two() && is_so(&facts.iter().map(|x| (*x.0, *x.1)).collect::<Vec<_>>()) {
                        return Some(needed);
                    }
                }
                is_so(&facts.into_iter().collect::<Vec<_>>()).then_some(needed)
            }
            _ => Some(vec![]),
        };
        self.ids().map(is_sure).collect()
    }

    /// Every step that says something of the range of these ones.
    fn parts(&self, of: impl Iterator<Item = Id>) -> BTreeSet<Id> {
        let (mut all, mut left) = (BTreeSet::new(), of.collect::<Vec<Id>>());
        while let Some(x) = left.pop() {
            if all.insert(x) {
                match self.step(x) {
                    Step::One(..) | Step::Two(..) | Step::Index { .. } | Step::SizeOf { .. } => left.extend(self.step(x).uses()),
                    Step::If { yes, no, .. } => left.extend([*yes, *no]),
                    _ => {}
                }
            }
        }
        all
    }

    /// Whether this place is inside of a table of this size, for every run where these steps are in these ranges.
    pub fn is_inside(&self, place: Id, size: Id, facts: &[(Id, Range)]) -> bool {
        // When the limit changes with an index, the place can come from another value of this index than the size.
        if matches!(self.step(place), Step::Index { limit } if self.known(*limit).free.is_empty() && self.is_same(*limit, size)) {
            return true;
        }
        let mut known = HashMap::new();
        let range = self.range_where(place, facts, &mut known);
        range.low >= 0.0 && (range.high < self.known(size).range.low || self.is_below(place, size, facts))
    }

    /// The range of a step when these other steps are in these ranges.
    pub fn range_where(&self, id: Id, facts: &[(Id, Range)], known: &mut HashMap<Id, Range>) -> Range {
        // A step comes after those that it is calculated from, so in this order each one finds them known.
        let (mut all, mut left) = (BTreeSet::new(), vec![id]);
        while let Some(x) = left.pop() {
            if !known.contains_key(&x) && all.insert(x) {
                match self.step(x) {
                    Step::One(_, a) => left.push(*a),
                    Step::Two(_, a, b) => left.extend([*a, *b]),
                    Step::If { yes, no, .. } => left.extend([*yes, *no]),
                    _ => {}
                }
            }
        }
        for id in all {
            let mut of = |x: Id| end::Value::of(self.known(x).kind, known[&x]);
            let found = match self.step(id) {
                Step::One(what, a) => end::one_of(self.steps(), *what, *a, &mut of).range,
                Step::Two(what, a, b) => end::two_of(self.steps(), *what, (*a, *b), &mut of).range,
                Step::If { yes, no, .. } => of(*yes).range.with(of(*no).range),
                _ => Range::ALL,
            };
            let both = |a: Range, b: Range| Range::new(a.low.max(b.low), a.high.min(b.high));
            let mine = facts.iter().filter(|x| self.is_same(x.0, id)).map(|x| x.1);
            known.insert(id, mine.fold(both(found, self.known(id).range), both));
        }
        known[&id]
    }

    /// Whether the place is smaller than the size because the same sizes are on both sides.
    fn is_below(&self, place: Id, size: Id, facts: &[(Id, Range)]) -> bool {
        let mut left = (HashMap::new(), 0.0);
        self.add(place, 1.0, &mut left);
        // An index is at most its limit less 1.
        let indices: Vec<(Id, Id)> = left.0.iter().filter(|x| *x.1 > 0.0).filter_map(|(&id, _)| match self.step(id) {
            Step::Index { limit } if self.known(*limit).free.is_empty() => Some((id, *limit)),
            _ => None,
        }).collect();
        for (id, limit) in indices {
            let times = left.0.remove(&id).expect("it was just there");
            self.add(limit, times, &mut left);
            left.1 -= times;
        }
        self.add(size, -1.0, &mut left);
        let mut known = HashMap::new();
        let most = left.0.into_iter().filter(|x| x.1 != 0.0).map(|(id, times)| {
            let range = self.range_where(id, facts, &mut known);
            (range.low * times).max(range.high * times)
        });
        // A number that is not known on both sides leaves nothing to say.
        most.fold(left.1, |all, x| all + x) < 0.0
    }
    /// Adds a place or a size to a sum, by what it is made of.
    fn add(&self, id: Id, times: f64, to: &mut Sum) {
        let number = |x: &Id| if let Step::Number(x) = self.step(*x) { Some(*x) } else { None };
        // The last step first: everything that needs a step comes after it, so all its times are known when its turn comes.
        let mut left = BTreeMap::from([(id, times)]);
        // Numbers that are only added, and never negative, are at most what they make. This is a size, or a place that is
        // compared with it, and a table that is there has fewer numbers than hardware rounds.
        let mut under = BTreeSet::from([id]);
        while let Some((id, times)) = left.pop_last() {
            if let Step::Two(Two::Add, a, b) = self.step(id)
                && under.contains(&id)
                && [a, b].iter().all(|x| self.known(**x).range.low >= 0.0)
            {
                under.extend([*a, *b]);
            }
            let mut more = |x: Id, times: f64| *left.entry(x).or_insert(0.0) += times;
            // Hardware rounds a larger number, so what it is made of does not say what it is.
            let is_exact = self.known(id).range.is_exact() || matches!(self.step(id), Step::Two(Two::Add, a, _) if under.contains(&id) && under.contains(a));
            match self.step(id) {
                Step::Two(..) if !is_exact => self.keep(id, times, to),
                Step::Number(x) => to.1 += times * x,
                Step::Two(Two::Add, a, b) => [a, b].into_iter().for_each(|x| more(*x, times)),
                Step::Two(Two::Subtract, a, b) => {
                    more(*a, times);
                    more(*b, -times);
                }
                Step::Two(Two::Multiply, a, b) if number(a).is_some() || number(b).is_some() => {
                    let (by, x) = number(a).map_or_else(|| (number(b).expect("one of them is"), a), |by| (by, b));
                    more(*x, times * by);
                }
                Step::SizeOf { index } if let Step::Index { limit } = self.step(*index) => more(*limit, times),
                _ => self.keep(id, times, to),
            }
        }
    }
    fn keep(&self, id: Id, times: f64, to: &mut Sum) {
        let there = to.0.keys().copied().find(|x| self.is_same(*x, id)).unwrap_or(id);
        *to.0.entry(there).or_insert(0.0) += times;
    }

    /// What is known of the numbers of a comparison, when it is true or when it is not.
    fn facts(&self, condition: Id, is: bool) -> Vec<(Id, Range)> {
        let Step::Two(Two::Less, a, b) = self.step(condition) else { return vec![] };
        let is_whole = |x: &Id| self.known(*x).kind == crate::Kind::Whole;
        if !is_whole(a) || !is_whole(b) {
            return vec![];
        }
        let (x, y) = (self.known(*a).range, self.known(*b).range);
        if is {
            vec![(*a, Range::new(f64::NEG_INFINITY, y.high - 1.0)), (*b, Range::new(x.low + 1.0, f64::INFINITY))]
        } else if x == Range::ALL || y == Range::ALL {
            // One of them can be 0 / 0, which is neither below the other nor above it.
            vec![]
        } else {
            vec![(*a, Range::new(y.low, f64::INFINITY)), (*b, Range::new(f64::NEG_INFINITY, x.high))]
        }
    }

    /// The conditions that hold each time a step is calculated, whoever needs it. What a table or a recursion calculates has
    /// other values of the indices, so nothing around it is known inside.
    fn conditions(&self) -> Around {
        let mut around = Around::default();
        // None while nobody that needs it was seen.
        let mut all: Vec<Option<usize>> = vec![None; self.steps().len()];
        let add = |around: &mut Around, all: &mut Vec<Option<usize>>, to: Id, new: usize| {
            all[to.at()] = Some(all[to.at()].map_or(new, |old| around.both(old, new)));
        };
        // A step comes after those that it needs, but for the next value of a recursion.
        for id in self.ids() {
            if let Step::Before { next: Some(next), .. } = self.step(id) {
                all[next.at()] = Some(0);
            }
        }
        for id in self.ids().collect::<Vec<_>>().into_iter().rev() {
            let mine = *all[id.at()].get_or_insert_default();
            match self.step(id) {
                Step::If { condition, yes, no } => {
                    add(&mut around, &mut all, *condition, mine);
                    let is_plain = self.is_plain(*condition);
                    for (side, is) in [(yes, true), (no, false)] {
                        // One that says nothing of a number helps nobody.
                        let new = if is_plain && !self.facts(*condition, is).is_empty() { around.with(mine, (*condition, is)) } else { mine };
                        add(&mut around, &mut all, *side, new);
                    }
                }
                Step::One(..) | Step::Two(..) => self.step(id).uses().into_iter().for_each(|x| add(&mut around, &mut all, x, mine)),
                Step::At { table, places } => {
                    add(&mut around, &mut all, *table, 0);
                    places.iter().for_each(|x| add(&mut around, &mut all, *x, mine));
                }
                x => x.uses().into_iter().for_each(|x| add(&mut around, &mut all, x, 0)),
            }
        }
        around.of = all.into_iter().map(Option::unwrap_or_default).collect();
        around
    }
    /// Whether indices and sizes are enough to calculate it, so that it can be known wherever it is needed.
    fn is_plain(&self, id: Id) -> bool {
        let (mut seen, mut left) = (HashSet::new(), vec![id]);
        while let Some(x) = left.pop() {
            if !seen.insert(x) {
                continue;
            }
            match self.step(x) {
                Step::Number(_) | Step::AtMost(_) | Step::Index { .. } | Step::SizeOf { .. } => {}
                Step::One(One::Floor, _) | Step::Two(..) => left.extend(self.step(x).uses()),
                _ => return false,
            }
        }
        true
    }
}
