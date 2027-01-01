//! Compares a kernel that the software gives with the basic operations (ADR 0069).

use crate::public_api::{device::share, hardware::Kind};
use std::{collections::HashMap, sync::Arc};
use crate::kernel_selection::requests::Failure;
use crate::kernel_selection::fastest_plan::cases::{ASKED, Case, Draw, Random, Work, candidates, case, encoded, limit, read_back, shown_values};
use crate::kernel_selection::fastest_plan::kernels::Compiled;
use crate::hardware::memory::Counted;
use crate::kernel_selection::fastest_plan::planner::{Given, Origin, Stop, To};
use crate::hardware::run::Sequential;
use trognon_user_program::{Id, Program, Writing};
use trognon_reference::{limit::near, run::{Patience, Reference}};

pub enum Compared {
    /// How many times both gave the same results.
    Right(usize),
    /// Where it is wrong.
    Wrong(String),
    /// Why nothing could be compared.
    Not(String),
}

/// How many cases each choice of the settings has: small sizes, a large one, and the same with numbers that are often equal.
const CASES: u64 = 4;
/// Enough to follow the errors in cases as small as those.
const PATIENCE: Patience = Patience { bits: 512, depth: 3_000 };

/// What to say of a code that lacks this function.
pub fn no_function(name: &str) -> String {
    if name == "give" {
        return "its code to be joined does not leave the function give empty, which takes the address of the result, a place in it and the number there".into();
    }
    format!("its code has no function named {name}. There has to be one for each choice of the settings: the name of the kernel, then each setting, with _ between them")
}

pub fn compare(kernel: &Arc<Compiled>, kind: &Kind) -> Compared {
    match try_all(kernel, kind) {
        Ok(found) => found,
        Err(Stop::Hardware(Failure::NoDevice)) => Compared::Not(format!("this machine has no {} hardware", kind.name)),
        Err(Stop::Hardware(Failure::Lacks(what))) => Compared::Not(format!("the hardware lacks {what}")),
        Err(stop) => Compared::Not(format!("the hardware did not finish the basic operations: {stop:?}")),
    }
}

/// Fails only when the basic operations do.
/// The maths of this kernel, and a table that reads each number of its result, so that this one can receive them.
fn followed(kernel: &Compiled) -> Option<(Program, Id)> {
    let what = &kernel.known.what;
    let mut w = Writing::after(&what.program);
    let number = w.read(what.results[0].all, &what.results[0].along);
    let next = w.for_all(number, &what.results[0].along);
    Some((w.end().ok()?, next))
}

