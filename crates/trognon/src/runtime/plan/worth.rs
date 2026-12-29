//! How much time each constant saves when it is on the hardware, from what the launches of the real runs took (ADR 0062).

use std::collections::HashMap;
use trognon_program::Id;

/// A launch that reads constants.
#[derive(Debug, Clone)]
pub struct Reading {
    /// The same for every launch of the same code with the same sizes, because they take the same time.
    pub kind: u64,
    pub constants: Vec<Id>,
    /// Whether it read some of them from the memory of the processor.
    pub is_beside: bool,
}

#[derive(Default)]
pub struct Worth {
    /// The shortest time of each kind, with its constants on the hardware, then with some of them beside.
    times: HashMap<u64, [Option<f64>; 2]>,
    /// What the present run read, and what the run before read.
    now: Vec<(u64, Vec<Id>)>,
    last: Vec<(u64, Vec<Id>)>,
}

impl Worth {
    pub fn took(&mut self, reading: Reading, seconds: f64) {
        let time = &mut self.times.entry(reading.kind).or_default()[reading.is_beside as usize];
        *time = Some(time.map_or(seconds, |x| x.min(seconds)));
        self.read(reading);
    }
    /// Whether the time of this launch is known when its constants are where they are now.
    pub fn knows(&self, reading: &Reading) -> bool {
        self.times.get(&reading.kind).is_some_and(|x| x[reading.is_beside as usize].is_some())
    }
    /// The present run has this launch, whose time is known.
    pub fn read(&mut self, reading: Reading) {
        self.now.push((reading.kind, reading.constants));
    }

    pub fn begin_run(&mut self) {
        if !self.now.is_empty() {
            self.last = std::mem::take(&mut self.now);
        }
    }

    /// The seconds that each constant saves in a run like the last one. What was never measured beside counts as saving
    /// nothing, so that it is measured there once.
    pub fn seconds(&self, bytes: impl Fn(Id) -> u64) -> HashMap<Id, f64> {
        let mut all = HashMap::new();
        for (kind, constants) in &self.last {
            let [there, beside] = self.times[kind];
            let saved = beside.map_or(0.0, |x| (x - there.unwrap_or(0.0)).max(0.0));
            let together: u64 = constants.iter().map(|x| bytes(*x)).sum();
            for &id in constants {
                *all.entry(id).or_insert(0.0) += saved * bytes(id) as f64 / together.max(1) as f64;
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worth(readings: &[(u64, &[u32], bool, f64)]) -> HashMap<Id, f64> {
        let mut worth = Worth::default();
        for &(kind, constants, is_beside, seconds) in readings {
            worth.took(Reading { kind, constants: constants.iter().map(|x| Id(*x)).collect(), is_beside }, seconds);
        }
        worth.begin_run();
        worth.seconds(|_| 8)
    }

    /// Two layers with the same code: what one of them loses beside says what the other one would lose.
    #[test]
    fn a_layer_says_what_another_one_would_lose() {
        let found = worth(&[(1, &[1], false, 0.25), (1, &[2], true, 1.25), (2, &[3], true, 0.5), (3, &[4], false, 9.0)]);
        assert_eq!([1, 2, 3, 4].map(|x| found[&Id(x)]), [1.0, 1.0, 0.5, 0.0]);
    }
}
