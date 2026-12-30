//! Invents sizes and tables for a kernel from its description, so that its results can be compared with others (ADR 0073,
//! ADR 0069).

use std::collections::{BTreeMap, BTreeSet};
use crate::kernel_selection::assembler::description::{Description, Values, What, value};
use trognon_user_program::{Format, Id, One, Program, Set, Step};

/// How long one case can be, in steps of the machine. It only sets how long the tests take.
pub const LONG: u64 = 1 << 19;

/// The most numbers that a table of a case has. The reference changes each one into an exact number.
const TABLE: u64 = 1 << 13;

/// The same for the reference, in values.
const WORK: u64 = 1 << 18;

/// A case that is not longer than this is as good as a shorter one.
const SHORT: u64 = 1 << 14;

const TRIES: u32 = 300;

/// How many times one size is picked again when the kernel refuses it.
const PICKS: u32 = 50;

/// The numbers that a table of this kernel holds, by the name of the table.
pub type Tables = BTreeMap<String, Vec<f64>>;

/// The numbers around which a kernel can change what it does: those that it is written with, and those that its settings give.
fn turns(of: &Description, chosen: &Values) -> Vec<u64> {
    let mut known = chosen.clone();
    let mut all: BTreeSet<u64> = chosen.values().copied().chain(of.numbers_in_it()).collect();
    for count in &of.counts {
        if let [Some(a), Some(b)] = [0, 1].map(|k| value(&count.of[k], &known))
            && let Some(x) = count.how.of(a, b)
        {
            known.insert(count.name.clone(), x);
            all.insert(x);
        }
    }
    let around = all.iter().flat_map(|&x| [x.saturating_sub(1), x, x.saturating_add(1), x.saturating_mul(2), x.saturating_mul(3)]);
    around.chain([1, 2, 3]).filter(|x| (1..=LONG).contains(x)).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Numbers that every format for calculating has.
const FEW: [f64; 6] = [-1.0, -0.0, 0.0, 0.5, 1.0, 2.0];

#[derive(Clone)]
pub struct Case {
    /// The indices, along each index of the results, of the places that are compared when there are many.
    pub asked: Vec<Vec<u64>>,
    pub values: Values,
    pub tables: Tables,
}

/// A result with more numbers than the first is compared at as many places as the second, chosen at random with its corners.
pub const WHOLE: u64 = 256;

pub const ASKED: u64 = 64;

/// How many times longer an exponential is than an addition in the reference, about. Measured.
const FUNCTION: u64 = 256;

/// How far this index of the program goes.
pub fn limit(of: &Description, what: &What, values: &Values, index: Id) -> u64 {
    let p = &what.program;
    // A length that is read in a table is not longer than the sizes.
    let largest = || of.sizes.iter().map(|x| values[&x.0]).max().unwrap_or(1);
    let Step::Index { limit } = p.step(index) else { return largest() };
    match p.step(*limit) {
        Step::Number(x) => *x as u64,
        _ => what.sizes.iter().find(|x| x.1 == limit).map_or_else(largest, |x| values[x.0]),
    }
}

/// How many values the reference has to calculate, about: it keeps each one, so a step has as many as its indices have places.
pub struct Work {
    /// For each kind of step: the indices of the results, the others, and how many of these steps there are.
    steps: BTreeMap<(Vec<Id>, Vec<Id>), u64>,
}

impl Work {
    pub fn new(what: &What) -> Work {
        let p = &what.program;
        let mut steps = BTreeMap::new();
        // The tables that nobody asks for whole are not counted, and those of the results are the values themselves.
        for id in p.ids().filter(|x| !matches!(p.step(*x), Step::Given { .. } | Step::ForAll { .. })) {
            let is_long = matches!(p.step(id), Step::One(what, _) if *what != One::Floor);
            let kind = p.known(id).free.iter().partition(|x| what.each.iter().any(|y| y.1 == **x));
            *steps.entry(kind).or_insert(0) += if is_long { FUNCTION } else { 1 };
        }
        Work { steps }
    }
    fn of(&self, of: &Description, what: &What, values: &Values) -> u64 {
        let all = |x: &[Id]| x.iter().map(|x| limit(of, what, values, *x)).fold(1u64, u64::saturating_mul);
        self.steps.iter().fold(0, |sum, ((asked, inside), many)| {
            let asked = all(asked);
            let asked = if asked > WHOLE { ASKED } else { asked };
            sum.saturating_add(asked.saturating_mul(all(inside)).saturating_mul(*many))
        })
    }
}

/// How the sizes and the numbers of a case are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Draw {
    /// Every size and every number in the same way.
    Usual,
    /// The numbers that say a place stay near what a table can have, and the others have any bits.
    Near,
    /// One size is as large as a case can be, and the others leave it the room, because a step can need more than the other
    /// cases have.
    Far,
}

