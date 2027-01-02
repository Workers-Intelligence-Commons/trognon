//! Writes a plan from another one that differs by the origin of a few values.
//!
//! A search tries many plans, and two of them nearly have the same parts. Only the pieces that depend on what changed are written
//! here, so a try costs as much in a large program as in a small one.

use crate::kernel_selection::basic_operations::parts::{Item, Made, Origins, Parts, Piece, Written};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use trognon_user_program::{Id, Program};

/// Every piece of a plan, and what depends on each one.
pub struct Pieces {
    /// The pieces by what was asked for, with their rank: each one comes after those that it needs.
    all: HashMap<Made, (usize, Arc<Piece>)>,
    /// The tables, whether they can have faults, and the piece that makes each one.
    made: HashMap<Made, (bool, Made)>,
    /// How many times each piece is needed.
    count: HashMap<Made, i64>,
    /// The pieces that need each one.
    readers: HashMap<Made, Vec<Made>>,
    /// The pieces that depend on the origin of each value.
    by_value: HashMap<Id, Vec<Made>>,
    /// The tables that a piece looked for before it was written. What it is depends on the order of the plan.
    looked_for: HashSet<Made>,
}

/// A part of a plan, and the tables that it makes.
pub struct Changed {
    pub item: Option<Item>,
    pub makes: Vec<Made>,
}
impl Changed {
    fn new(piece: &Piece) -> Changed {
        Changed { item: piece.item.clone(), makes: piece.makes.iter().map(|x| x.0.clone()).collect() }
    }
}

/// The parts that leave a plan, and those that come.
pub struct Change {
    pub gone: Vec<Changed>,
    pub new: Vec<Changed>,
}

enum Found<'a> {
    Change(Change),
    /// These pieces read a table that can now have faults, or that can no longer have some, so they change too.
    More(Vec<&'a Made>),
}

impl Pieces {
    pub fn new(wanted: &[Made], parts: Parts) -> Pieces {
        let taken = parts.taken;
        let made: HashMap<Made, (bool, Made)> = taken.iter().flat_map(|(key, piece)| piece.makes.iter().map(move |x| (x.0.clone(), (x.1, key.clone())))).collect();
        let mut pieces = Pieces { all: HashMap::new(), made, count: HashMap::new(), readers: HashMap::new(), by_value: HashMap::new(), looked_for: HashSet::new() };
        for made in wanted {
            *pieces.count.entry(pieces.made[made].1.clone()).or_default() += 1;
        }
        for (rank, (key, piece)) in taken.into_iter().enumerate() {
            for (need, _) in &piece.needs {
                let from = &pieces.made[need].1;
                *pieces.count.entry(from.clone()).or_default() += 1;
                pieces.readers.entry(from.clone()).or_default().push(key.clone());
            }
            piece.asked.iter().for_each(|x| pieces.by_value.entry(*x).or_default().push(key.clone()));
            pieces.looked_for.extend(piece.seen.iter().map(|x| x.0.clone()));
            pieces.all.insert(key, (rank, piece));
        }
        pieces
    }
    pub fn all(&self) -> impl Iterator<Item = Changed> {
        self.all.values().map(|x| Changed::new(&x.1))
    }

    /// What changes when these values come from `origins`, and all the others from where they came. None when only the whole plan
    /// says it, or when nothing can be written.
    pub fn changed(&self, program: &Program, values: &[Id], origins: Origins, written: &mut Written) -> Option<Change> {
        let mut first: HashSet<&Made> = values.iter().filter_map(|x| self.by_value.get(x)).flatten().collect();
        loop {
            match self.without(program, &first, origins, written)? {
                Found::Change(change) => return Some(change),
                // Each time there is at least one more, so this ends.
                Found::More(more) => first.extend(more),
            }
        }
    }

    /// The same, when these pieces are the first ones to be written again.
    fn without(&self, program: &Program, first: &HashSet<&Made>, origins: Origins, written: &mut Written) -> Option<Found<'_>> {
        let is_alone = |x: &Piece| x.seen.is_empty() && x.makes.iter().all(|x| !self.looked_for.contains(&x.0));
        // Those that read come first, because they say whether the others are still needed.
        let mut left: Vec<(&Made, &(usize, Arc<Piece>))> = first.iter().filter_map(|x| self.all.get_key_value(*x)).collect();
        left.sort_by_key(|x| std::cmp::Reverse(x.1.0));
        if left.iter().any(|x| !is_alone(&x.1.1)) {
            return None;
        }
        let there = |made: &Made| self.made.get(made).filter(|x| !first.contains(&x.1)).map(|x| x.0);
        let mut parts = Parts::empty(program, origins, written, Some(&there));
        // How many times each piece is needed now, and which new piece makes each table.
        let mut count: HashMap<Made, i64> = HashMap::new();
        let mut makers: HashMap<Made, Made> = HashMap::new();
        let maker = |makers: &HashMap<Made, Made>, made: &Made| makers.get(made).unwrap_or_else(|| &self.made[made].1).clone();
        let add = |count: &mut HashMap<Made, i64>, key: Made, more: i64| {
            let before = self.count.get(&key).copied().unwrap_or(0);
            let now = count.entry(key).or_insert(before);
            *now += more;
            *now
        };
        for (need, _) in left.iter().flat_map(|x| &x.1.1.needs) {
            add(&mut count, self.made[need].1.clone(), -1);
        }
        let (mut done, mut more) = (0, vec![]);
        for (key, _) in &left {
            if add(&mut count, (*key).clone(), 0) > 0 && parts.known(key).is_none() {
                parts.need(key, 0).ok()?;
            }
            for (key, piece) in &parts.taken[done..] {
                if !is_alone(piece) {
                    return None;
                }
                if piece.makes.iter().any(|x| self.made.get(&x.0).is_some_and(|y| y.0 != x.1)) {
                    more.extend(self.readers.get(key).into_iter().flatten().filter(|x| !first.contains(x)));
                }
                makers.extend(piece.makes.iter().map(|x| (x.0.clone(), key.clone())));
                for (need, _) in &piece.needs {
                    add(&mut count, maker(&makers, need), 1);
                }
            }
            done = parts.taken.len();
        }
        if !more.is_empty() {
            return Some(Found::More(more));
        }
        // What nobody needs any more leaves, with what only it needed.
        let mut new: HashMap<Made, Arc<Piece>> = std::mem::take(&mut parts.taken).into_iter().collect();
        let mut gone: HashMap<&Made, &Arc<Piece>> = left.iter().map(|x| (x.0, &x.1.1)).collect();
        let mut waiting: Vec<Made> = count.iter().filter(|x| *x.1 <= 0).map(|x| x.0.clone()).chain(new.keys().cloned()).collect();
        while let Some(key) = waiting.pop() {
            if add(&mut count, key.clone(), 0) > 0 {
                continue;
            }
            let piece = match new.remove(&key) {
                Some(piece) => piece,
                None => match self.all.get_key_value(&key) {
                    Some((key, (_, piece))) if !gone.contains_key(key) => {
                        if !is_alone(piece) {
                            return None;
                        }
                        gone.insert(key, piece);
                        piece.clone()
                    }
                    _ => continue,
                },
            };
            for (need, _) in &piece.needs {
                let key = maker(&makers, need);
                add(&mut count, key.clone(), -1);
                waiting.push(key);
            }
        }
        Some(Found::Change(Change { gone: gone.into_values().map(|x| Changed::new(x)).collect(), new: new.values().map(|x| Changed::new(x)).collect() }))
    }
}
