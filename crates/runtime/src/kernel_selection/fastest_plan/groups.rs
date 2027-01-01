//! Which parts can run at the same time, because none of them writes what another one reads or writes (ADR 0063).

use std::collections::HashMap;
use crate::kernel_selection::basic_operations::parts::{Item, Made, Part, Table};

/// Whether this part writes this table.
pub fn is_written(part: &Part, table: &Table) -> bool {
    matches!(table, Table::Made(made) | Table::Faults(made, _) if *made == part.makes)
}

fn uses<'a>(item: &'a Item, all: &mut Vec<(&'a Table, bool)>) {
    match item {
        Item::Part(part) => all.extend(part.tables.iter().map(|x| (x, is_written(part, x)))),
        Item::Steps(steps) => steps.starts.iter().chain(&steps.nexts).for_each(|x| uses(x, all)),
    }
}

/// The ranks of the items, in groups that run one after the other. What needs another item, or changes what it reads, is in
/// a later group. A recursion is alone in its group, and so is a part when `is_alone` says so.
pub fn groups(items: &[Item], is_alone: &dyn Fn(&Part) -> bool) -> Vec<Vec<usize>> {
    // The first level after the items that write a table, and after those that use it.
    let mut after: HashMap<&Table, (usize, usize)> = HashMap::new();
    let mut levels: Vec<Vec<usize>> = vec![];
    for (k, item) in items.iter().enumerate() {
        let mut all = vec![];
        uses(item, &mut all);
        let level = all.iter().filter_map(|(table, writes)| after.get(table).map(|x| if *writes { x.1 } else { x.0 })).max().unwrap_or(0);
        for (table, writes) in all {
            let known = after.entry(table).or_default();
            known.1 = known.1.max(level + 1);
            if writes {
                known.0 = known.0.max(level + 1);
            }
        }
        if levels.len() == level {
            levels.push(vec![]);
        }
        levels[level].push(k);
    }
    let mut found = vec![];
    for level in levels {
        let (alone, together): (Vec<usize>, Vec<usize>) = level.into_iter().partition(|&k| match &items[k] {
            Item::Part(part) => is_alone(part),
            Item::Steps(_) => true,
        });
        found.extend(alone.into_iter().map(|k| vec![k]));
        found.extend((!together.is_empty()).then_some(together));
    }
    found
}

/// Each item after the one before it.
pub fn one_by_one(count: usize) -> Vec<Vec<usize>> {
    (0..count).map(|k| vec![k]).collect()
}

/// Whether this part runs once for each step of a recursion, and adds each time to the same table.
pub fn is_step(part: &Part) -> bool {
    matches!(part.makes, Made::Steps { .. })
}
