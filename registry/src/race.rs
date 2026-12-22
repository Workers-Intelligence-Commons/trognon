//! Finds the fastest of several rivals without measuring the slow ones for long.

use std::time::Duration;

const ROUNDS: usize = 15;
/// Rounds before a rival can be put aside for being a little slower.
const SURE: usize = 3;
/// After one run, a rival this many times slower than the best is put aside.
const HOPELESS: u32 = 3;

/// Runs everyone one after the other, round after round, so that what disturbs the machine
/// disturbs them all. Each group holds rivals, by their number, and a runner can be in several.
/// It is put aside when it has no more chance in any of its groups. Gives the middle time of
/// each. The time of a runner put aside early rests on fewer runs.
pub fn race<E>(
    runners: usize,
    groups: &[Vec<usize>],
    mut run: impl FnMut(usize) -> Result<Duration, E>,
) -> Result<Vec<Duration>, E> {
    let mut times: Vec<Vec<Duration>> = vec![vec![]; runners];
    let mut racing = groups.to_vec();
    for round in 0..ROUNDS {
        for runner in 0..runners {
            if racing.iter().any(|g| g.contains(&runner)) {
                let time = run(runner)?;
                // Sorted, so that the middle and both ends are at hand.
                let at = times[runner].partition_point(|t| *t < time);
                times[runner].insert(at, time);
            }
        }
        for group in &mut racing {
            let Some(&best) = group.iter().min_by_key(|r| middle(&times[**r])) else {
                continue;
            };
            let slowest = *times[best].last().unwrap();
            let limit = middle(&times[best]) * HOPELESS;
            group.retain(|r| {
                let fastest = times[*r][0];
                *r == best || !(fastest > limit || round + 1 >= SURE && fastest > slowest)
            });
        }
    }
    Ok(times.iter().map(|t| middle(t)).collect())
}

pub fn middle(sorted: &[Duration]) -> Duration {
    sorted.get(sorted.len() / 2).copied().unwrap_or_default()
}

/// Work that never changes and runs beside each measurement. When it takes longer than usual,
/// something else keeps the machine busy.
#[derive(Default)]
pub struct Witness {
    best: Option<Duration>,
}

const TRIES: usize = 5;

impl Witness {
    /// Measures again while the machine is disturbed, a few times at most, and keeps the
    /// calmest. `run` gives the time of the witness, then the time that is measured.
    pub fn watch<E>(
        &mut self,
        mut run: impl FnMut() -> Result<(Duration, Duration), E>,
    ) -> Result<Duration, E> {
        let mut calmest: Option<(Duration, Duration)> = None;
        for _ in 0..TRIES {
            let now = run()?;
            if calmest.is_none_or(|c| now.0 < c.0) {
                calmest = Some(now);
            }
            let best = self.best.map_or(now.0, |b| b.min(now.0));
            self.best = Some(best);
            if now.0 <= best + best / 5 {
                break;
            }
        }
        Ok(calmest.unwrap_or_default().1)
    }
}
