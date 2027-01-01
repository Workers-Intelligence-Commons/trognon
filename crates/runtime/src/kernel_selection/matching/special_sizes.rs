//! THE SPECIAL CASES of the search: what becomes true of a kernel only when one of its sizes is 1, or when two of them are equal.
//!
//! Everything else in this folder holds for every size and comes from a general law. These cases do not, so they are all here, and
//! the rest only asks them questions.
//!
//! They exist because one kernel can do several calculations, and some of them are simpler than what its description says. For
//! example, `a(i) b(floor(i / t))` gives the same number of `b` to t rows that follow each other. A program that writes
//! `a(i) b(i)` shares nothing, and the kernel still does it, with t = 1. No law says that the two are equal, because they are not
//! when t is 2. So each special case is tried as if it were another kernel, and its size is told to the run.
//!
//! No general law takes their place. An index that is divided can be seen as two, one for the groups and one inside of them, but
//! this leaves out a divided index of a sum, a place such as `i stride + k` whose width is the stride, and several indices that
//! are divided at once. The test `a_kernel_is_found_where_its_sizes_are_special` has a kernel for each of them.
//!
//! Without them, no result is wrong: these kernels are only missed, and the calculation is slower (ADR 0060).

use crate::kernel_selection::matching::guide::{Length, Sizes};
use trognon_user_program::Id;

/// What is asked of the sizes of a kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Special {
    /// Nothing, so this is no special case.
    Nothing,
    /// This size is 1. Groups of one are no groups, and an index that goes up to it stays at 0.
    One(Id),
    /// The first size is the second one. An index under one of them, divided by the other, stays at 0, and the rows that one of
    /// them counts follow each other without a hole when the other one says how far apart they are.
    Same(Id, Id),
}

/// What an index becomes when it is divided by a size and rounded down.
pub enum Quotient {
    /// The index itself.
    Index,
    Zero,
}

impl Special {
    /// Every case for these sizes. The general one is first, so a special one only serves for what it adds.
    pub fn all(sizes: &[Id]) -> Vec<Special> {
        let pairs = sizes.iter().flat_map(|a| sizes.iter().filter(move |b| a != *b).map(|b| Special::Same(*a, *b)));
        [Special::Nothing].into_iter().chain(sizes.iter().map(|x| Special::One(*x))).chain(pairs).collect()
    }
    /// Gives these sizes the values that the case asks for.
    pub fn put_in(self, sizes: &mut Sizes) {
        match self {
            Special::Nothing => {}
            Special::One(a) => drop(sizes.insert(a, 1)),
            Special::Same(a, b) => drop(sizes.insert(a, sizes[&b])),
        }
    }
    /// What `floor(x / by)` is, where `limit` says how far x goes when x is an index. None when the case does not say it.
    pub fn quotient(self, limit: Option<Length>, by: Id) -> Option<Quotient> {
        match (self, limit) {
            (Special::One(one), _) if one == by => Some(Quotient::Index),
            (Special::Same(a, b), Some(Length::Of(limit))) if [a, b].contains(&by) && [a, b].contains(&limit) => Some(Quotient::Zero),
            _ => None,
        }
    }
    /// Whether an index that goes up to this has a single place. It then moves nothing in a table.
    pub fn has_one_place(self, limit: Length) -> bool {
        matches!(self, Special::One(one) if limit == Length::Of(one))
    }
    /// The size that has to be 1 in a run.
    pub fn one(self) -> Option<Id> {
        if let Special::One(x) = self { Some(x) } else { None }
    }
    /// The sizes that have to be equal in a run.
    pub fn same(self) -> Option<[Id; 2]> {
        if let Special::Same(a, b) = self { Some([a, b]) } else { None }
    }
}
