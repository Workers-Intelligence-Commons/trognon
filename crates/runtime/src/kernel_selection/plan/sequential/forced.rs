//! What only the tests ask for: to run a plan that Trognon would not choose, and to make a wrong one.

use super::{Made, Planner, Sequential, Stop, Ways};
use crate::kernel_selection::assembler::parts::Origin;
use trognon_user_program::{Id, Step};

impl Sequential {
    fn seen(&self) -> &Planner {
        self.planner().expect("the tests ask this only of a program that can run")
    }
    fn there(&mut self) -> &mut Planner {
        self.planner_to_change().expect("the tests ask this only of a program that can run")
    }
    /// The values that can have a table of their own or not, in the first plan.
    pub fn choices(&mut self, wanted: &[Id]) -> Result<Ways, Stop> {
        let planner = self.planner_to_change()?;
        let p = &planner.program;
        assert!(p.ids().all(|id| !matches!(p.step(id), Step::Before { .. }) || !p.is_along_runs(id)), "these programs keep nothing");
        let all: Vec<Made> = wanted.iter().copied().map(Made::Whole).collect();
        let found = planner.write(&all, &[])?.2;
        planner.written.forget();
        Ok(found)
    }
    /// Everything that this value can come from, with every choice of the settings of each kernel.
    pub fn origins_of(&self, id: Id) -> Vec<Origin> {
        let planner = self.seen();
        planner.origins(id, |rank| (1..=planner.used[rank].kernel.settings.len() as u32).collect())
    }
    /// The code of each of these kernels, in the order of their bytes.
    pub fn codes_of(&self, used: &[(usize, u32)]) -> Vec<Vec<u8>> {
        let planner = self.seen();
        let mut all: Vec<Vec<u8>> = used.iter().map(|x| planner.used[x.0].kernel.code.to_vec()).collect();
        all.sort();
        all.dedup();
        all
    }
    /// The ways of the fastest plan for the largest runs, for everything that ran.
    pub fn taken(&self) -> Ways {
        self.seen().found.values().flat_map(|x| x.at(u64::MAX)).collect()
    }
    /// Cuts the codes at this many steps, whatever this machine would choose.
    pub fn cut_codes_at(&mut self, most: usize) {
        self.there().cut_codes_at(most);
    }
    /// Uses naturals of 64 bits also where those of 32 bits serve.
    pub fn use_large_naturals(&mut self) {
        self.there().is_always_large = true;
    }
    /// From now on, every plan puts all its tables at the same place.
    pub fn make_wrong_plans(&mut self) {
        self.there().is_wrong = true;
    }
    /// How many times several parts were sent at once.
    pub fn side_by_side(&self) -> usize {
        self.seen().side_by_side
    }
    /// How many launches had a kernel joined with what comes next.
    pub fn joined(&self) -> usize {
        self.seen().joined
    }
    /// How many times a run had to start again.
    pub fn restarts(&self) -> usize {
        self.seen().restarts
    }
    /// How many plans the check refused.
    pub fn refused(&self) -> usize {
        self.seen().refused
    }
}