/// Sizes that this choice of the settings accepts. They can still ask for a place outside of a table.
fn sizes(of: &Description, chosen: &Values, turns: &[u64], large: Option<(usize, u64)>, draw: Draw, random: &mut Random) -> Option<Values> {
    let mut sizes = Values::new();
    let mut known = chosen.clone();
    // In any order, because each size can depend on any other one. The large one comes first, so that the others follow it,
    // and those that only say how long a table is come last.
    let when = |k: usize| if of.is_only_a_length(&of.sizes[k].0) { 2 } else { large.is_none_or(|x| x.0 != k) as u32 };
    let mut order: Vec<_> = of.sizes.iter().enumerate().map(|(k, x)| (when(k), random.bits(), k, x)).collect();
    order.sort_unstable_by_key(|x| (x.0, x.1));
    for (when, _, k, (name, only)) in order {
        let there: Vec<u64> = sizes.values().copied().collect();
        let mut pick = || match (only, large) {
            (Some(x), _) => *x,
            (None, Some((large, x))) if large == k && when < 2 => x,
            // The smallest ones leave the most to the large one.
            _ if draw == Draw::Far && when < 2 => turns[random.below(3.min(turns.len() as u32)) as usize],
            // Two sizes that are equal can also be a case of their own.
            _ if !there.is_empty() && random.below(6) == 0 => there[random.below(there.len() as u32) as usize],
            // The size of a table is often the product of two others.
            _ if !there.is_empty() && (when == 2 || random.below(3) == 0) => {
                let one = match (draw, large) {
                    (Draw::Far, Some((_, x))) => x,
                    _ => there[random.below(there.len() as u32) as usize],
                };
                // Or of one of them and a number that the kernel is written with.
                let is_written = when == 2 && (draw == Draw::Far || draw == Draw::Near && random.below(2) == 0);
                let all = if is_written { turns } else { &there };
                one.saturating_mul(all[random.below(all.len() as u32) as usize])
            }
            // Small ones are more likely.
            _ => {
                let most = 1 + random.below(turns.len() as u32);
                turns[random.below(most) as usize]
            }
        };
        let x = (0..PICKS).map(|_| pick()).find(|&x| {
            known.insert(name.clone(), x);
            x <= LONG && !of.refuses(&known)
        })?;
        sizes.insert(name.clone(), x);
    }
    of.accepted_with(&sizes, chosen)
}

/// Sizes that this choice of the settings accepts, those to try first at the beginning. `rank` says which kind of case it is.
pub fn candidates(of: &Description, what: &What, work: &Work, chosen: &Values, rank: u64, draw: Draw, random: &mut Random) -> Vec<Values> {
    let is_far = draw == Draw::Far;
    let turns = turns(of, chosen);
    let most = if is_far { LONG } else { WORK };
    // In half of the cases one size is large, each one in its turn, because a kernel often does something else only there.
    // When a large one makes every case too long, another one takes its place.
    let mut all: Vec<(u64, Values)> = vec![];
    let mut larges: Vec<Option<(usize, u64)>> = match rank % 2 {
        0 => vec![None],
        _ => turns[if is_far { 0 } else { turns.len() / 2 }..].iter().map(|x| Some((rank as usize / 2 % of.sizes.len().max(1), *x))).collect(),
    };
    while all.is_empty() && !larges.is_empty() {
        // They go up, so the last one is the largest.
        let next = if is_far { larges.len() - 1 } else { random.below(larges.len() as u32) as usize };
        let large = larges.swap_remove(next);
        let found = (0..TRIES).filter_map(|_| sizes(of, chosen, &turns, large, draw, random)).map(|x| (work.of(of, what, &x), x));
        all = found.filter(|x| x.0 <= most).collect();
    }
    all.sort();
    all.dedup();
    // Those that are short enough come in any order, then the longer ones from the shortest.
    let short = all.partition_point(|x| x.0 <= SHORT);
    let mut order: Vec<_> = all.into_iter().enumerate().map(|(k, x)| (if k < short { random.bits() as usize } else { usize::MAX / 2 + k }, x)).collect();
    order.sort_by_key(|x| x.0);
    order.into_iter().map(|x| x.1.1).collect()
}

