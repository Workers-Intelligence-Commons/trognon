//! Where the tables of a run sit, so that those that are not needed at the same time use the same memory.

use std::collections::BTreeMap;

/// A table: its bytes, and the first and the last part that use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Life {
    pub bytes: u64,
    pub first: usize,
    pub last: usize,
}

/// Where each table begins, and the bytes that all of them need. No table lies across a multiple of `largest`, which is
/// the most bytes that one memory can have.
pub fn places(all: &[Life], largest: u64) -> (Vec<u64>, u64) {
    let mut order: Vec<usize> = (0..all.len()).collect();
    // A large table is harder to place than a small one.
    order.sort_by_key(|&k| (all[k].first, std::cmp::Reverse(all[k].bytes)));
    let (mut places, mut end) = (vec![0; all.len()], 0);
    // What is used now, by its place, and by the last part that uses it.
    let mut used: BTreeMap<u64, u64> = BTreeMap::new();
    let mut ends: BTreeMap<(usize, usize), u64> = BTreeMap::new();
    for k in order {
        let Life { bytes, first, last } = all[k];
        while let Some(entry) = ends.first_entry()
            && entry.key().0 < first
        {
            used.remove(&entry.remove());
        }
        // The smallest hole where it fits.
        let (mut best, mut from) = (None, 0);
        for (start, until) in used.iter().map(|(&start, &bytes)| (start, start + bytes)).chain([(u64::MAX, u64::MAX)]) {
            let place = if from / largest == (from + bytes.max(1) - 1) / largest { from } else { from.next_multiple_of(largest) };
            if place.saturating_add(bytes) <= start && best.is_none_or(|(size, _)| start - from < size) {
                best = Some((start - from, place));
            }
            from = until;
        }
        let place = best.expect("there is always room after the last one").1;
        places[k] = place;
        end = end.max(place + bytes);
        used.insert(place, bytes);
        ends.insert((last, k), place);
    }
    (places, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two tables that live at the same time share no byte, whatever their sizes and their lives.
    #[test]
    fn tables_that_live_together_are_apart() {
        let mut state = 1u64;
        let mut random = |below: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % below
        };
        let mut shared = 0;
        for _ in 0..2000 {
            let all: Vec<Life> = (0..random(40))
                .map(|_| {
                    let first = random(20) as usize;
                    Life { bytes: 8 * (1 + random(30)), first, last: first + random(6) as usize }
                })
                .collect();
            let largest = 8 * (30 + random(100));
            let (places, end) = places(&all, largest);
            for (k, a) in all.iter().enumerate() {
                assert!(places[k] + a.bytes <= end && places[k] / largest == (places[k] + a.bytes - 1) / largest, "{all:?} {places:?}");
                for (j, b) in all.iter().enumerate().skip(k + 1) {
                    let is_together = a.first <= b.last && b.first <= a.last;
                    let is_apart = places[k] + a.bytes <= places[j] || places[j] + b.bytes <= places[k];
                    assert!(!is_together || is_apart, "{a:?} at {} and {b:?} at {}", places[k], places[j]);
                    shared += !is_apart as u32;
                }
            }
        }
        assert!(shared > 1000, "memory is used again");
    }
}
