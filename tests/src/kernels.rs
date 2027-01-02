//! The tests of a kernel (ADR 0073). They read its description and choose the sizes by themselves, so they serve for any
//! kernel.

use crate::{
    Random,
    author::{PATIENCE, shown},
    shared_out,
    solver::{likely, solve},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};
use trognon::kernel_selection::basic_operations::{Code, Given, Line, Type};
use trognon::kernel_selection::kernel_descriptions::{Description, Values, What, Way, sizes::size};
use trognon::kernel_selection::trees::Tree;
use trognon::kernel_selection::requests::{After, Failure as Refusal, KernelWork, Launch, Memory, Prepared, Threads};
use trognon::hardware::backend::{Backend, Kernel};
use trognon::kernel_selection::fastest_plan::cases::{Draw, WHOLE, Work, candidates, case, encoded, limit, read_back, shown_values};
pub use trognon::kernel_selection::fastest_plan::cases::{Case, Tables};
use trognon_user_program::{Format, Id, Set};
use trognon_reference::{
    limit::{Error, Hardware, What as Operation},
    run::{Failure, Reference},
};

/// Calculates in 32 bits. No hardware runs here, so this only says how far a number can be from the exact one.
pub struct Float;
impl Hardware for Float {
    fn error(&self, _: Operation, format: Format, _: f64) -> Error {
        Error { relative: 2f64.powi(1 - format.digits() as i32), absolute: 2f64.powi(-149) }
    }
}

/// How many random cases of each kind each choice of the settings has.
const CASES: u64 = 4;
/// How many times all of this is done again when a choice of the settings has no case.
const ROUNDS: u64 = 32;
/// A kernel with few settings still has as many cases as this.
const LEAST: u64 = 64;

/// What the right results are, or None when these sizes ask for a place outside of a table.
struct Right<'a> {
    of: &'a Description,
    what: &'a What,
    case: &'a Case,
}
impl Right<'_> {
    /// Compares every number with the right one, and gives the first wrong place of each table.
    fn compare(&self, hardware: &(dyn Hardware + Sync), found: &Tables) -> Option<Vec<String>> {
        let p = &self.what.program;
        let sizes = self.what.sizes.iter().map(|(name, id)| (*id, vec![self.case.values[name] as f64]));
        let asked = [(self.what.asked.0, vec![self.case.asked.len() as f64]), (self.what.asked.1, self.case.asked.iter().flatten().map(|x| *x as f64).collect())];
        let given: HashMap<Id, Vec<f64>> = sizes.chain(asked).chain(self.what.tables.iter().map(|(name, id)| (*id, self.case.tables[name].clone()))).collect();
        let mut wrong = vec![];
        for result in &self.what.results {
            let many = result.along.iter().map(|x| limit(self.of, self.what, &self.case.values, *x)).fold(1, u64::saturating_mul);
            let is_whole = many <= WHOLE;
            let wanted: Vec<Id> = if is_whole { [result.all].into_iter().chain(result.at.iter().copied()).collect() } else { result.some.clone() };
            let right = match Reference::new(p, hardware, PATIENCE, HashMap::new()).run(&given, &wanted) {
                Ok(x) => x,
                Err(Failure::Outside(_) | Failure::Undecided(_)) => return None,
                Err(x) => panic!("{}: the reference does not end: {x:?}", self.of.kernel),
            };
            let table = &self.of.tables[&result.table];
            let sizes: Vec<u64> = table.sizes.iter().map(|x| size(x, &self.case.values).expect("the case has them")).collect();
            let mut left: BTreeSet<usize> = (0..found[&result.table].len()).collect();
            let mut say = |rank: usize, right: f64| {
                let mut rest = rank as u64;
                let mut at: Vec<u64> = sizes.iter().rev().map(|x| (rest % x, rest /= x).0).collect();
                at.reverse();
                wrong.push(format!("{} at {at:?} is {} and the right result is {right}", result.table, found[&result.table][rank]));
            };
            let mut is_wrong = false;
            for k in 0..right[0].numbers.len() {
                let places = right[1..].iter().map(|x| shown(&x.numbers[k]) as u64);
                let rank = places.zip(&sizes).try_fold(0, |all, (at, size)| (at < *size).then_some(all * size + at))? as usize;
                left.remove(&rank);
                if !is_wrong && !right[0].accepts(k, found[&result.table][rank]) {
                    say(rank, shown(&right[0].numbers[k]));
                    is_wrong = true;
                }
            }
            // What the description does not speak of has to stay.
            if table.way == Way::Change && !is_wrong && is_whole {
                let old = &self.case.tables[&result.table];
                if let Some(&k) = left.iter().find(|k| found[&result.table][**k] != old[**k]) {
                    say(k, old[k]);
                }
            }
        }
        Some(wrong)
    }
}

