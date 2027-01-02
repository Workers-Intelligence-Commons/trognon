//! The check accepts the plans that Trognon makes, and refuses those with a deliberate mistake (ADR 0063).

use std::{cell::RefCell, collections::HashMap};
use trognon::kernel_selection::basic_operations::{Given, Line, Var};
use trognon::kernel_selection::basic_operations::long::cuts;
use trognon::kernel_selection::basic_operations::parts::{Does, Item, Origin, Origins, Made, Part, Parts, Table, Written, To};
use trognon::kernel_selection::fastest_plan::check::{Moment, Table as Place, accepts};
use trognon::kernel_selection::fastest_plan::moments::Moments;
use trognon_user_program::{Inside, Format, One, Range, Set, Two, Writing};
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

/// A plan takes again what the plans before it wrote. It is then the same as when it is written from nothing, and a plan that is
/// refused from nothing is refused there too.
#[test]
fn what_was_written_before_changes_no_plan() {
    let (first, count) = asked();
    let (mut same, mut refused) = (0, 0);
    for seed in first..first + count {
        let Some((p, wanted, ..)) = written(seed) else { continue };
        let mut random = Random(seed + 9);
        let mut before = Written::default();
        for _ in 0..6 {
            let mut ways: Vec<Origin> = p.ids().map(|_| if random.below(2) == 0 { Origin::Table } else { Origin::Again }).collect();
            // A kernel gives this one to what comes next, and nothing comes next, so it has no table and the plan cannot be.
            if random.below(3) == 0 {
                ways[wanted.at()] = Origin::Kernel { rank: 0, setting: 1, to: To::Next };
            }
            let chosen = |id: trognon_user_program::Id| Some(ways[id.at()]);
            let plan = |from: &mut Written| Parts::new(&p, &[Made::Whole(wanted)], Origins { chosen: &chosen, ..Origins::FIRST }, from).map(|x| format!("{:?}", x.items)).ok();
            let (alone, after) = (plan(&mut Written::default()), plan(&mut before));
            assert!(alone == after, "program {seed}: a plan is {} because of those before it", if alone.is_some() == after.is_some() { "another one" } else if alone.is_some() { "refused" } else { "accepted" });
            *if alone.is_some() { &mut same } else { &mut refused } += 1;
        }
    }
    println!("{same} plans are the same, and {refused} are refused both times");
    assert!(same > count as usize && refused > count as usize, "the plans are not varied enough: {same}, {refused}");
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
        let chosen = |id: trognon_user_program::Id| Some(if ways[id.at()] { Origin::Table } else { Origin::Again });
        let origins = Origins { chosen: &chosen, ..Origins::FIRST };
        let wanted = Made::Whole(wanted);
        let mut nothing = Written::default();
        let Ok(Parts { items, .. }) = Parts::new(&p, std::slice::from_ref(&wanted), origins, &mut nothing) else { continue };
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

/// y(i) = a long calculation from a(i + 3) where i + 3 is inside of a, and 0 elsewhere. Gives whether each part that reads a
/// looks at its places.
fn looks_at_its_places(most: Option<usize>) -> Vec<bool> {
    let mut w = Writing::new();
    let [count, three, zero] = [8.0, 3.0, 0.0].map(|x| w.number(x));
    let a = w.given(Set::Real(Format::Real32), &[count]);
    let i = w.within(count);
    let place = w.two(Two::Add, i, three);
    let is_inside = w.two(Two::Less, place, count);
    let mut x = w.read(a, &[place]);
    for _ in 0..8 {
        x = w.one(One::Exp, x);
    }
    let value = w.choose(is_inside, x, zero);
    let result = w.for_all(value, &[i]);
    let p = w.end().unwrap();
    let mut written = Written::default();
    written.cuts = most.map(|most| cuts(&p, most)).unwrap_or_default();
    let origins = Origins { has_table: |counts| counts.is_written, ..Origins::FIRST };
    let parts = Parts::new(&p, &[Made::Whole(result)], origins, &mut written).unwrap_or_else(|_| panic!("it can be written"));
    let parts = parts.items.iter().map(|x| if let Item::Part(part) = x { part } else { panic!("there is no recursion") });
    let reads = parts.filter(|x| x.tables.contains(&Table::Numbers(a)));
    reads.map(|x| x.tables.iter().any(|x| matches!(x, Table::Faults(..)))).collect()
}

/// A condition says that a place is inside only where the condition is around it. A code that is cut is made without it (ADR 0053).
#[test]
fn a_table_that_is_made_without_a_condition_looks_at_its_places() {
    assert_eq!(looks_at_its_places(None), [false], "the condition is enough");
    assert_eq!(looks_at_its_places(Some(3)), [true], "nothing says that the place is inside");
}

const THREADS: usize = 32;

/// One thread on the processor, for codes with whole numbers and no loop. Each table that is read holds only `holds`.
struct Thread {
    number: f64,
    holds: f64,
    held: HashMap<Var, f64>,
    /// Each read: the table, then the place.
    reads: Vec<(usize, f64)>,
    is_outside: bool,
}
impl Thread {
    fn value(&self, x: Given) -> f64 {
        match x {
            Given::Var(x) => self.held[&x],
            Given::Real(x) => x as f64,
            Given::Natural(x) => x as f64,
            Given::Wide(x) => x,
        }
    }
    fn run(&mut self, lines: &[Line]) {
        // Naturals have 32 bits, so what is under 0 comes back from above.
        let natural = |x: f64| x.rem_euclid(2f64.powi(32));
        for line in lines {
            match line {
                Line::Call { piece, given, to } => {
                    let given: Vec<f64> = given.iter().map(|&x| self.value(x)).collect();
                    let x = match piece.as_str() {
                        "thread" => self.number,
                        "count" => THREADS as f64,
                        "table" => given[0],
                        // Only the fault asks for a size here, to say which step failed.
                        "size" => 1.0,
                        "write_natural" => 0.0,
                        // The fault is kept beside the result: the step, the place and the size. They are 0 when all went well.
                        "write_wide" => {
                            self.is_outside |= given[2] != 0.0;
                            0.0
                        }
                        "add_natural" => natural(given[0] + given[1]),
                        "subtract_natural" => natural(given[0] - given[1]),
                        "add_wide" => given[0] + given[1],
                        "subtract_wide" => given[0] - given[1],
                        "less_natural" | "less_wide" => (given[0] < given[1]) as u8 as f64,
                        "is_not_zero_wide" => (given[0] != 0.0) as u8 as f64,
                        "wide_of_natural" | "natural_of_wide" => given[0],
                        "read_natural" => {
                            self.reads.push((given[0] as usize, given[1]));
                            self.holds
                        }
                        _ => unreachable!("{piece}"),
                    };
                    if let Some(to) = to {
                        self.held.insert(*to, x);
                    }
                }
                Line::Set { to, from } => {
                    let x = self.value(*from);
                    self.held.insert(*to, x);
                }
                Line::Repeat { .. } => unreachable!("there is no recursion"),
                Line::If { condition, yes, no } => self.run(if self.value(*condition) != 0.0 { yes } else { no }),
            }
        }
    }
}

/// y(i) = a(b(i) − 3), where b has 4 numbers that are all 3, and i goes further. A thread that reads outside of b goes on until
/// its end, and what it calculates from there is no place outside of a either (ADR 0053).
#[test]
fn a_thread_that_failed_still_reads_inside() {
    const SIZES: [f64; 2] = [4.0, 8.0];
    let mut w = Writing::new();
    let [count, four, eight, three] = [THREADS as f64, SIZES[0], SIZES[1], 3.0].map(|x| w.number(x));
    let (b, a) = (w.constant(Set::Natural, &[four]), w.given(Set::Natural, &[eight]));
    w.holds(b, Range::new(3.0, 3.0));
    let i = w.within(count);
    let place = w.read(b, &[i]);
    let place = w.two(Two::Subtract, place, three);
    let read = w.read(a, &[place]);
    let result = w.for_all(read, &[i]);
    let p = w.end().unwrap();
    assert!(!p.inside(read).contains(&Inside::Unsure), "nobody looks at the second place, so this test sees something");
    let mut written = Written::default();
    let parts = Parts::new(&p, &[Made::Whole(result)], Origins { has_table: |_| false, ..Origins::FIRST }, &mut written).unwrap_or_else(|_| panic!("it can be written"));
    let [Item::Part(part)] = &parts.items[..] else { panic!("one part makes it") };
    let Does::Code(code) = &part.does else { panic!("there is no kernel") };
    for number in 0..THREADS {
        let mut thread = Thread { number: number as f64, holds: 3.0, held: HashMap::new(), reads: vec![], is_outside: false };
        thread.run(&code.lines);
        for (table, place) in thread.reads {
            let size = SIZES[[b, a].iter().position(|&x| part.tables[table] == Table::Numbers(x)).expect("it reads a or b")];
            assert!(place < size, "thread {number} reads the place {place} of a table of {size} numbers");
        }
        assert_eq!(thread.is_outside, number >= 4, "thread {number}");
    }
}
