//! What only the tests ask for: to run a plan that Trognon would not choose, and to make a wrong one.

use super::{Made, Planner, Stop, Ways};
use crate::kernel_selection::basic_operations::long::cuts;
use crate::kernel_selection::basic_operations::parts::Origin;
use trognon_user_program::{Id, Step};

impl Planner {
    /// The values that can have a table of their own or not, in the first plan.
    pub fn choices(&mut self, wanted: &[Id]) -> Result<Ways, Stop> {
        let p = &self.program;
        assert!(p.ids().all(|id| !matches!(p.step(id), Step::Before { .. }) || !p.is_along_runs(id)), "these programs keep nothing");
        let all: Vec<Made> = wanted.iter().copied().map(Made::Whole).collect();
        let found = self.write(&all, &[])?.2;
        self.written.forget();
        Ok(found)
    }
    /// Everything that this value can come from, with every choice of the settings of each kernel.
    pub fn origins_of(&self, id: Id) -> Vec<Origin> {
        self.origins(id, |rank| (1..=self.used[rank].kernel.settings.len() as u32).collect())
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
    /// Cuts the codes at this many steps, whatever this machine would choose.
    pub fn cut_codes_at(&mut self, most: usize) {
        self.is_cut = true;
        self.at_once = most;
        self.written.cuts = cuts(&self.program, most);
    }
    /// Uses naturals of 64 bits also where those of 32 bits serve.
    pub fn use_large_naturals(&mut self) {
        self.is_always_large = true;
    }
    /// From now on, every plan puts all its tables at the same place.
    pub fn make_wrong_plans(&mut self) {
        self.is_wrong = true;
    }
    /// How many times several parts were sent at once.
    pub fn side_by_side(&self) -> usize {
        self.side_by_side
    }
    /// How many launches had a kernel joined with what comes next.
    pub fn joined(&self) -> usize {
        self.joined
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
