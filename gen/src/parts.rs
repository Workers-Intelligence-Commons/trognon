//! Cuts a program in parts, each one a kernel alone or a few joined, and finds the fastest
//! whole from the time of each part (ADR 0038).

use crate::{
    join::join,
    program::{Passage, Program},
    schedule::{Change, Schedule, Step},
    text::Expression,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// Some operations of a program, done by one schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// By their number in the program, from the smallest.
    pub operations: Vec<usize>,
    pub schedule: Schedule,
}

/// Which operations have to come after each one, because they touch the same value and one of
/// them changes it.
struct Order(Vec<Vec<usize>>);

impl Order {
    fn of(program: &Program) -> Order {
        let mut users: Vec<Vec<(usize, bool)>> = vec![vec![]; program.values.len()];
        for (o, operation) in program.operations.iter().enumerate() {
            let writes = operation.writes();
            for value in BTreeSet::from_iter(operation.touches()) {
                users[value].push((o, writes.contains(&value)));
            }
        }
        let mut after = vec![BTreeSet::new(); program.operations.len()];
        for users in users {
            for (i, (first, writes)) in users.iter().enumerate() {
                let later = users[i + 1..].iter().filter(|u| *writes || u.1);
                after[*first].extend(later.map(|u| u.0));
            }
        }
        Order(after.into_iter().map(|a| a.into_iter().collect()).collect())
    }

    /// Whether an operation outside has to run after one of these and before another one.
    fn is_cut(&self, operations: &[usize]) -> bool {
        let last = *operations.last().unwrap();
        let mut seen = BTreeSet::new();
        let mut next: Vec<usize> = operations.to_vec();
        while let Some(o) = next.pop() {
            for after in self.0[o].iter().filter(|a| **a <= last) {
                if operations.contains(after) {
                    if !operations.contains(&o) {
                        return true;
                    }
                } else if seen.insert(*after) {
                    next.push(*after);
                }
            }
        }
        false
    }

    /// Puts each part after those it needs. Gives those that need each other when some do.
    fn sort(&self, parts: &[Part], chosen: &[usize]) -> Result<Vec<usize>, Vec<usize>> {
        let mut home = BTreeMap::new();
        for part in chosen {
            home.extend(parts[*part].operations.iter().map(|o| (*o, *part)));
        }
        let mut before: BTreeMap<usize, BTreeSet<usize>> =
            chosen.iter().map(|p| (*p, BTreeSet::new())).collect();
        for (o, after) in self.0.iter().enumerate() {
            for a in after.iter().filter(|a| home[*a] != home[&o]) {
                before.get_mut(&home[a]).unwrap().insert(home[&o]);
            }
        }
        let mut sorted = vec![];
        while !before.is_empty() {
            // The one that holds the earliest operation, so that the order is always the same.
            let ready = before.iter().filter(|(_, b)| b.is_empty()).map(|(p, _)| *p);
            let Some(next) = ready.min_by_key(|p| parts[*p].operations[0]) else {
                return Err(before.into_keys().collect());
            };
            before.remove(&next);
            before.values_mut().for_each(|b| {
                b.remove(&next);
            });
            sorted.push(next);
        }
        Ok(sorted)
    }
}

/// Every part of the program, from the ways to do each operation.
pub fn parts(program: &Program, works: &[Vec<Schedule>]) -> Vec<Part> {
    let (order, passages) = (Order::of(program), program.passages());
    let inside = |set: &[usize]| -> Vec<Passage> {
        passages
            .iter()
            .filter(|p| set.contains(&p.from) && set.contains(&p.to))
            .copied()
            .collect()
    };
    let mut found = vec![];
    // The sets of operations of one size, each with the works to try, and whether the smaller
    // set it comes from could be joined.
    type Choices = BTreeSet<Vec<usize>>;
    let alone = |o: usize| {
        (
            vec![o],
            ((0..works[o].len()).map(|w| vec![w]).collect(), true),
        )
    };
    let mut sets: BTreeMap<Vec<usize>, (Choices, bool)> = (0..works.len()).map(alone).collect();
    while !sets.is_empty() {
        let mut larger: BTreeMap<Vec<usize>, (Choices, bool)> = BTreeMap::new();
        for (set, (choices, from_joined)) in sets {
            let joined = inside(&set);
            let mut good = Choices::new();
            for choice in choices.iter().filter(|_| !order.is_cut(&set)) {
                let chosen: Vec<_> = set
                    .iter()
                    .zip(choice)
                    .map(|(o, w)| (*o, &works[*o][*w]))
                    .collect();
                if let Some(schedule) = join(program, &chosen, &joined) {
                    found.push(Part {
                        operations: set.clone(),
                        schedule,
                    });
                    good.insert(choice.clone());
                }
            }
            // Two operations that cannot be joined sometimes can with a third one around them.
            let joins = !good.is_empty();
            if !joins && !from_joined {
                continue;
            }
            let kept = if joins { &good } else { &choices };
            for passage in &passages {
                let new = match (set.contains(&passage.from), set.contains(&passage.to)) {
                    (true, false) => passage.to,
                    (false, true) => passage.from,
                    _ => continue,
                };
                let at = set.partition_point(|o| *o < new);
                let mut wider = set.clone();
                wider.insert(at, new);
                let entry = larger.entry(wider).or_default();
                entry.1 |= joins;
                for choice in kept {
                    entry.0.extend((0..works[new].len()).map(|w| {
                        let mut choice = choice.clone();
                        choice.insert(at, w);
                        choice
                    }));
                }
            }
        }
        sets = larger;
    }
    found
}