fn try_all(kernel: &Arc<Compiled>, kind: &Kind) -> Result<Compared, Stop> {
    let (of, what) = (&kernel.known.of, &kernel.known.what);
    let Some((program, next)) = followed(kernel) else { return Ok(Compared::Not("nothing can read its result".into())) };
    let machine = || -> Result<Sequential, Stop> {
        let on = (kind.open)(0)?;
        let longest = on.longest();
        Sequential::new(program.clone(), Box::new(Counted::new(on, share(0))), longest, &HashMap::new())
    };
    // Each one has its own memory, so a kernel that writes nothing cannot give what the other one wrote.
    let (mut base, mut other) = (machine()?, machine()?);
    if !other.use_alone(kernel) {
        return Ok(Compared::Not("no plan can use such a kernel yet, because it changes a table, gives several or gives one in another order".into()));
    }
    let result = &what.results[0];
    let wanted = [result.all];
    let work = Work::new(what);
    let set = of.tables[&result.table].set;
    let (mut compared, mut lacks) = (0, None);
    'settings: for (setting, chosen) in kernel.settings.iter().enumerate() {
        for (draw, rank) in [Draw::Usual, Draw::Near].into_iter().flat_map(|x| (0..CASES).map(move |rank| (x, rank))) {
            let mut random = Random(((draw as u64) << 32 | (setting as u64 * CASES + rank + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            'values: for values in candidates(of, what, &work, chosen, rank, draw, &mut random) {
                let Some(case) = case(of, what, &values, draw, rank == 2, &mut random) else { continue };
                let given = given(kernel, &case);
                // It comes first, because it says when these sizes ask for a place outside of a table.
                let right = match base.run_with(&given, &wanted, &vec![]) {
                    Ok(x) => read_back(set, &x[0]),
                    Err(Stop::Outside(_)) => continue,
                    Err(stop) => return Err(stop),
                };
                // The code that writes its result, and the one that gives it to what comes next.
                for (to, wanted) in [(To::Table, wanted), (To::Next, [next])].into_iter().take(1 + kernel.joined.is_some() as usize) {
                    let origin = Origin::Kernel { rank: 0, setting: setting as u32 + 1, to };
                    let found = match other.run_with(&given, &wanted, &vec![(result.all, origin)]) {
                        Ok(x) => read_back(set, &x[0]),
                        Err(Stop::Unfit(_)) => continue 'values,
                        // The kernel then serves alone.
                        Err(Stop::NotYet(_) | Stop::Hardware(Failure::Lacks(_))) if to == To::Next => break,
                        Err(Stop::Hardware(Failure::Lacks(what))) => {
                            lacks = Some(what);
                            continue 'settings;
                        }
                        Err(Stop::Hardware(Failure::NoFunction(name))) => return Ok(Compared::Wrong(no_function(&name))),
                        Err(stop) => return Ok(Compared::Wrong(format!("it does not run: {stop:?} (with {})", shown_values(of, &values)))),
                    };
                    match wrong(kernel, kind, &case, &right, &found) {
                        None => continue 'values,
                        Some(Some(why)) => return Ok(Compared::Wrong(if to == To::Table { why } else { format!("when something is joined to it, {why}") })),
                        Some(None) => compared += 1,
                    }
                }
                break;
            }
        }
    }
    Ok(match (compared, lacks) {
        (0, Some(what)) => Compared::Not(format!("the hardware lacks {what}")),
        (0, None) => Compared::Not("no small sizes were found that it accepts".into()),
        _ => Compared::Right(compared),
    })
}

/// What a run of the maths of this kernel gives.
fn given(kernel: &Compiled, case: &Case) -> Given {
    let (of, what) = (&kernel.known.of, &kernel.known.what);
    let mut given = Given::default();
    given.sizes.extend(what.sizes.iter().map(|(name, id)| (*id, case.values[name] as u32)));
    given.sizes.insert(what.asked.0, case.asked.len() as u32);
    given.tables.extend(what.tables.iter().map(|(name, id)| (*id, encoded(of.tables[name].set, &case.tables[name]))));
    given.tables.insert(what.asked.1, case.asked.iter().flatten().flat_map(|x| (*x as u32).to_le_bytes()).collect());
    given
}

/// The first place where both differ by more than what is allowed for the one plus what is allowed for the other (ADR 0056).
/// None when nobody can say how much is allowed.
fn wrong(kernel: &Compiled, kind: &Kind, case: &Case, right: &[f64], found: &[f64]) -> Option<Option<String>> {
    let (of, what) = (&kernel.known.of, &kernel.known.what);
    let result = &what.results[0];
    let distance = |k: usize| if right[k].is_nan() && found[k].is_nan() || right[k] == found[k] { 0.0 } else { (right[k] - found[k]).abs() };
    let mut others: Vec<usize> = (0..right.len()).filter(|k| distance(*k) != 0.0).collect();
    if others.is_empty() {
        return Some(None);
    }
    // The reference is slow, so it looks at those that are the farthest from each other. What is not a number comes first.
    others.sort_by(|a, b| distance(*b).total_cmp(&distance(*a)));
    others.truncate(ASKED as usize);
    let sizes: Vec<u64> = result.along.iter().map(|x| limit(of, what, &case.values, *x)).collect();
    let row = |rank: &usize| -> Vec<u64> {
        let mut rest = *rank as u64;
        let mut at: Vec<(Id, u64)> = result.along.iter().zip(&sizes).rev().map(|(id, size)| (*id, (rest % size, rest /= size).0)).collect();
        at.reverse();
        what.each.iter().map(|x| at.iter().find(|y| y.0 == x.1).map_or(0, |y| y.1)).collect()
    };
    let asked: Vec<Vec<u64>> = others.iter().map(row).collect();
    let mut given: HashMap<Id, Vec<f64>> = what.sizes.iter().map(|(name, id)| (*id, vec![case.values[name] as f64])).collect();
    given.extend(what.tables.iter().map(|(name, id)| (*id, case.tables[name].clone())));
    given.insert(what.asked.0, vec![asked.len() as f64]);
    given.insert(what.asked.1, asked.iter().flatten().map(|x| *x as f64).collect());
    let wanted = if result.some.is_empty() { [result.all].into_iter().chain(result.at.iter().copied()).collect() } else { result.some.clone() };
    let exact = Reference::new(&what.program, kind.errors, PATIENCE, HashMap::new()).run(&given, &wanted).ok()?;
    let is_wrong = |k: usize| {
        let allowed = exact[0].errors[k];
        let is_anything = allowed.error == f64::INFINITY || allowed.infinity || allowed.minus_infinity;
        // Written so that what is not a number is wrong.
        !is_anything && !(distance(others[k]) <= 2.0 * allowed.error)
    };
    let Some(k) = (0..others.len()).find(|k| is_wrong(*k)) else { return Some(None) };
    let at: Vec<u64> = exact[1..].iter().map(|x| near(&x.numbers[k]) as u64).collect();
    let (table, rank) = (&result.table, others[k]);
    Some(Some(format!("{table} at {at:?} is {} and the basic operations give {} (with {})", found[rank], right[rank], shown_values(of, &case.values))))
}
