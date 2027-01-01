//! Where each table of a plan sits during a run, and the check without which no plan runs (ADR 0063).

use super::{Given, Made, Plan, Room, Planner, Stop, Table, bytes, holding, read_by};
use crate::kernel_selection::fastest_plan::check::{self, accepts};
use crate::kernel_selection::fastest_plan::moments::Moments;
use crate::kernel_selection::fastest_plan::places::{Life, places};
use std::{collections::HashMap, ops::Deref};
use crate::kernel_selection::basic_operations::parts::Part;
use trognon_user_program::Id;

/// What parts can have in common.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Sharing {
    /// They run together where nobody waits, and their tables share memory with those of other moments.
    Together,
    /// They run one by one, so fewer tables are there at once.
    Memory,
    /// They run one by one, and no table shares its memory. No part can write over what another one needs.
    Nothing,
}

/// Where tables that share memory are, and what they needed. It is worked out again when this changes.
#[derive(Default)]
pub(super) struct Places {
    lives: Vec<Life>,
    places: Vec<u64>,
    end: u64,
    is_accepted: bool,
}

/// The memory that a run needs beside what never changes.
pub(super) struct Layout {
    pub sharing: Sharing,
    /// What is given back or kept has a memory of its own. The others share some with those of other moments: each one has a
    /// place in all the shared memory, then its bytes.
    pub own: Vec<(u64, Table)>,
    pub others: Vec<(Table, u64, u64)>,
    /// The memories that those share.
    pub shared: Vec<u64>,
    /// The most bytes that one memory can have.
    pub largest: u64,
    /// What the run gives.
    pub numbers: Vec<(Table, u64)>,
    pub held: u64,
    /// What never changes and that each part reads.
    pub constants: Vec<Vec<Id>>,
    pub all: u64,
    /// The same, with room for what one part reads and never changes.
    pub most: u64,
}

/// A layout that the check accepted. Nothing else makes one.
pub(super) struct Checked(Layout);
impl Deref for Checked {
    type Target = Layout;
    fn deref(&self) -> &Layout {
        &self.0
    }
}

impl Planner {
    /// The first layout that fits and that the check accepts.
    pub(super) async fn checked(&mut self, plan: &mut Plan, room: &mut Room, given: &Given, all: &[Made]) -> Result<Checked, Stop> {
        let layout = self.layout(plan, room, given, all).await?;
        if self.is_accepted(plan, &layout, room, given, all)? {
            return Ok(Checked(layout));
        }
        self.refused += 1;
        let layout = self.layout_with(Sharing::Nothing, plan, room, given, all)?;
        if self.is_accepted(plan, &layout, room, given, all)? { Ok(Checked(layout)) } else { Err(Stop::WrongPlan) }
    }