/// The tables whose numbers say a place in a table, or how far something goes.
fn where_or_how_far(p: &Program) -> BTreeSet<Id> {
    let mut left: Vec<Id> = p.ids().flat_map(|id| match p.step(id) {
        Step::At { places, .. } => places.clone(),
        Step::Index { limit } => vec![*limit],
        _ => vec![],
    }).collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = left.pop() {
        if seen.insert(id) {
            left.extend(p.step(id).uses());
        }
    }
    seen
}

/// Random numbers for these sizes. With `is_few` they are taken among a few, so that some are equal, and with both zeros.
pub fn case(of: &Description, what: &What, values: &Values, draw: Draw, is_few: bool, random: &mut Random) -> Option<Case> {
    let largest = of.sizes.iter().map(|x| values[&x.0]).max().unwrap_or(1) as u32;
    // The length of a table can be far larger than the places that a kernel reads in it.
    let shorter = of.sizes.iter().filter(|x| !of.is_only_a_length(&x.0)).map(|x| values[&x.0]).max().map_or(largest, |x| x as u32);
    let mut tables = Tables::new();
    let say_where = where_or_how_far(&what.program);
    for (name, &id) in &what.tables {
        if let Some(numbers) = &of.tables[name].numbers {
            tables.insert(name.clone(), numbers.clone());
            continue;
        }
        let sizes: Vec<u64> = of.tables[name].sizes.iter().map(|x| value(x, values)).collect::<Option<_>>()?;
        let count = sizes.iter().try_fold(1u64, |all, x| all.checked_mul(*x)).filter(|x| *x <= TABLE)? as usize;
        let Step::Given { set, .. } = what.program.step(id) else { unreachable!("a table is given") };
        // A place is under the size of one direction, which can be far smaller than the others.
        let largest = match draw {
            Draw::Usual => largest,
            Draw::Far => of.sizes.iter().map(|x| values[&x.0]).min().unwrap_or(1) as u32,
            Draw::Near if random.below(3) == 0 => largest,
            Draw::Near if random.below(2) == 0 => shorter,
            Draw::Near => of.sizes.get(random.below(of.sizes.len().max(1) as u32) as usize).map_or(largest, |x| values[&x.0] as u32),
        };
        let numbers = match set {
            // Its bits can hold anything.
            Set::Natural if draw != Draw::Usual && !say_where.contains(&id) => (0..count).map(|_| random.bits() as u32 as f64).collect(),
            // It can be a place or a length, so it goes a little further than what there is, and is often near the end.
            Set::Natural => (0..count).map(|_| if random.below(2) == 0 { largest.saturating_sub(1) + random.below(3) } else { random.below(largest + 2) } as f64).collect(),
            _ if is_few => (0..count).map(|_| FEW[random.below(FEW.len() as u32) as usize]).collect(),
            _ => given(random, *set, count).1,
        };
        tables.insert(name.clone(), numbers);
    }
    let limits: Vec<u64> = what.each.iter().map(|x| limit(of, what, values, x.1)).collect();
    let corners = (0..ASKED.min(1 << limits.len().min(6))).map(|k| limits.iter().enumerate().map(|(j, x)| if k >> j & 1 == 1 { x.saturating_sub(1) } else { 0 }).collect());
    let mut asked: Vec<Vec<u64>> = corners.collect();
    asked.extend((asked.len() as u64..ASKED).map(|_| limits.iter().map(|x| random.below(*x as u32) as u64).collect()));
    Some(Case { asked, values: values.clone(), tables })
}

/// These numbers as the hardware reads them.
pub fn encoded(set: Set, all: &[f64]) -> Vec<u8> {
    let half = |x: f64, exponent: u32, digits: u32| -> [u8; 2] {
        let sign = (x.is_sign_negative() as u16) << 15;
        let bias = (1 << (exponent - 1)) - 1;
        let bits = if x.is_nan() {
            (1 << 15) - 1
        } else if x.is_infinite() {
            ((1 << exponent) - 1) << digits
        } else if x == 0.0 {
            0
        } else {
            let power = (x.abs().log2().floor() as i32).max(1 - bias);
            let rest = (x.abs() / 2f64.powi(power) * (1u32 << digits) as f64) as i32;
            // A number that is too small for the usual form has no first 1.
            ((power + bias - 1) << digits) + rest
        };
        (sign | bits as u16).to_le_bytes()
    };
    match set {
        Set::Natural => all.iter().flat_map(|x| (*x as u32).to_le_bytes()).collect(),
        Set::Real(Format::Real16) => all.iter().flat_map(|x| half(*x, 5, 10)).collect(),
        Set::Real(Format::Bfloat16) => all.iter().flat_map(|x| half(*x, 8, 7)).collect(),
        Set::Real(Format::Real32) => all.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect(),
        Set::Real(_) => unimplemented!("a case with formats that only store numbers"),
    }
}

