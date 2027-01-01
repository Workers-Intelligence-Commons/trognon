//! Says to the check what a plan does, and what it claims. A mistake here makes the check refuse a plan, or describes
//! another plan than the one that runs. So the names and the places are those that the run uses.

use crate::kernel_selection::fastest_plan::check::{Claim, Moment, Part, Table as Place};
use crate::kernel_selection::fastest_plan::groups::{groups, is_step, is_written, one_by_one};
use std::collections::HashMap;
use crate::kernel_selection::basic_operations::parts::{self, Item, Table};

/// A plan being told.
pub struct Moments<'a> {
    /// Where each table sits: a memory, the first byte and the one after the last.
    pub places: &'a dyn Fn(&Table) -> (usize, u64, u64),
    /// Where the threads of a part hold what they need after a launch, when they do.
    pub held: &'a dyn Fn(&parts::Part) -> Option<Place>,
    /// Whether the parts that do not need each other run together.
    pub is_together: bool,
    pub all: Vec<Moment>,
    pub given: Vec<Place>,
    names: HashMap<Table, usize>,
    /// From which moment each table is there, and until which one it is read.
    lives: HashMap<usize, Claim>,
}

impl<'a> Moments<'a> {
    pub fn new(places: &'a dyn Fn(&Table) -> (usize, u64, u64), held: &'a dyn Fn(&parts::Part) -> Option<Place>) -> Moments<'a> {
        Moments { places, held, is_together: false, all: vec![], given: vec![], names: HashMap::new(), lives: HashMap::new() }
    }

    fn place(&mut self, table: &Table) -> Place {
        // The name 0 is for what threads hold.
        let next = self.names.len() + 1;
        let name = *self.names.entry(table.clone()).or_insert(next);
        let (memory, start, end) = (self.places)(table);
        Place { name, memory, start, end }
    }

    fn read(&mut self, table: &Table) -> Place {
        let place = self.place(table);
        let is_given = matches!(table, Table::Numbers(_) | Table::Kept(_) | Table::Starts(_));
        let now = self.all.len();
        if is_given && !self.lives.contains_key(&place.name) {
            self.given.push(place);
            self.lives.insert(place.name, Claim { table: place, first: 0, last: now });
        }
        if let Some(life) = self.lives.get_mut(&place.name) {
            life.last = life.last.max(now);
        }
        place
    }

    pub fn tell(&mut self, items: &[Item]) {
        let held = self.held;
        let order = if self.is_together { groups(items, &|part| held(part).is_some()) } else { one_by_one(items.len()) };
        for group in order {
            match &items[group[0]] {
                Item::Part(_) => {
                    let parts: Vec<&parts::Part> = group.iter().filter_map(|&k| if let Item::Part(part) = &items[k] { Some(&**part) } else { None }).collect();
                    self.parts(&parts);
                }
                Item::Steps(steps) => {
                    self.tell(&steps.starts);
                    let start = self.all.len();
                    // There can be no step at all.
                    self.all.push(Moment::Jump(0));
                    self.tell(&steps.nexts);
                    let end = self.all.len();
                    self.all.push(Moment::Jump(start + 1));
                    self.all[start] = Moment::Jump(end + 1);
                    // What a step reads and does not make has to stay for the next steps.
                    for life in self.lives.values_mut().filter(|x| x.first <= start && x.last > start) {
                        life.last = end;
                    }
                }
            }
        }
    }

    fn parts(&mut self, all: &[&parts::Part]) {
        let told = all.iter().map(|part| self.part(part)).collect();
        self.all.push(Moment::Together(told));
        let now = self.all.len();
        for part in all {
            for table in part.tables.iter().filter(|x| is_written(part, x)) {
                let place = self.place(table);
                self.lives.entry(place.name).or_insert(Claim { table: place, first: now, last: now });
            }
        }
    }

    fn part(&mut self, part: &parts::Part) -> Part {
        let mut told = Part { reads: vec![], writes: vec![] };
        for table in &part.tables {
            if is_written(part, table) {
                let place = self.place(table);
                told.writes.push(place);
                // A step after the first one reads what the steps before it wrote in the same table.
                if is_step(part) && self.lives.contains_key(&place.name) {
                    told.reads.push(self.read(table));
                }
            } else {
                told.reads.push(self.read(table));
            }
        }
        told.writes.extend((self.held)(part));
        told
    }

    /// What is read when all the parts are done.
    pub fn end(&mut self, results: &[Table]) {
        let reads = results.iter().map(|x| self.read(x)).collect();
        self.all.push(Moment::Together(vec![Part { reads, writes: vec![] }]));
    }

    pub fn claims(&self) -> Vec<Claim> {
        self.lives.values().copied().collect()
    }
}