    /// The memory that this plan needs, found before anything runs (ADR 0054).
    ///
    /// Parts that run together need all their tables at once. When there is no room for that, they run one by one.
    pub(super) async fn layout(&self, plan: &mut Plan, room: &mut Room, given: &Given, all: &[Made]) -> Result<Layout, Stop> {
        let together = self.layout_with(Sharing::Together, plan, room, given, all)?;
        if together.most <= self.asks.available().await { Ok(together) } else { self.layout_with(Sharing::Memory, plan, room, given, all) }
    }
    fn layout_with(&self, sharing: Sharing, plan: &mut Plan, room: &mut Room, given: &Given, all: &[Made]) -> Result<Layout, Stop> {
        let largest = self.limits.largest_memory / 8 * 8;
        room.is_large = self.is_large();
        for &extent in &plan.extents {
            room.is_large |= self.extent(extent, room, given)? > u32::MAX as u64;
        }
        for table in plan.lives[0].keys().filter(|x| !matches!(x, Table::Faults(..))) {
            room.is_large |= self.size_of(table, room, given)?.0 > u32::MAX as u64;
        }
        let mut needed = vec![];
        for (made, &can_fail) in &plan.made {
            let table = Table::Made(made.clone());
            let (count, size) = self.size_of(&table, room, given)?;
            room.is_large |= count > u32::MAX as u64;
            needed.push((size, table));
            if can_fail {
                needed.extend([0, 1, 2].map(|k| (bytes(count, 64), Table::Faults(made.clone(), k))));
            }
        }
        let held = self.held(&plan.work.all, room, given)?;
        let mut numbers = given.tables.iter().map(|(&id, x)| Ok((Table::Numbers(id), self.room_for(id, x, room, given)?))).collect::<Result<Vec<_>, Stop>>()?;
        for table in plan.lives[0].keys().filter(|x| matches!(x, Table::Starts(_))) {
            numbers.push((table.clone(), self.size_of(table, room, given)?.1));
        }
        let mut constants = vec![];
        let is_apart = sharing != Sharing::Together;
        read_by(&plan.work, is_apart, &self.constants, &mut constants);
        let is_own = |table: &Table| sharing == Sharing::Nothing || matches!(table, Table::Made(made) | Table::Faults(made, _) if all.contains(made));
        let (own, others): (Vec<_>, Vec<_>) = needed.into_iter().partition(|x| is_own(&x.1));
        let lives: Vec<Life> = others.iter().map(|(bytes, table)| plan.lives[is_apart as usize].get(table).map_or(Life { bytes: *bytes, first: 0, last: 0 }, |&(first, last)| Life { bytes: *bytes, first, last })).collect();
        let there = &mut plan.places[is_apart as usize];
        if there.lives != lives {
            let (mut places, end) = places(&lives, largest);
            if self.is_wrong {
                places.fill(0);
            }
            *there = Places { lives, places, end, is_accepted: false };
        }
        let others = others.into_iter().zip(&there.places).map(|((bytes, table), &place)| (table, place, bytes)).collect();
        let shared: Vec<u64> = (0..there.end.div_ceil(largest)).map(|k| largest.min(there.end - k * largest)).collect();
        let all = own.iter().map(|x| x.0).chain(shared.iter().copied()).chain(numbers.iter().map(|x| x.1)).chain([held]).fold(0, u64::saturating_add);
        let most = constants.iter().map(|x| x.iter().map(|id| self.constants[id]).sum()).max().unwrap_or(0).saturating_add(all);
        Ok(Layout { sharing, own, others, shared, largest, numbers, held, constants, all, most })
    }

    /// Whether the check accepts this layout. The memories of the run do not overlap, so only the places in those that are
    /// shared can change the answer.
    fn is_accepted(&self, plan: &mut Plan, layout: &Layout, room: &Room, given: &Given, all: &[Made]) -> Result<bool, Stop> {
        let is_apart = layout.sharing != Sharing::Together;
        if plan.places[is_apart as usize].is_accepted {
            return Ok(true);
        }
        // The first memories are the shared ones, then there is that of what threads hold.
        let held = layout.shared.len();
        let mut at: HashMap<&Table, (usize, u64, u64)> = HashMap::new();
        for (table, place, bytes) in &layout.others {
            let start = place % layout.largest;
            at.insert(table, ((place / layout.largest) as usize, start, start + bytes));
        }
        for (k, table) in layout.own.iter().map(|x| &x.1).chain(plan.lives[0].keys().filter(|x| matches!(x, Table::Numbers(_) | Table::Kept(_) | Table::Starts(_)))).enumerate() {
            at.insert(table, (held + 1 + k, 0, self.size_of(table, room, given)?.1));
        }
        let mut threads: HashMap<*const Part, bool> = HashMap::new();
        holding(&plan.work.all, &mut threads);
        let places = |table: &Table| at[table];
        let of_threads = |part: &Part| threads[&(part as *const Part)].then_some(check::Table { name: 0, memory: held, start: 0, end: layout.held });
        let mut moments = Moments::new(&places, &of_threads);
        moments.is_together = !is_apart;
        moments.tell(&plan.items);
        let results: Vec<Table> = all.iter().flat_map(|made| [Table::Made(made.clone())].into_iter().chain((0..3).filter(|_| plan.made[made]).map(|k| Table::Faults(made.clone(), k)))).collect();
        moments.end(&results);
        let is_accepted = accepts(&moments.all, &moments.given, &moments.claims());
        plan.places[is_apart as usize].is_accepted = is_accepted;
        Ok(is_accepted)
    }
}
