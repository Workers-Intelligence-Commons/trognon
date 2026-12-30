//! What only the tests ask for: to run a plan that Trognon would not choose, and to make a wrong one.

use super::{Choice, Given, Made, Sequential, Stop, Table, Ways};
use trognon_program::{Id, Step};

impl Sequential {
    fn results(&self, wanted: &[Id]) -> Vec<Made> {
        assert!(self.program.ids().all(|id| !matches!(self.program.step(id), Step::Before { .. }) || !self.program.is_along_runs(id)), "these programs keep nothing");
        wanted.iter().copied().map(Made::Whole).collect()
    }
    /// The values that can have a table of their own or not, in the first plan.
    pub fn choices(&mut self, wanted: &[Id]) -> Result<Ways, Stop> {
        let all = self.results(wanted);
        let found = self.write(&all, &[])?.choices;
        self.written.forget();
        Ok(found)
    }
    /// How many choices of its settings a kernel has.
    pub fn settings_of(&self, choice: Choice) -> u32 {
        if let Choice::Kernel(rank) = choice { self.used[rank].kernel.settings.len() as u32 } else { 1 }
    }
    /// The kernels that read this table of the program where it is.
    pub fn kernels_that_read(&self, table: Id) -> Vec<Choice> {
        let there = Table::Made(Made::Whole(table));
        (0..self.placed.len()).filter(|&rank| self.placed[rank].tables.contains(&there)).map(Choice::Kernel).collect()
    }
    /// The code of each of these kernels, in the order of their bytes.
    pub fn codes_of(&self, used: &[(usize, u32)]) -> Vec<Vec<u8>> {
        let mut all: Vec<Vec<u8>> = used.iter().map(|x| self.used[x.0].kernel.code.to_vec()).collect();
        all.sort();
        all.dedup();
        all
    }
    /// The ways of the fastest plan for the largest runs, for everything that ran.
    pub fn taken(&self) -> Ways {
        self.found.values().flat_map(|x| x.at(u64::MAX)).collect()
    }
    /// Runs the plan with exactly these ways.
    pub fn run_with(&mut self, given: &Given, wanted: &[Id], ways: &Ways) -> Result<Vec<Vec<u8>>, Stop> {
        let all = self.results(wanted);
        let found = self.run_all(given, &all, ways, &[], true);
        self.written.forget();
        self.cuts.clear();
        found
    }
    /// From now on, every plan puts all its tables at the same place.
    pub fn make_wrong_plans(&mut self) {
        self.is_wrong = true;
    }
    /// How many times several parts were sent at once.
    pub fn side_by_side(&self) -> usize {
        self.side_by_side
    }
    /// How many times a run had to start again.
    pub fn restarts(&self) -> usize {
        self.restarts
    }
    /// How many plans the check refused.
    pub fn refused(&self) -> usize {
        self.refused
    }
}
