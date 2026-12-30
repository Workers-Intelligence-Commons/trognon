//! What the trials chose (ADR 0062).

use trognon_user_program::Id;

/// What a plan can do in several ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Choice {
    /// Whether this value has a table of its own, 1, or is calculated each time that it is needed, 0.
    Table(Id),
    /// Which choice of its settings this kernel has, from 1, or 0 when it is not used. When two kernels could make the same
    /// table, the first one that is used does.
    Kernel(usize),
    /// Whether what this kernel gives goes from its threads to the part that reads it, 1, or through a table, 0.
    Joined(usize),
}
pub type Ways = Vec<(Choice, u32)>;

/// The fastest ways for each size of a run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chosen {
    /// For each choice, the way from each of these sizes up. The first one starts at 0.
    pub ways: Vec<(Choice, Vec<(u64, u32)>)>,
    /// The bytes for which this choice is right: what it needs, and what a faster way that was refused would need.
    pub memory: (u64, u64),
}

impl Chosen {
    pub fn at(&self, size: u64) -> Ways {
        self.ways.iter().map(|(id, all)| (*id, all.iter().take_while(|x| x.0 <= size).last().map_or(0, |x| x.1))).collect()
    }
}

/// From which sizes the other way is the faster one, when `more` says how much longer it takes at each size tried. The
/// time follows a straight line between two of them. A way that was refused at a size is infinitely longer.
pub fn changes(sizes: &[u64], more: &[f64]) -> Vec<(u64, bool)> {
    let mut all = vec![(0, more.first().is_some_and(|x| *x < 0.0))];
    for (size, more) in sizes.windows(2).zip(more.windows(2)) {
        if (more[0] < 0.0) == (more[1] < 0.0) {
            continue;
        }
        let from = match (more[0].is_finite(), more[1].is_finite()) {
            (_, false) => size[0] + 1,
            (false, _) => size[1],
            // The line crosses 0 at this part of the way. The two signs differ, so it is between 0 and 1.
            _ => size[0] + ((size[1] - size[0]) as f64 / (1.0 - more[1] / more[0])).ceil() as u64,
        };
        all.push((from.clamp(size[0] + 1, size[1]), more[1] < 0.0));
    }
    all
}

/// The way from each size up, when `others` says from which sizes it is not the first one. The way that is used has a value
/// for each size tried, because the best settings of a kernel can change with the size.
pub fn ways(sizes: &[u64], others: &[(u64, bool)], first: bool, used: &[u32]) -> Vec<(u64, u32)> {
    let mut from: Vec<u64> = others.iter().map(|x| x.0).chain(sizes.iter().skip(1).copied()).collect();
    from.sort_unstable();
    from.dedup();
    let mut all: Vec<(u64, u32)> = vec![];
    for from in from {
        let is_other = others.iter().take_while(|x| x.0 <= from).last().is_some_and(|x| x.1);
        let near = sizes.iter().take_while(|x| **x <= from).count().saturating_sub(1);
        let way = if is_other != first { used[near] } else { 0 };
        if all.last().is_none_or(|x| x.1 != way) {
            all.push((from, way));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_changes_where_the_line_says() {
        const NO: f64 = f64::INFINITY;
        let sizes = [1, 1000, 1_000_000];
        assert_eq!(changes(&sizes, &[1.0, 2.0, 3.0]), [(0, false)]);
        assert_eq!(changes(&sizes, &[-1.0, -2.0, -3.0]), [(0, true)]);
        // Half of the way from 1000 to 1 000 000.
        assert_eq!(changes(&sizes, &[1.0, 1.0, -1.0]), [(0, false), (500_500, true)]);
        assert_eq!(changes(&sizes, &[-1.0, 1.0, -1.0]), [(0, true), (501, false), (500_500, true)]);
        // Nothing is known between a size where a way works and one where it is refused.
        assert_eq!(changes(&sizes, &[-1.0, -1.0, NO]), [(0, true), (1001, false)]);
        assert_eq!(changes(&sizes, &[NO, NO, -1.0]), [(0, false), (1_000_000, true)]);
        assert_eq!(changes(&sizes, &[NO, NO, NO]), [(0, false)]);
        assert_eq!(changes(&[7], &[-1.0]), [(0, true)]);
        // A way is taken without knowing how much longer the other one is.
        assert_eq!(changes(&sizes, &[-f64::MAX, 1.0, 1.0]), [(0, true), (1000, false)]);
        assert_eq!(changes(&sizes, &[1.0, -f64::MAX, f64::MAX]), [(0, false), (2, true), (500_500, false)]);
        let chosen = Chosen { ways: vec![(Choice::Table(Id(4)), ways(&sizes, &changes(&sizes, &[-1.0, 1.0, -1.0]), false, &[1; 3]))], memory: (0, 0) };
        assert_eq!([0, 500, 501, 500_499, 500_500, u64::MAX].map(|x| chosen.at(x)[0].1), [1, 1, 0, 0, 1, 1]);
        // A kernel that serves from the start, with other settings from the size 1000 and not at the largest one.
        assert_eq!(ways(&sizes, &changes(&sizes, &[-1.0, -1.0, NO]), false, &[3, 5, 0]), [(0, 3), (1000, 5), (1001, 0)]);
    }
}
