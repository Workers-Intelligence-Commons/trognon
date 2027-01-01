//! Where to cut the code of a value that needs thousands of steps, because a driver can take very long to compile it whole
//! (ADR 0064).

use std::collections::{HashMap, HashSet};
use trognon_user_program::{Id, Program, Step};

/// The numbers that a step is calculated from, when it only calculates on numbers.
fn needs(p: &Program, id: Id) -> Vec<Id> {
    match *p.step(id) {
        Step::One(_, a) => vec![a],
        Step::Two(_, a, b) => vec![a, b],
        Step::If { condition, yes, no } => vec![condition, yes, no],
        _ => vec![],
    }
}

/// The values that need a table of their own so that no code calculates many more than `most` steps in a row.
pub fn cuts(p: &Program, most: usize) -> HashSet<Id> {
    let mut cuts = HashSet::new();
    // How many steps each value needs since the last cuts. A step that serves twice can count twice.
    let mut lengths: HashMap<Id, usize> = HashMap::new();
    for id in p.ids() {
        let all = needs(p, id);
        if all.is_empty() {
            continue;
        }
        let mut length = all.iter().filter(|x| !cuts.contains(*x)).filter_map(|x| lengths.get(x)).fold(1, |sum: usize, x| sum.saturating_add(*x));
        if length >= most {
            length = distinct(p, id, &cuts, most);
        }
        if length >= most {
            cuts.insert(id);
        }
        lengths.insert(id, length);
    }
    cuts
}

/// The cuts just under a value: those that it needs without going through another one.
pub(crate) fn below(p: &Program, id: Id, cuts: &HashSet<Id>) -> Vec<Id> {
    let (mut seen, mut left, mut found) = (HashSet::from([id]), vec![id], vec![]);
    while let Some(x) = left.pop() {
        for need in needs(p, x) {
            if !seen.insert(need) {
                continue;
            }
            if cuts.contains(&need) { found.push(need) } else { left.push(need) }
        }
    }
    found
}

/// How many steps this value needs since the last cuts, where each one counts once. It stops at `most`.
fn distinct(p: &Program, id: Id, cuts: &HashSet<Id>, most: usize) -> usize {
    let (mut seen, mut left) = (HashSet::from([id]), vec![id]);
    while let Some(x) = left.pop().filter(|_| seen.len() < most) {
        left.extend(needs(p, x).into_iter().filter(|&x| !cuts.contains(&x) && !needs(p, x).is_empty() && seen.insert(x)));
    }
    seen.len()
}
