//! Reads what a kernel needs on hardware whose threads work in groups: each kind of graphics card that Trognon knows.
//!
//! - `(groups across down)`: how many groups there are, in one to three directions. Each group is a piece of the work.
//! - `(threads 64)`: how many threads each group has.
//! - `(threads_as_one 32)`: how many threads the hardware has to run as one, when the code needs it.
//! - `(shared_bytes 1024)`: the memory that the threads of a group share, when there is some. Only the settings can change it.

use crate::kernel_selection::kernel_descriptions::{Description, Values, sizes::{check, size}};
use crate::kernel_selection::requests::KernelWork;
use crate::kernel_selection::trees::{Node, Refused, Tree};

/// What a kernel needs so that it can be prepared.
pub struct Group {
    pub threads: u32,
    pub as_one: Option<u32>,
    pub shared_bytes: u64,
}

fn need<'a>(needs: &'a [Tree], word: &str) -> Option<&'a [Tree]> {
    needs.iter().filter_map(Tree::call).find(|x| x.0 == word).map(|x| x.1)
}
fn threads(given: &[Tree]) -> Option<u32> {
    let [Tree { node: Node::Number(x), .. }] = given else { return None };
    (*x >= 1.0 && x.fract() == 0.0 && *x <= u32::MAX as f64).then_some(*x as u32)
}

/// Refuses a description whose needs this hardware does not understand.
pub fn check_needs(of: &Description) -> Result<(), Refused> {
    let is_setting = |x: &str| of.settings.contains_key(x);
    let is_number = |x: &str| is_setting(x) || of.sizes.iter().any(|y| y == x);
    for (k, x) in of.needs.iter().enumerate() {
        let Some((word, given)) = x.call() else { return x.refuse("a need is in parentheses") };
        if need(&of.needs[..k], word).is_some() {
            return x.refuse(format!("{word} is said twice"));
        }
        match (word, given) {
            ("groups", [_] | [_, _] | [_, _, _]) => given.iter().try_for_each(|x| check(x, &is_number))?,
            ("groups", _) => return x.refuse("groups takes how many there are in one to three directions"),
            ("threads" | "threads_as_one", _) if threads(given).is_some() => {}
            ("threads" | "threads_as_one", _) => return x.refuse(format!("{word} takes a whole number from 1")),
            ("shared_bytes", [bytes]) => check(bytes, &is_setting)?,
            _ => return x.refuse(format!("{word} says nothing that a description can say for this hardware")),
        }
    }
    match ["groups", "threads"].iter().find(|x| need(&of.needs, x).is_none()) {
        Some(word) => Err(Refused { line: 1, why: format!("the description does not say how many {word} the kernel needs") }),
        None => Ok(()),
    }
}

/// None when the description was not accepted by [`check_needs`], or when this choice of the settings gives no number of bytes.
pub fn group(needs: &[Tree], settings: &Values) -> Option<Group> {
    Some(Group {
        threads: threads(need(needs, "threads")?)?,
        as_one: need(needs, "threads_as_one").and_then(threads),
        shared_bytes: need(needs, "shared_bytes").map_or(Some(0), |x| size(x.first()?, settings).ok())?,
    })
}

/// How many groups there are in each direction. None when it is not a number of 32 bits.
fn groups(of: &KernelWork) -> Option<[u32; 3]> {
    let mut all = [1; 3];
    for (to, x) in all.iter_mut().zip(need(&of.needs, "groups")?) {
        *to = size(x, &of.values).ok()?.try_into().ok()?;
    }
    Some(all)
}
fn product(all: [u32; 3]) -> u64 {
    all.iter().fold(1, |all, x| all.saturating_mul(*x as u64))
}
/// How many groups there are.
pub fn count(of: &KernelWork) -> Option<u64> {
    groups(of).map(product)
}
/// How many of the groups from `first` one launch can do, at most `most`.
pub fn at_once(of: &KernelWork, first: u64, most: u64, limits: [u32; 3]) -> u64 {
    groups(of).map_or(most, |all| product(next(all, first, most, limits).1))
}
/// The first of these groups and how many there are, in each direction. They are as many as [`at_once`] said.
pub fn between(of: &KernelWork, first: u64, end: u64, limits: [u32; 3]) -> ([u32; 3], [u32; 3]) {
    match groups(of) {
        Some(all) if end > first => next(all, first, end - first, limits),
        _ => ([0; 3], [0; 3]),
    }
}

/// The next groups to launch, from the one with this rank, and how many they are. The groups follow each other along the
/// first direction, then along the second one.
fn next(all: [u32; 3], first: u64, most: u64, limits: [u32; 3]) -> ([u32; 3], [u32; 3]) {
    let [x, y, _] = all.map(u64::from);
    let from = [first % x, first / x % y, first / (x * y)];
    let clamp = |k: usize, count: u64| count.min(all[k] as u64 - from[k]).min(limits[k] as u64).max(1);
    let is_line = from[0] == 0 && most >= x && x <= limits[0] as u64;
    let is_plane = is_line && from[1] == 0 && most >= x * y && y <= limits[1] as u64;
    let count = [clamp(0, most), if is_line { clamp(1, most / x) } else { 1 }, if is_plane { clamp(2, most / (x * y)) } else { 1 }];
    (from.map(|x| x as u32), count.map(|x| x as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_group_is_launched_once() {
        for all in [[1, 1, 1], [7, 1, 1], [3, 5, 1], [4, 3, 5], [1, 6, 4]] {
            for most in [1, 2, 3, 5, 8, 12, 100] {
                for limits in [[100; 3], [2, 100, 100], [100, 2, 3]] {
                    let mut seen = HashSet::new();
                    let (mut first, count) = (0, all.iter().map(|x| *x as u64).product::<u64>());
                    while first < count {
                        let (from, many) = next(all, first, most, limits);
                        assert!((0..3).all(|k| many[k] <= limits[k]) && many.iter().map(|x| *x as u64).product::<u64>() <= most);
                        for z in 0..many[2] {
                            for y in 0..many[1] {
                                for x in 0..many[0] {
                                    let at = [from[0] + x, from[1] + y, from[2] + z];
                                    assert!((0..3).all(|k| at[k] < all[k]) && seen.insert(at), "{all:?} {most} {limits:?} {at:?}");
                                }
                            }
                        }
                        first += many.iter().map(|x| *x as u64).product::<u64>();
                    }
                    assert_eq!(seen.len() as u64, count);
                }
            }
        }
    }
}