pub fn read_back(set: Set, all: &[u8]) -> Vec<f64> {
    match set {
        Set::Natural => all.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as f64).collect(),
        Set::Real(Format::Real16) => all.chunks(2).map(|x| decoded(x[0] as u32 | (x[1] as u32) << 8, 5, 10)).collect(),
        Set::Real(Format::Bfloat16) => all.chunks(2).map(|x| decoded(x[0] as u32 | (x[1] as u32) << 8, 8, 7)).collect(),
        _ => all.chunks(4).map(|x| f32::from_le_bytes(x.try_into().unwrap()) as f64).collect(),
    }
}

pub fn shown_values(of: &Description, values: &Values) -> String {
    let names = of.sizes.iter().map(|x| &x.0).chain(of.settings.keys());
    names.map(|x| format!("{x} = {}", values[x])).collect::<Vec<_>>().join(", ")
}

/// What a format makes of these bits: how many of them are for the exponent, and how many for the digits after the first.
pub fn decoded(bits: u32, exponent: u32, digits: u32) -> f64 {
    let sign = if bits >> (exponent + digits) == 1 { -1.0 } else { 1.0 };
    let (power, rest) = ((bits >> digits & ((1 << exponent) - 1)) as i32, (bits & ((1 << digits) - 1)) as f64 / (1 << digits) as f64);
    let bias = (1 << (exponent - 1)) - 1;
    // The formats for storing have no infinity.
    if exponent + digits > 8 && power == (1 << exponent) - 1 {
        return if rest == 0.0 { sign * f64::INFINITY } else { f64::NAN };
    }
    sign * if power == 0 { rest * 2f64.powi(1 - bias) } else { (1.0 + rest) * 2f64.powi(power - bias) }
}

/// The bytes that a run gives for a table of `count` numbers, and these numbers. They are not larger than about 1.
pub fn given(random: &mut Random, set: Set, count: usize) -> (Vec<u8>, Vec<f64>) {
    let mut bits = |all: u32, exponent: u32, digits: u32| -> Vec<u32> {
        let bias = (1 << (exponent - 1)) - 1;
        (0..count).map(|_| (random.below(2) << (all - 1)) | (bias - random.below(bias.min(4) + 1)) << digits | random.below(1 << digits)).collect()
    };
    let numbers = |all: &[u32], exponent, digits| all.iter().map(|&x| decoded(x, exponent, digits)).collect();
    match set {
        Set::Natural => {
            let x: Vec<u32> = (0..count).map(|_| random.below(4)).collect();
            (x.iter().flat_map(|x| x.to_ne_bytes()).collect(), x.iter().map(|&x| x as f64).collect())
        }
        Set::Real(Format::Real32) => {
            let x: Vec<f32> = (0..count).map(|_| random.real()).collect();
            (x.iter().flat_map(|x| x.to_ne_bytes()).collect(), x.iter().map(|&x| x as f64).collect())
        }
        Set::Real(Format::Real4) => {
            let x = bits(4, 2, 1);
            (x.chunks(2).map(|x| (x[0] | x.get(1).unwrap_or(&0) << 4) as u8).collect(), numbers(&x, 2, 1))
        }
        Set::Real(Format::Real8) => {
            let x = bits(8, 4, 3);
            (x.iter().map(|&x| x as u8).collect(), numbers(&x, 4, 3))
        }
        Set::Real(format) => {
            let (exponent, digits) = if format == Format::Real16 { (5, 10) } else { (8, 7) };
            let x = bits(16, exponent, digits);
            (x.iter().flat_map(|&x| (x as u16).to_le_bytes()).collect(), numbers(&x, exponent, digits))
        }
    }
}

/// Numbers that look random, the same ones each time.
pub struct Random(pub u64);

impl Random {
    pub fn bits(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32
    }
    pub fn below(&mut self, n: u32) -> u32 {
        (self.bits() as u64 * n as u64 >> 32) as u32
    }
    /// Between −1 and 1.
    pub fn real(&mut self) -> f32 {
        (self.bits() >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
}
