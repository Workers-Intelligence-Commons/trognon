//! Adds the steps of a program one by one.

use crate::{Id, Mistake, One, Place, Program, Set, Step, Two, Wrong, end};

/// A program that a person is writing. The first mistake is kept, and [`Writing::end`] gives it, so
/// the person does not have to look at each step.
#[derive(Debug, Default, Clone)]
pub struct Writing {
    pub(crate) steps: Vec<Step>,
    pub(crate) places: Vec<Place>,
    /// How many indices a value has. None when only the next value of a recursion will say it.
    pub(crate) ranks: Vec<Option<usize>>,
    pub(crate) mistake: Option<Mistake>,
    here: Option<Place>,
}

impl Writing {
    pub fn new() -> Writing {
        Writing::default()
    }

    /// Goes on with a program that was ended. Its steps keep their numbers.
    pub fn after(program: &Program) -> Writing {
        Writing {
            steps: program.steps.clone(),
            places: program.places.clone(),
            ranks: program.known.iter().map(|x| Some(x.sizes.len())).collect(),
            mistake: None,
            here: None,
        }
    }

    /// Says where the next steps are written.
    pub fn is_at(&mut self, place: Place) {
        self.here = Some(place);
    }
    fn here(&self) -> Place {
        self.here.clone().unwrap_or(Place {
            file: "".into(),
            line: 0,
            column: 0,
        })
    }
    pub fn len(&self) -> usize {
        self.steps.len()
    }
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Keeps this mistake when it is the first one.
    pub fn refuse(&mut self, wrong: Wrong) {
        let place = self.here();
        self.mistake.get_or_insert(Mistake { place, wrong });
    }

    fn add(&mut self, step: Step, rank: Option<usize>) -> Id {
        self.steps.push(step);
        self.places.push(self.here());
        self.ranks.push(rank);
        Id(self.steps.len() as u32 - 1)
    }
    fn of(&mut self, id: Id) -> Id {
        if id.at() < self.steps.len() {
            return id;
        }
        self.refuse(Wrong::NotOfThisProgram);
        self.number(0.0)
    }
    fn single(&mut self, id: Id) -> Id {
        let id = self.of(id);
        if self.ranks[id.at()].is_some_and(|rank| rank > 0) {
            self.refuse(Wrong::TableAsNumber);
        }
        id
    }
    fn singles(&mut self, all: &[Id]) -> Vec<Id> {
        all.iter().map(|&x| self.single(x)).collect()
    }
    fn index(&mut self, id: Id) -> Id {
        let id = self.of(id);
        if matches!(self.steps[id.at()], Step::Index { .. }) {
            return id;
        }
        self.refuse(Wrong::NotAnIndex);
        let limit = self.number(1.0);
        self.add(Step::Index { limit }, Some(0))
    }

    pub fn number(&mut self, x: f64) -> Id {
        self.add(Step::Number(x), Some(0))
    }
    pub fn at_most(&mut self, most: u32) -> Id {
        self.add(Step::AtMost(most), Some(0))
    }
    pub fn runs(&mut self) -> Id {
        self.add(Step::Runs, Some(0))
    }
    pub fn within(&mut self, limit: Id) -> Id {
        let limit = self.single(limit);
        if let Step::Number(x) = self.steps[limit.at()]
            && !(x >= 0.0 && x == x.floor() && x.is_finite())
        {
            self.refuse(Wrong::NotASize);
        }
        self.add(Step::Index { limit }, Some(0))
    }
    pub fn size_of(&mut self, index: Id) -> Id {
        let index = self.index(index);
        self.add(Step::SizeOf { index }, Some(0))
    }
    pub fn one(&mut self, what: One, a: Id) -> Id {
        let a = self.single(a);
        self.add(Step::One(what, a), Some(0))
    }
    pub fn two(&mut self, what: Two, a: Id, b: Id) -> Id {
        let (a, b) = (self.single(a), self.single(b));
        self.add(Step::Two(what, a, b), Some(0))
    }
    pub fn choose(&mut self, condition: Id, yes: Id, no: Id) -> Id {
        let (condition, yes, no) = (self.single(condition), self.single(yes), self.single(no));
        self.add(Step::If { condition, yes, no }, Some(0))
    }

    pub fn before(&mut self, index: Id, start: Id) -> Id {
        let (index, start) = (self.index(index), self.of(start));
        let rank = if end::is_along_runs(&self.steps, index) {
            None
        } else {
            if self.ranks[start.at()] != Some(0) {
                self.refuse(Wrong::TableKeptInAStep);
            }
            Some(0)
        };
        self.add(
            Step::Before {
                index,
                start,
                next: None,
            },
            rank,
        )
    }
    pub fn next(&mut self, before: Id, value: Id) {
        let (before, value) = (self.of(before), self.of(value));
        let new = self.ranks[value.at()];
        let old = self.ranks[before.at()];
        let Step::Before { next, .. } = &mut self.steps[before.at()] else {
            return self.refuse(Wrong::NotARecursion);
        };
        if next.is_some() {
            return self.refuse(Wrong::NextTwice);
        }
        *next = Some(value);
        // A value that only keeps itself has no indices.
        let new = new.unwrap_or(0);
        if old.is_some_and(|old| old != new) {
            self.refuse(Wrong::NextOfAnotherShape);
        }
        self.ranks[before.at()] = Some(new);
    }
    pub fn last(&mut self, before: Id) -> Id {
        let before = self.of(before);
        match self.steps[before.at()] {
            Step::Before { index, .. } if !end::is_along_runs(&self.steps, index) => {
                self.add(Step::Last { before }, Some(0))
            }
            _ => {
                self.refuse(Wrong::NotARecursion);
                self.number(0.0)
            }
        }
    }

