//! What the trials chose (ADR 0062).

pub use crate::kernel_selection::basic_operations::parts::{Origin, To};
use trognon_user_program::Id;

/// Where each value comes from. A value that is not here has its first origin.
pub type Ways = Vec<(Id, Origin)>;

/// What a choice depends on, as names and values that a person can read. Each name is there once.
pub type Facts = Vec<(String, String)>;

/// A value goes on one line.
pub fn cleaned(all: Vec<(&'static str, String)>) -> Facts {
    let value = |x: String| x.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_owned();
    all.into_iter().map(|(name, x)| (name.to_owned(), value(x))).collect()
}

/// The fastest ways for each size of a run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chosen {
    /// For each value, its origin from each of these sizes up. The first one starts at 0.
    pub ways: Vec<(Id, Vec<(u64, Origin)>)>,
    /// The bytes for which this choice is right: what it needs, and what a faster way that was refused would need.
    pub memory: (u64, u64),
}

impl Chosen {
    /// These ways, each one from this size up.
    pub fn new(plans: &[(u64, Ways)], memory: (u64, u64)) -> Chosen {
        let of = |k: usize, id: Id| {
            let mut all: Vec<(u64, Origin)> = plans.iter().map(|(from, ways)| (*from, ways[k].1)).collect();
            all.dedup_by_key(|x| x.1);
            (id, all)
        };
        let ways = plans.first().map_or(&[][..], |x| &x.1).iter().enumerate().map(|(k, x)| of(k, x.0)).collect();
        Chosen { ways, memory }
    }
    pub fn at(&self, size: u64) -> Ways {
        self.ways.iter().filter_map(|(id, all)| Some((*id, all.iter().take_while(|x| x.0 <= size).last()?.1))).collect()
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
        let (id, again) = (Id(4), Origin::Again);
        let kernel = |setting| Origin::Kernel { rank: 2, setting, to: To::Next };
        // A kernel that serves from the start, with other settings from the size 1000 and not at the largest one.
        let plans = [(0, kernel(3)), (1000, kernel(5)), (1001, again), (5000, again)].map(|(from, x)| (from, vec![(id, x)]));
        let chosen = Chosen::new(&plans, (0, 0));
        assert_eq!(chosen.ways, [(id, vec![(0, kernel(3)), (1000, kernel(5)), (1001, again)])]);
        assert_eq!([0, 999, 1000, 1001, u64::MAX].map(|x| chosen.at(x)[0].1), [kernel(3), kernel(3), kernel(5), again, again]);
    }
}
