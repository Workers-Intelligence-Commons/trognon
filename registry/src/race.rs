//! Finds the fastest of several rivals without measuring the slow ones for long.

use std::time::Duration;

const ROUNDS: usize = 15;
/// Rounds before a rival can be put aside for being a little slower.
const SURE: usize = 3;
/// After one run, a rival this many times slower than the best is put aside.
const HOPELESS: u32 = 3;

/// Runners that do the same work.
#[derive(Debug, Clone, Default)]
pub struct Rivals {
    pub runners: Vec<usize>,
    /// Others that do this work together, each a part of it. When their sum is faster, none of
    /// these runners can be of use. Empty when nobody does it that way.
    pub instead: Vec<Other>,
}

#[derive(Debug, Clone, Default)]
pub struct Other {
    /// The number of the group whose best runner does this part, when one races.
    pub group: Option<usize>,
    /// The best time that was already known for it.
    pub known: Option<Duration>,
}

/// The time of the others together, where `of` gives the one of a runner that races.
fn together(
    instead: &[Other],
    best: &[Option<usize>],
    of: impl Fn(usize) -> Duration,
) -> Option<Duration> {
    if instead.is_empty() {
        return None;
    }
    let time = |other: &Other| {
        let racing = other.group.and_then(|g| best[g]).map(&of);
        racing.into_iter().chain(other.known).min()
    };
    instead.iter().map(time).sum()
}

/// Runs everyone one after the other, round after round, so that what disturbs the machine
/// disturbs them all. Each group holds its runners by their number, and a runner can be in several.
/// It is put aside when it has no more chance in any of its groups. Gives the middle time of
/// each. The time of a runner put aside early rests on fewer runs.
pub fn race<E>(
    runners: usize,
    groups: &[Rivals],
    mut run: impl FnMut(usize) -> Result<Duration, E>,
) -> Result<Vec<Duration>, E> {
    let mut times: Vec<Vec<Duration>> = vec![vec![]; runners];
    let mut racing: Vec<Vec<usize>> = groups.iter().map(|g| g.runners.clone()).collect();
    for round in 0..ROUNDS {
        for runner in 0..runners {
            if racing.iter().any(|g| g.contains(&runner)) {
                let time = run(runner)?;
                // Sorted, so that the middle and both ends are at hand.
                let at = times[runner].partition_point(|t| *t < time);
                times[runner].insert(at, time);
            }
        }
        // Those put aside count too: their group can have left the race with its best one.
        let best = |g: &Rivals| {
            g.runners
                .iter()
                .min_by_key(|r| middle(&times[**r]))
                .copied()
        };
        let best: Vec<Option<usize>> = groups.iter().map(best).collect();
        for (g, group) in racing.iter_mut().enumerate() {
            let Some(own) = best[g] else { continue };
            let slowest = |r: usize| *times[r].last().unwrap();
            let has_lost = |r: usize, slowest: Duration, middle: Duration| {
                let fastest = times[r][0];
                fastest > middle * HOPELESS || round + 1 >= SURE && fastest > slowest
            };
            let instead = &groups[g].instead;
            let others = together(instead, &best, slowest)
                .zip(together(instead, &best, |r| middle(&times[r])));
            group.retain(|r| {
                let by_others =
                    others.is_some_and(|(slowest, middle)| has_lost(*r, slowest, middle));
                !by_others && (*r == own || !has_lost(*r, slowest(own), middle(&times[own])))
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