/// The parts that calculate the whole program in the least time, in the order they run, with
/// the sum of their times. Nothing when an operation is in no part that has a time.
pub fn fastest(
    program: &Program,
    parts: &[Part],
    times: &[Option<Duration>],
) -> Option<(Vec<usize>, Duration)> {
    let order = Order::of(program);
    let mut refused = BTreeSet::new();
    loop {
        // For the same operations, only the fastest part can be in the fastest whole.
        let mut best: BTreeMap<&[usize], (Duration, usize)> = BTreeMap::new();
        for (p, part) in parts
            .iter()
            .enumerate()
            .filter(|(p, _)| !refused.contains(p))
        {
            if let Some(time) = times[p] {
                let kept = best.entry(&part.operations).or_insert((time, p));
                *kept = (*kept).min((time, p));
            }
        }
        let (mut chosen, mut sum) = (vec![], Duration::ZERO);
        for group in groups(program) {
            let mut known = BTreeMap::new();
            let (time, some) = cover(&group, &best, &mut known)?;
            chosen.extend(some);
            sum += time;
        }
        match order.sort(parts, &chosen) {
            Ok(sorted) => return Some((sorted, sum)),
            // Two parts that need each other cannot both run, so one of them is given up. Parts
            // of one operation always have an order.
            Err(stuck) => {
                let joined = stuck.into_iter().filter(|p| parts[*p].operations.len() > 1);
                refused.insert(joined.max_by_key(|p| times[*p])?);
            }
        }
    }
}

/// The operations that a value links to one another. Nothing joins two of these groups, so
/// each has its fastest parts whatever the others do.
fn groups(program: &Program) -> Vec<Vec<usize>> {
    let mut home: Vec<usize> = (0..program.operations.len()).collect();
    for passage in program.passages() {
        let (from, to) = (home[passage.from], home[passage.to]);
        home.iter_mut()
            .filter(|h| **h == to)
            .for_each(|h| *h = from);
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (o, home) in home.into_iter().enumerate() {
        groups.entry(home).or_default().push(o);
    }
    groups.into_values().collect()
}

type Cover = Option<(Duration, Vec<usize>)>;

/// The fastest parts that hold each of these operations once.
fn cover(
    left: &[usize],
    best: &BTreeMap<&[usize], (Duration, usize)>,
    known: &mut BTreeMap<Vec<usize>, Cover>,
) -> Cover {
    let Some(first) = left.first() else {
        return Some((Duration::ZERO, vec![]));
    };
    if let Some(cover) = known.get(left) {
        return cover.clone();
    }
    let mut found: Cover = None;
    for (operations, (time, part)) in best.iter().filter(|(o, _)| o.contains(first)) {
        if !operations.iter().all(|o| left.contains(o)) {
            continue;
        }
        let rest: Vec<usize> = left
            .iter()
            .filter(|o| !operations.contains(o))
            .copied()
            .collect();
        if let Some((others, mut parts)) = cover(&rest, best, known) {
            parts.push(*part);
            if found
                .as_ref()
                .is_none_or(|f| time.saturating_add(others) < f.0)
            {
                found = Some((time.saturating_add(others), parts));
            }
        }
    }
    known.insert(left.to_vec(), found.clone());
    found
}

impl Schedule {
    /// The same schedule with names that depend only on its shape, so that two layers of a
    /// model give the same text. Also gives the former names of its values, in their order.
    pub fn plain(&self) -> (Schedule, Vec<String>) {
        fn indexes<'a>(steps: &'a [Step], found: &mut Vec<&'a str>) {
            for step in steps {
                if let Step::Each { index, steps, .. } = step {
                    if !found.contains(&index.as_str()) {
                        found.push(index);
                    }
                    indexes(steps, found);
                }
            }
        }
        let schedule = self.alone();
        let mut found: Vec<&str> = schedule.groups.iter().map(|g| g.0.as_str()).collect();
        indexes(&schedule.steps, &mut found);
        let kernel = |name: &str| {
            let at = schedule
                .kernels
                .iter()
                .position(|k| k.name == name)
                .unwrap();
            format!("{}_{at}", schedule.kernels[at].source)
        };
        let value = |name: &str| {
            format!(
                "value_{}",
                schedule.values.iter().position(|v| v.name == name).unwrap()
            )
        };
        let index = |name: &str| {
            let at = found.iter().position(|i| *i == name)?;
            Some(Expression::Name(format!("index_{at}")))
        };
        let change = Change {
            kernel: &kernel,
            value: &value,
            name: &index,
            size: &|n: &u32| Some(*n),
        };
        let plain = change
            .schedule(&schedule)
            .expect("each size is a number already");
        (
            plain,
            schedule.values.iter().map(|v| v.name.clone()).collect(),
        )
    }
}