    pub fn read(&mut self, table: Id, places: &[Id]) -> Id {
        let (table, places) = (self.of(table), self.singles(places));
        if let Some(needed) = self.ranks[table.at()]
            && needed != places.len()
        {
            self.refuse(Wrong::WrongPlaces {
                given: places.len(),
                needed,
            });
        }
        self.add(Step::At { table, places }, Some(0))
    }
    pub fn for_all(&mut self, value: Id, indices: &[Id]) -> Id {
        let value = self.single(value);
        let indices: Vec<Id> = indices.iter().map(|&i| self.index(i)).collect();
        if (1..indices.len()).any(|i| indices[..i].contains(&indices[i])) {
            self.refuse(Wrong::IndexTwice);
        }
        let rank = indices.len();
        self.add(Step::ForAll { value, indices }, Some(rank))
    }
    pub fn given(&mut self, set: Set, sizes: &[Id]) -> Id {
        let sizes = self.singles(sizes);
        for &size in &sizes {
            if !matches!(self.steps[size.at()], Step::Number(_) | Step::AtMost(_)) {
                self.refuse(Wrong::NotASize);
            }
        }
        let rank = sizes.len();
        self.add(Step::Given { set, sizes }, Some(rank))
    }
    pub fn constant(&mut self, set: Set, sizes: &[Id]) -> Id {
        let sizes = self.singles(sizes);
        for &size in &sizes {
            if !matches!(self.steps[size.at()], Step::Number(_)) {
                self.refuse(Wrong::SizeNotKnown);
            }
        }
        let rank = sizes.len();
        self.add(Step::Constant { set, sizes, range: None }, Some(rank))
    }
    /// Whether this step is a constant with this set and these sizes.
    pub fn is_constant(&self, id: Id, set: Set, sizes: &[Id]) -> bool {
        let number = |x: &Id| match self.steps.get(x.at()) {
            Some(Step::Number(x)) => Some(x.to_bits()),
            _ => None,
        };
        matches!(self.steps.get(id.at()), Some(Step::Constant { set: of, sizes: mine, .. })
            if *of == set && mine.len() == sizes.len() && mine.iter().zip(sizes).all(|(a, b)| number(a).is_some() && number(a) == number(b)))
    }
    pub fn replace(&mut self, table: Id, by: Id, places: &[Id]) -> Id {
        let (table, by) = (self.of(table), self.of(by));
        let places: Vec<Id> = places.iter().map(|&x| self.of(x)).collect();
        if places.iter().any(|x| self.ranks[x.at()] != Some(1)) {
            self.refuse(Wrong::PlacesNotInARow);
        }
        let rest = self.ranks[by.at()].unwrap_or(0);
        let rank = (places.len() + rest).saturating_sub(1);
        if places.is_empty() || rest == 0 || self.ranks[table.at()].is_some_and(|x| x != rank) {
            self.refuse(Wrong::WrongShape);
        }
        self.add(Step::Replace { table, by, places }, Some(rank))
    }
    pub fn copy(&mut self, of: Id, device: u32, with_dependencies: bool) -> Id {
        let of = self.of(of);
        let rank = self.ranks[of.at()];
        self.add(
            Step::Copy {
                of,
                device,
                with_dependencies,
            },
            rank,
        )
    }

    /// The constants of whole numbers that something is divided by, with how many numbers each one has. To know that none is 0
    /// says how large the quotient can be.
    pub fn divisors(&self) -> Vec<(Id, u64)> {
        let mut all: Vec<(Id, u64)> = vec![];
        for step in &self.steps {
            if let Step::Two(crate::Two::Divide, _, by) = step
                && let Some(Step::At { table, .. }) = self.steps.get(by.at())
                && let Some(Step::Constant { set: Set::Natural, sizes, range: None }) = self.steps.get(table.at())
                && !all.iter().any(|x| x.0 == *table)
            {
                let size = |x: &Id| if let Some(Step::Number(x)) = self.steps.get(x.at()) { *x as u64 } else { 0 };
                all.push((*table, sizes.iter().map(size).product()));
            }
        }
        all
    }
    /// Says that every number of this constant is in this range.
    pub fn holds(&mut self, constant: Id, of: crate::Range) {
        if let Some(Step::Constant { range, .. }) = self.steps.get_mut(constant.at()) {
            *range = Some(of);
        }
    }
    /// Looks at the whole program, and refuses it when something is wrong.
    pub fn end(self) -> Result<Program, Mistake> {
        end::end(self)
    }
}
