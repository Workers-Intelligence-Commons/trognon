//! Says how long each of the launches that were sent together took.

use std::time::Duration;

/// How long each launch of a stage took, when all of them together took this time. Launches can run side by side or one after
/// the other, so the hardware only says when each one was done. Each one takes its share of what was expected, but no more
/// than until it was done, and the others take what is left.
pub(super) fn shares(time: f64, expected: &[f64], ends: &[Duration]) -> Vec<f64> {
    let end = |k: usize| ends.get(k).map_or(time, |x| x.as_secs_f64().min(time));
    let mut found: Vec<Option<f64>> = vec![None; expected.len()];
    loop {
        let open: Vec<usize> = (0..found.len()).filter(|k| found[*k].is_none()).collect();
        let left = (time - found.iter().flatten().sum::<f64>()).max(0.0);
        let all: f64 = open.iter().map(|k| expected[*k]).sum();
        let share = |k: usize| left * if all > 0.0 { expected[k] / all } else { 1.0 / open.len() as f64 };
        let over: Vec<usize> = open.iter().copied().filter(|k| share(*k) > end(*k)).collect();
        if over.is_empty() {
            let shares: Vec<f64> = (0..found.len()).map(|k| found[k].unwrap_or_else(|| share(k))).collect();
            return shares;
        }
        over.into_iter().for_each(|k| found[k] = Some(end(k)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(time: u64, expected: &[f64], ends: &[u64]) -> Vec<u64> {
        let ends: Vec<Duration> = ends.iter().map(|x| Duration::from_micros(*x)).collect();
        shares(time as f64 / 1e6, expected, &ends).iter().map(|x| (x * 1e6).round() as u64).collect()
    }

    #[test]
    fn what_was_expected_wrongly_is_corrected() {
        // The first one was done at once, whatever was expected of it.
        assert_eq!(found(1000, &[0.9, 0.1], &[20, 1000]), [20, 980]);
        // Both ran side by side, and what was expected of them is possible.
        assert_eq!(found(1000, &[0.5, 0.5], &[1000, 1000]), [500, 500]);
        // The hardware does not say when each one was done.
        assert_eq!(found(1000, &[3.0, 1.0], &[]), [750, 250]);
        assert_eq!(found(1000, &[0.0, 0.0], &[]), [500, 500]);
    }
}