/// Which cases every choice of the settings has to have.
#[derive(Clone, Copy, PartialEq)]
pub enum Reaching {
    /// The usual ones alone.
    Usual,
    /// Those near and far from what the kernel accepts too, because some kernels accept few of the usual ones, or none.
    Every,
}

/// Sizes and numbers for which what the kernel calculates exists: those where the solver says that a mistake is likely, then random
/// ones, for every choice of the settings. It fails with the choices that no sizes suit.
pub fn cases(of: &Description, seed: u64, reaching: Reaching) -> Result<Vec<Case>, Vec<String>> {
    let what = of.what(u32::MAX).expect("the description was read");
    let work = Work::new(&what);
    let choices = of.choices();
    let mut all: Vec<Case> = vec![];
    let mut is_found = vec![false; choices.len()];
    for (k, chosen) in choices.iter().enumerate() {
        let likely = likely(of, &what, chosen);
        // Random numbers once, then numbers that are often equal.
        let found = shared_out(0..likely.len() as u64 * 2, |j| {
            let random = &mut Random((seed << 40 | 1 << 39 | (k as u64) << 24 | j).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            case(of, &what, &likely[j as usize / 2], Draw::Near, j % 2 == 1, random).filter(|x| exists(of, &what, x))
        });
        all.extend(found.into_iter().flatten());
    }
    let mut usual = 0;
    for round in 0..ROUNDS {
        // Every kind of case has its own numbers, so none takes the place of another.
        for draw in [Draw::Usual, Draw::Near, Draw::Far] {
            // It takes the longest, so it waits until the others have found enough cases or had the time to.
            if draw == Draw::Far && (all.len() as u64) < LEAST && round < LEAST / CASES {
                continue;
            }
            let of_it = (draw as u64) << 24;
            let found = shared_out(0..choices.len() as u64 * CASES, |k| {
                let random = &mut Random((seed << 40 | round << 32 | of_it | k).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                let sizes = candidates(of, &what, &work, &choices[(k / CASES) as usize], round * CASES + k % CASES, draw, random);
                sizes.iter().find_map(|x| case(of, &what, x, draw, k % CASES == 2, random).filter(|x| exists(of, &what, x)))
            });
            for (k, case) in found.into_iter().enumerate().filter_map(|(k, x)| Some((k, x?))) {
                all.push(case);
                usual += u64::from(draw == Draw::Usual);
                is_found[k / CASES as usize] |= draw == Draw::Usual || reaching == Reaching::Every;
            }
        }
        if usual >= LEAST && is_found.iter().all(|x| *x) {
            break;
        }
    }
    let missing: Vec<String> = choices.iter().zip(&is_found).filter(|x| !x.1).map(|x| format!("no sizes were found that the kernel accepts with {:?}", x.0)).collect();
    if missing.is_empty() { Ok(all) } else { Err(missing) }
}
/// Whether what the kernel calculates exists for this case: a number of a table can ask for a place that is not there.
fn exists(of: &Description, what: &What, case: &Case) -> bool {
    let nothing = of.tables.iter().filter(|x| x.1.way != Way::Take).map(|(name, x)| (name.clone(), vec![f64::NAN; count(&x.sizes, &case.values) as usize])).collect();
    Right { of, what, case }.compare(&Float, &nothing).is_some()
}
fn count(sizes: &[Tree], values: &Values) -> u64 {
    sizes.iter().map(|x| size(x, values).expect("the case has them")).product()
}

/// The number of this format that is the closest.
fn rounded(format: Format, x: f64) -> f64 {
    let (smallest, largest) = match format {
        Format::Real16 => (-24, 65504.0),
        Format::Bfloat16 => (-133, 2f64.powi(128) - 2f64.powi(119)),
        _ => return x as f32 as f64,
    };
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let step = 2f64.powi((x.abs().log2().floor() as i32 + 1 - format.digits() as i32).max(smallest));
    let found = (x / step).round_ties_even() * step;
    if (-largest..=largest).contains(&found) { found } else { f64::INFINITY.copysign(x) }
}

/// Every table of this case still and small, but one number, which moves alone and far. Each number has its turn.
fn frozen(of: &Description, case: &Case) -> Vec<(String, Case)> {
    let stay = |name: &str, x: f64| match of.tables[name].set {
        _ if of.tables[name].numbers.is_some() => x,
        Set::Natural => x,
        Set::Real(format) => rounded(format, x / 128.0),
    };
    let still: Tables = case.tables.iter().map(|(name, all)| (name.clone(), all.iter().map(|x| stay(name, *x)).collect())).collect();
    let places: Vec<(&String, usize)> = still.iter().filter(|x| of.tables[x.0].numbers.is_none()).flat_map(|(name, all)| (0..all.len()).map(move |k| (name, k))).collect();
    let move_one = |(name, k): (&String, usize)| {
        let mut tables = still.clone();
        let x = &mut tables.get_mut(name).expect("it was just there")[k];
        *x = if of.tables[name].set == Set::Natural { x.max(2.0) - 1.0 } else { 8.0 };
        (format!("{name}, number {k}"), Case { tables, ..case.clone() })
    };
    places.into_iter().map(move_one).collect()
}

/// What the tests of the code of a kernel found.
pub enum Judged {
    /// One line for each fault, and how many launches were compared.
    Done(Vec<String>, usize),
    /// This hardware does not have what the kernel needs.
    Lacks(&'static str),
}

/// How many cases are compared at once.
const PART: usize = 64;
/// How the fault begins when the hardware did not finish.
const STOPS: &str = "the kernel does not run";
/// What sits around each table, to see when a kernel writes outside.
const AROUND: usize = 256;
const MARK: u8 = 0xA5;

/// What only writes each number that a kernel gives at its place, in its first table.
fn only_writes() -> Code {
    let mut code = Code::default();
    let [place, number, to] = [Type::Natural, Type::Real, Type::Address].map(|of| code.var(of));
    let call = |piece: &str, given: Vec<Given>, to| Line::Call { piece: piece.into(), given, to };
    code.given = Some([place, number]);
    code.lines = vec![call("table", vec![Given::Natural(0)], Some(to)), call("write_real_32", [to, place, number].map(Given::Var).to_vec(), None)];
    code
}

/// Runs the code of a kernel for these cases, then for the frozen ones, and compares it with the reference (ADR 0073). One
/// launch at a time goes to the hardware. When the code `is_joined`, what comes next only writes each number at its place.
pub fn judge(of: &Description, code: &[u8], is_joined: bool, cases: &[Case], on: &mut dyn Backend, hardware: &(dyn Hardware + Sync)) -> Judged {
    let what = of.what(u32::MAX).expect("the description was read");
    let next = is_joined.then(only_writes);
    let mut all: Vec<(String, Case)> = cases.iter().map(|x| ("random numbers".into(), x.clone())).collect();
    for chosen in of.choices() {
        let mine = cases.iter().filter(|x| chosen.iter().all(|(name, y)| x.values[name] == *y));
        if let Some(smallest) = mine.min_by_key(|x| x.tables.values().map(Vec::len).sum::<usize>()) {
            all.extend(frozen(of, smallest));
        }
    }
    let mut ready: HashMap<Values, Prepared> = HashMap::new();
    let (mut compared, mut faults) = (0, BTreeMap::new());
    // Once a part of the cases shows a fault, the others would mostly show it again.
    for all in all.chunks(PART) {
        let mut found = vec![];
        for (kind, case) in all {
            let chosen: Values = of.settings.keys().map(|x| (x.clone(), case.values[x])).collect();
            let prepared = match ready.get(&chosen) {
                Some(x) => *x,
                None => {
                    let kernel = Kernel {
                        name: &of.kernel,
                        code,
                        settings: &chosen,
                        tables: of.order.len(),
                        sizes: of.sizes.len(),
                        needs: &of.needs,
                        next: next.as_ref(),
                    };
                    match on.prepare_kernel(&kernel) {
                        Ok(x) => *ready.entry(chosen).or_insert(x),
                        Err(Refusal::Lacks(what)) => return Judged::Lacks(what),
                        Err(x) => return Judged::Done(vec![format!("the driver does not take the code: {x:?}")], 0),
                    }
                }
            };
            match once(of, case, prepared, is_joined, on) {
                Ok(tables) => found.push((kind, case, tables)),
                // The hardware may be shared with a screen, so nothing more is sent to it after a failure.
                Err(why) if why.starts_with(STOPS) => return Judged::Done(vec![format!("{why} ({kind}, with {})", shown_values(of, &case.values))], compared),
                Err(why) => drop(faults.entry(why.clone()).or_insert_with(|| format!("{why} ({kind}, with {})", shown_values(of, &case.values)))),
            }
        }
        let wrong = shared_out(0..found.len() as u64, |k| {
            let (kind, case, tables) = &found[k as usize];
            let wrong = Right { of, what: &what, case }.compare(hardware, tables).unwrap_or_default();
            wrong.into_iter().map(|x| (x.split(' ').next().unwrap().to_owned(), format!("{x} ({kind}, with {})", shown_values(of, &case.values)))).collect::<Vec<_>>()
        });
        for (table, line) in wrong.into_iter().flatten() {
            faults.entry(table).or_insert(line);
        }
        compared += found.len();
        if !faults.is_empty() {
            break;
        }
    }
    ready.into_values().for_each(|x| on.free_prepared(x));
    Judged::Done(faults.into_values().collect(), compared)
}

/// Runs one case, and gives the tables that the kernel writes.
fn once(of: &Description, case: &Case, code: Prepared, is_joined: bool, on: &mut dyn Backend) -> Result<Tables, String> {
    let mut places = vec![];
    for name in &of.order {
        let table = &of.tables[name];
        let count = count(&table.sizes, &case.values);
        let inside = match case.tables.get(name) {
            Some(x) => encoded(table.set, x),
            None => vec![MARK; encoded(table.set, &vec![0.0; count as usize]).len()],
        };
        let bytes = [&vec![MARK; AROUND][..], &inside, &vec![MARK; AROUND + inside.len().next_multiple_of(4) - inside.len()]].concat();
        let memory = on.new_memory(bytes.len() as u64).map_err(|x| format!("no memory for {name}: {x:?}"))?;
        on.write(memory, 0, &bytes).map_err(|x| format!("{name} cannot be written: {x:?}"))?;
        places.push((name, memory, inside.len(), bytes));
    }
    let mut tables: Vec<(Memory, u64)> = places.iter().map(|x| (x.1, AROUND as u64)).collect();
    let next = is_joined.then(|| {
        let place = of.order.iter().position(|x| of.tables[x].way == Way::Give).expect("a kernel gives something");
        After { place, tables: vec![tables.remove(place)], sizes: vec![] }
    });
    let sizes: Vec<u64> = of.sizes.iter().map(|x| case.values[x]).collect();
    let work = KernelWork { needs: of.needs.clone(), values: Arc::new(case.values.clone()) };
    let pieces = on.pieces(&work).ok_or_else(|| format!("{STOPS}: nothing says in how many pieces"))?;
    let (mut first, mut ran) = (0, Ok(()));
    while first < pieces && ran.is_ok() {
        let end = first + on.at_once(&work, first, pieces - first);
        let launch = Launch { code, tables: tables.clone(), next: next.clone(), sizes: sizes.clone(), threads: Threads::Kernel { of: work.clone(), first, end } };
        ran = on.run(&[vec![launch]]).map(drop);
        first = end;
    }
    let mut tables = Tables::new();
    let mut fault = ran.err().map(|x| format!("{STOPS}: {x:?}"));
    for (name, memory, inside, before) in places {
        let mut after = vec![0; before.len()];
        if fault.is_none() {
            fault = on.read(memory, 0, &mut after).err().map(|x| format!("{name} cannot be read: {x:?}"));
        }
        on.free_memory(memory);
        let table = &of.tables[name];
        let (from, to) = (AROUND, AROUND + inside);
        let is_changed = if table.way == Way::Take { after != before } else { after[..from] != before[..from] || after[to..] != before[to..] };
        if is_changed && fault.is_none() {
            fault = Some(if table.way == Way::Take { format!("{name} is changed, and the description says that it is only read") } else { format!("the kernel writes outside of {name}") });
        }
        if table.way != Way::Take {
            tables.insert(name.clone(), read_back(table.set, &after[from..to]));
        }
    }
    fault.map_or(Ok(tables), Err)
}

/// What every test of a kernel says of it.
pub struct Said {
    /// One line for each fault.
    pub faults: Vec<String>,
    pub cases: usize,
    pub launches: usize,
    /// Why its code did not run.
    pub missing: Option<String>,
}

/// Every test that a kernel has to pass before it is given out: the solver shows its description right for every size, and the code gives the results of the reference on the hardware.
pub fn all_tests(name: &str, text: &str, code: &[u8], joined: Option<&[u8]>, on: &mut dyn Backend, hardware: &(dyn Hardware + Sync)) -> Said {
    let mut said = Said { faults: vec![], cases: 0, launches: 0, missing: None };
    let of = match Description::read(text, name) {
        Ok(x) => x,
        Err(why) => {
            said.faults.push(format!("description.lisp: {why}"));
            return said;
        }
    };
    said.faults = solve(&of);
    let cases = cases(&of, 0, Reaching::Every).unwrap_or_else(|faults| {
        said.faults.extend(faults);
        vec![]
    });
    said.cases = cases.len();
    // A kernel whose description is wrong could write anywhere.
    if said.faults.is_empty() {
        for (code, is_joined) in [(code, false)].into_iter().chain(joined.map(|x| (x, true))) {
            match judge(&of, code, is_joined, &cases, on, hardware) {
                Judged::Lacks(what) => said.missing = Some(format!("this hardware lacks {what}")),
                Judged::Done(faults, launches) => {
                    said.faults.extend(faults.into_iter().map(|x| if is_joined { format!("when something is joined to it: {x}") } else { x }));
                    said.launches += launches;
                }
            }
        }
    } else {
        said.missing = Some("its description has faults".into());
    }
    said
}
