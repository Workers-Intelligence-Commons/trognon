//! The check accepts the plans that Trognon makes, and refuses those with a deliberate mistake (ADR 0063).

use std::{cell::RefCell, collections::HashMap};
use trognon::runtime::assembler::parts::{Item, Kernels, Made, Part, Parts, Table, Written};
use trognon::runtime::plan::{
    check::{Moment, Table as Place, accepts},
    moments::Moments,
};
use trognon_tests::{
    Random,
    author::{asked, written},
};

type Where = (usize, u64, u64);

fn is_accepted(items: &[Item], wanted: &Made, at: &dyn Fn(&Table) -> Where) -> bool {
    let nobody = |_: &Part| None::<Place>;
    let mut moments = Moments::new(at, &nobody);
    moments.tell(items);
    moments.end(&[Table::Made(wanted.clone())]);
    accepts(&moments.all, &moments.given, &moments.claims())
}

/// Whether the plan is accepted when the parts that do not need each other run together, how many of its groups have several
/// parts, and how many wrong groups were refused.
fn together(items: &[Item], wanted: &Made, at: &dyn Fn(&Table) -> Where) -> (bool, usize, usize) {
    let nobody = |_: &Part| None::<Place>;
    let mut moments = Moments::new(at, &nobody);
    moments.is_together = true;
    moments.tell(items);
    moments.end(&[Table::Made(wanted.clone())]);
    let (given, claims) = (std::mem::take(&mut moments.given), moments.claims());
    let is_right = accepts(&moments.all, &given, &claims);
    let wide = moments.all.iter().filter(|x| matches!(x, Moment::Together(parts) if parts.len() > 1)).count();
    // A part that reads what a part before it writes joins its group.
    let mut refused = 0;
    for k in 1..moments.all.len() {
        let [Moment::Together(before), Moment::Together(after)] = &mut moments.all[k - 1..=k] else { continue };
        let Some(j) = after.iter().position(|part| part.reads.iter().any(|x| before.iter().flat_map(|x| &x.writes).any(|y| y.name == x.name))) else { continue };
        before.push(after.remove(j));
        assert!(!accepts(&moments.all, &given, &claims), "a part runs beside the one that it needs, and the plan is accepted");
        let [Moment::Together(before), Moment::Together(after)] = &mut moments.all[k - 1..=k] else { unreachable!("they were just there") };
        after.insert(j, before.pop().expect("it was just added"));
        refused += 1;
    }
    (is_right, wide, refused)
}

fn reads(item: &Item, table: &Table) -> bool {
    match item {
        Item::Part(part) => part.tables.contains(table) && Table::Made(part.makes.clone()) != *table,
        Item::Steps(steps) => steps.starts.iter().chain(&steps.nexts).any(|x| reads(x, table)),
    }
}
fn makes(item: &Item) -> Option<Table> {
    if let Item::Part(part) = item { Some(Table::Made(part.makes.clone())) } else { None }
}

#[test]
fn right_plans_are_accepted_and_wrong_ones_refused() {
    let (first, count) = asked();
    let (mut right, mut without, mut late, mut over) = (0, 0, 0, 0);
    let (mut wide, mut beside) = (0, 0);
    for seed in first..first + count {
        let Some((p, wanted, ..)) = written(seed) else { continue };
        let mut random = Random(seed + 4);
        let ways: Vec<bool> = p.ids().map(|_| random.below(2) == 0).collect();
        let is_stored = |id: trognon_program::Id, _| ways[id.at()];
        let wanted = Made::Whole(wanted);
        let mut nothing = Written::default();
        let Ok(Parts { items, .. }) = Parts::new(&p, std::slice::from_ref(&wanted), &is_stored, Kernels::NONE, &mut nothing) else { continue };
        // Each table in a memory of its own.
        let known = RefCell::new(HashMap::<Table, usize>::new());
        let apart = |table: &Table| {
            let mut known = known.borrow_mut();
            let next = known.len();
            (*known.entry(table.clone()).or_insert(next), 0, 64)
        };
        assert!(is_accepted(&items, &wanted, &apart), "program {seed}: a right plan is refused");
        right += 1;
        let (is_right, groups, refused) = together(&items, &wanted, &apart);
        assert!(is_right, "program {seed}: a right plan with parts that run together is refused");
        (wide, beside) = (wide + groups, beside + refused);
        for (k, item) in items.iter().enumerate() {
            let Some(table) = makes(item) else { continue };
            let Some(reader) = (k + 1..items.len()).find(|&j| reads(&items[j], &table)) else { continue };
            let mut wrong = items.clone();
            wrong.remove(k);
            assert!(!is_accepted(&wrong, &wanted, &apart), "program {seed}: nobody writes {table:?} and the plan is accepted");
            without += 1;
            let mut wrong = items.clone();
            let moved = wrong.remove(k);
            wrong.insert(reader, moved);
            assert!(!is_accepted(&wrong, &wanted, &apart), "program {seed}: {table:?} is read before it is written and the plan is accepted");
            late += 1;
            // Something that is made in between sits on its last bytes.
            for other in items[k + 1..reader].iter().filter_map(makes) {
                let on = |x: &Table| if *x == other { let (memory, ..) = apart(&table); (memory, 56, 120) } else { apart(x) };
                assert!(!is_accepted(&items, &wanted, &on), "program {seed}: {other:?} is written over {table:?} and the plan is accepted");
                over += 1;
            }
        }
    }
    println!("{right} plans accepted, refused: {without} without a part, {late} in a wrong order, {over} with a table over another one, {beside} with a part beside the one it needs; {wide} groups of several parts");
    assert!(count < 1000 || without > 100 && late > 100 && over > 20 && wide > 20 && beside > 100, "the plans are not varied enough");
}
