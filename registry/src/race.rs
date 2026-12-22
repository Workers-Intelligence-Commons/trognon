//! Finds the fastest of several variants without measuring the slow ones for long.

use std::time::Duration;

const ROUNDS: usize = 15;
/// Rounds before a variant can be put aside for being a little slower.
const SURE: usize = 3;
/// After one run, a variant this many times slower than the best is put aside.
const HOPELESS: u32 = 3;

/// Runs the variants one after the other, round after round, so that what
/// disturbs the machine disturbs them all. Gives the middle time of each. The
/// time of a variant put aside early rests on fewer runs.
pub fn race<E>(
    variants: usize,
    mut run: impl FnMut(usize) -> Result<Duration, E>,
) -> Result<Vec<Duration>, E> {
    let mut times: Vec<Vec<Duration>> = vec![vec![]; variants];
    let mut racing: Vec<usize> = (0..variants).collect();
    for round in 0..ROUNDS {
        for &variant in &racing {
            let time = run(variant)?;
            // Sorted, so that the middle and both ends are at hand.
            let at = times[variant].partition_point(|t| *t < time);
            times[variant].insert(at, time);
        }
        let Some(&best) = racing.iter().min_by_key(|v| middle(&times[**v])) else {
            break;
        };
        let slowest = *times[best].last().unwrap();
        let limit = middle(&times[best]) * HOPELESS;
        racing.retain(|v| {
            let fastest = times[*v][0];
            *v == best || !(fastest > limit || round + 1 >= SURE && fastest > slowest)
        });
        if racing.len() < 2 && round + 1 >= SURE {
            break;
        }
    }
    Ok(times.iter().map(|t| middle(t)).collect())
}

fn middle(sorted: &[Duration]) -> Duration {
    sorted[sorted.len() / 2]
}
