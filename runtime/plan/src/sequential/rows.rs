//! The rows of a table where they follow each other, so that each person takes only the memory of what this person said
//! (ADR 0054).

use std::collections::BTreeMap;

#[derive(Default)]
pub struct Rows {
    /// How many rows each first place has. The other ones have none.
    lengths: BTreeMap<Vec<u64>, u64>,
    pub total: u64,
}

impl Rows {
    /// The same, once rows were written at these places. Each list holds one place of every row.
    pub fn with(&self, places: &[&[f64]]) -> Rows {
        let mut lengths = self.lengths.clone();
        let (last, firsts) = places.split_last().expect("a row has a place");
        for (k, &place) in last.iter().enumerate() {
            let length = lengths.entry(firsts.iter().map(|x| x[k] as u64).collect()).or_default();
            *length = (*length).max((place as u64).saturating_add(1));
        }
        let total = lengths.values().fold(0, |all: u64, &x| all.saturating_add(x));
        Rows { lengths, total }
    }

    /// Where the rows of each first place start, then how many there are, when the first places have these sizes.
    pub fn starts(&self, sizes: &[u64]) -> Vec<u64> {
        let count: u64 = sizes.iter().product();
        let mut all = Vec::with_capacity(count as usize + 1);
        let mut start = 0;
        for (first, length) in &self.lengths {
            let rank = first.iter().zip(sizes).fold(0, |rank, (x, size)| rank * size + x);
            all.resize(rank as usize + 1, start);
            start += length;
        }
        all.resize(count as usize + 1, start);
        all
    }
}
