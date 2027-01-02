//! Every basic operation of each kind of hardware gives what it has to give (ADR 0058, ADR 0073).

use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
};
use trognon::kernel_selection::basic_operations::{Code, Given, Line, Type, base};
use trognon::hardware::backend::{Backend, Done, Kernel};
use trognon::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Outside, Prepared, Threads};
use trognon_user_program::{Format, One, Set, Two, Writing};
use trognon_reference::{
    limit::Hardware,
    run::{Patience, Reference, Table},
};
use trognon_tests::{Random, bytes, machines};

/// What goes in, one number for each thread.
#[derive(Clone)]
enum Column {
    Real(Vec<f32>),
    Natural(Vec<u32>),
    Wide(Vec<f64>),
}
use Column::*;

impl Column {
    fn len(&self) -> usize {
        match self {
            Real(x) => x.len(),
            Natural(x) => x.len(),
            Wide(x) => x.len(),
        }
    }
    fn bytes(&self) -> &[u8] {
        match self {
            Real(x) => bytes(x),
            Natural(x) => bytes(x),
            Wide(x) => bytes(x),
        }
    }
    fn of(&self) -> Type {
        match self {
            Real(_) => Type::Real,
            Natural(_) => Type::Natural,
            Wide(_) => Type::Wide,
        }
    }
    fn at(&self, i: usize) -> f64 {
        match self {
            Real(x) => x[i] as f64,
            Natural(x) => x[i] as f64,
            Wide(x) => x[i],
        }
    }
}

/// Says whether the number i is right.
type Judge = Box<dyn Fn(usize, f64) -> bool>;

/// A piece, what it is given and who judges its results.
struct Case {
    piece: &'static str,
    given: Vec<Column>,
    judge: Judge,
}

fn read(of: Type) -> &'static str {
    match of {
        Type::Real => "read_real_32",
        Type::Natural => "read_natural",
        _ => "read_wide",
    }
}
fn write(of: Type) -> &'static str {
    match of {
        Type::Real => "write_real_32",
        Type::Natural => "write_natural",
        _ => "write_wide",
    }
}

struct Lines(Code, Vec<Line>);
impl Lines {
    fn new() -> Lines {
        Lines(Code::default(), vec![])
    }
    fn call(&mut self, piece: &str, given: &[Given]) -> Given {
        let gives = base::piece(piece).unwrap().gives.map(|of| self.0.var(of));
        self.1.push(Line::Call { piece: piece.into(), given: given.to_vec(), to: gives });
        gives.map_or(Given::Natural(0), Given::Var)
    }
    /// Only the threads that have a number to calculate do these lines.
    fn end(self) -> Code {
        let Lines(mut code, lines) = self;
        let mut first = Lines(code, vec![]);
        let (thread, count) = (first.call("thread", &[]), first.call("count", &[]));
        let condition = first.call("less_natural", &[thread, count]);
        first.1.push(Line::If { condition, yes: lines, no: vec![] });
        (code, _) = (first.0, ());
        Code { lines: first.1, ..code }
    }
}

/// Runs one code on `count` threads. The tables are what is given, then the result, of `size` bytes.
fn run(on: &mut dyn Backend, code: &Code, given: &[&[u8]], sizes: &[u64], count: u64, size: usize) -> (Vec<u8>, Done) {
    let prepared = on.prepare(code).unwrap();
    let mut tables = vec![];
    for x in given {
        let memory = on.new_memory(x.len() as u64).unwrap();
        on.write(memory, 0, x).unwrap();
        tables.push((memory, 0));
    }
    let to = on.new_memory(size as u64).unwrap();
    on.write(to, 0, &vec![0; size]).unwrap();
    tables.push((to, 0));
    let launch = Launch { code: prepared, tables: tables.clone(), sizes: sizes.to_vec(), threads: Threads::Each { first: 0, end: count }, next: None };
    let done = on.run(&[vec![launch]]).unwrap();
    let mut result = vec![0; size];
    on.read(to, 0, &mut result).unwrap();
    tables.into_iter().for_each(|x| on.free_memory(x.0));
    on.free_prepared(prepared);
    (result, done)
}

/// Calls `piece` on what the case gives, and says the first number that is wrong.
fn wrong(on: &mut dyn Backend, case: &Case, piece: &str) -> Option<String> {
    let mut lines = Lines::new();
    let thread = lines.call("thread", &[]);
    let read_all: Vec<Given> = (case.given.iter().enumerate())
        .map(|(k, x)| {
            let table = lines.call("table", &[Given::Natural(k as u64)]);
            lines.call(read(x.of()), &[table, thread])
        })
        .collect();
    let found = lines.call(piece, &read_all);
    let to = lines.call("table", &[Given::Natural(case.given.len() as u64)]);
    let gives = base::piece(piece).unwrap().gives.unwrap();
    lines.call(write(gives), &[to, thread, found]);
    let (count, wide) = (case.given[0].len(), if gives == Type::Wide { 8 } else { 4 });
    let given: Vec<&[u8]> = case.given.iter().map(Column::bytes).collect();
    let (result, _) = run(on, &lines.end(), &given, &[], count as u64, count * wide);
    (0..count).find_map(|i| {
        let x = &result[i * wide..][..wide];
        let found = match gives {
            Type::Real => f32::from_le_bytes(x.try_into().unwrap()) as f64,
            Type::Natural => u32::from_le_bytes(x.try_into().unwrap()) as f64,
            _ => f64::from_le_bytes(x.try_into().unwrap()),
        };
        let given: Vec<f64> = case.given.iter().map(|x| x.at(i)).collect();
        (!(case.judge)(i, found)).then(|| format!("{piece} gives {found:e} for {given:?}"))
    })
}

const SPECIAL: [f32; 16] =
    [0.0, -0.0, 1.0, -1.0, 0.5, 2.0, 1e-30, 1e30, 1e-39, -3e-42, 1e-45, f32::MIN_POSITIVE, f32::MAX, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];

/// Real numbers of every size, and those that are special.
fn reals(seed: u64, near: f32) -> Vec<f32> {
    let mut random = Random(seed);
    let mut all: Vec<f32> = SPECIAL.iter().flat_map(|&x| [x; SPECIAL.len()]).collect();
    if seed % 2 == 1 {
        all = (0..all.len()).map(|i| SPECIAL[i % SPECIAL.len()]).collect(); // With the other one, every pair.
    }
    all.extend((0..400).map(|_| random.real() * near));
    all.extend((0..400).map(|_| f32::from_bits(random.below(254) << 23 | random.bits() & 0x807F_FFFF)));
    // Those under 2^-126 are written in another way.
    all.extend((0..100).map(|_| f32::from_bits(random.bits() & 0x807F_FFFF)));
    all
}

/// The judge of an operation of the program: the reference, within the error of this hardware.
fn by_reference(hardware: &'static (dyn Hardware + Sync), what: Result<One, Two>, given: &[Column]) -> Judge {
    // Each number is judged alone, so the cores of the processor share them.
    let count = given[0].len();
    let cores = std::thread::available_parallelism().map_or(1, |x| x.get());
    let share = count.div_ceil(cores);
    let tables: Vec<Table> = std::thread::scope(|scope| {
        let parts = (0..count).step_by(share).map(|first| {
            scope.spawn(move || tables_of(hardware, what, given, first..count.min(first + share)))
        });
        parts.collect::<Vec<_>>().into_iter().map(|x| x.join().unwrap()).collect()
    });
    Box::new(move |i, found| tables[i / share].accepts(i % share, found))
}

fn tables_of(hardware: &'static (dyn Hardware + Sync), what: Result<One, Two>, given: &[Column], part: Range<usize>) -> Table {
    let mut w = Writing::new();
    let size = w.number(part.len() as f64);
    let i = w.within(size);
    let tables: Vec<_> = given.iter().map(|_| w.given(Set::Real(Format::Real32), &[size])).collect();
    let read: Vec<_> = tables.iter().map(|&x| w.read(x, &[i])).collect();
    let y = match what {
        Ok(one) => w.one(one, read[0]),
        Err(two) => w.two(two, read[0], read[1]),
    };
    let wanted = w.for_all(y, &[i]);
    let program = w.end().unwrap();
    let numbers = tables.iter().zip(given).map(|(&id, x)| (id, part.clone().map(|i| x.at(i)).collect())).collect();
    let patience = Patience { bits: 1024, depth: 1000 };
    let mut reference = Reference::new(&program, hardware, patience, HashMap::new());
    reference.run(&numbers, &[wanted]).unwrap().remove(0)
}

fn exactly<const N: usize>(given: &[Column; N], of: impl Fn([f64; N]) -> f64) -> Judge {
    let count = given[0].len();
    let wanted: Vec<f64> = (0..count).map(|i| of(std::array::from_fn(|k| given[k].at(i)))).collect();
    Box::new(move |i, found| found == wanted[i] || found.is_nan() && wanted[i].is_nan())
}

fn case<const N: usize>(piece: &'static str, given: [Column; N], of: impl Fn([f64; N]) -> f64) -> Case {
    let judge = exactly(&given, of);
    Case { piece, given: given.to_vec(), judge }
}

fn calculations(hardware: &'static (dyn Hardware + Sync)) -> Vec<Case> {
    let mut all = vec![];
    for (piece, what) in [
        ("add", Two::Add),
        ("subtract", Two::Subtract),
        ("multiply", Two::Multiply),
        ("divide", Two::Divide),
        ("less", Two::Less),
        ("equal", Two::Equal),
    ] {
        let (a, mut b) = (reals(2, 10.0), reals(3, 10.0));
        for i in (SPECIAL.len().pow(2)..a.len()).step_by(5) {
            b[i] = a[i]; // Some are equal.
        }
        let given = vec![Real(a), Real(b)];
        all.push(Case { piece, judge: by_reference(hardware, Err(what), &given), given });
    }
    for (piece, what, near) in [
        ("exponential", One::Exp, 90.0),
        ("logarithm", One::Log, 4.0),
        ("sine", One::Sin, 200.0),
        ("cosine", One::Cos, 200.0),
    ] {
        let mut x = reals(4, near);
        if what == One::Exp {
            // The reference cannot write the exponential of the numbers after 2^58.
            x.retain(|&x| x <= 2f32.powi(58) || x == f32::INFINITY || x.is_nan());
        }
        if what != One::Exp {
            // Close to the multiples of pi / 2, and around the place where another way to calculate begins.
            x.extend((1..200).map(|k| k as f32 * std::f32::consts::FRAC_PI_2));
            x.extend((0..200).map(|k| 67108864.0 + 4.0 * (k as f32 - 100.0)));
        }
        let given = vec![Real(x)];
        all.push(Case { piece, judge: by_reference(hardware, Ok(what), &given), given });
    }
    all.push(case("is_not_zero", [Real(reals(6, 1.0))], |[x]| (x != 0.0) as u8 as f64));
    all.push(case("floor_of_real", [Real(reals(6, 1000.0))], |[x]| x.floor()));

    let mut random = Random(7);
    let mut naturals = |most: u32| -> Vec<u32> {
        let edges = [0, 1, most, most / 2];
        edges.into_iter().chain((0..500).map(|_| random.bits() >> random.below(32))).map(|x| x.min(most)).collect()
    };
    let (any, some, small) = (naturals(u32::MAX), naturals(u32::MAX), naturals(65535));
    let nonzero: Vec<u32> = some.iter().map(|&x| x.max(1)).collect();
    let mut same = some.clone();
    (0..same.len()).step_by(3).for_each(|i| same[i] = any[i]);
    let below: Vec<u32> = any.iter().zip(&some).map(|(&a, &b)| a.min(b)).collect();
    let most: Vec<u32> = any.iter().zip(&some).map(|(&a, &b)| a.max(b)).collect();
    let halves = |x: &[u32]| x.iter().map(|x| x / 2).collect::<Vec<_>>();
    all.push(case("add_natural", [Natural(halves(&any)), Natural(halves(&some))], |[a, b]| a + b));
    all.push(case("subtract_natural", [Natural(most), Natural(below)], |[a, b]| a - b));
    all.push(case("multiply_natural", [Natural(small.clone()), Natural(small.iter().rev().copied().collect())], |[a, b]| a * b));
    all.push(case("quotient_natural", [Natural(any.clone()), Natural(nonzero.clone())], |[a, b]| (a as u32 / b as u32) as f64));
    all.push(case("remainder_natural", [Natural(any.clone()), Natural(nonzero.clone())], |[a, b]| (a as u32 % b as u32) as f64));
    all.push(case("less_natural", [Natural(any.clone()), Natural(same.clone())], |[a, b]| (a < b) as u8 as f64));
    all.push(case("equal_natural", [Natural(any.clone()), Natural(same.clone())], |[a, b]| (a == b) as u8 as f64));
    all.push(case("wide_of_natural", [Natural(any.clone())], |[x]| x));
    all.push(case("natural_of_wide", [Wide(any.iter().map(|&x| x as f64).collect())], |[x]| x));
    let given = vec![Natural(any.clone())];
    // A whole number that becomes real is rounded once, to the nearest one.
    all.push(case("real_of_natural", [given[0].clone()], |[x]| x as f32 as f64));

    // Wide numbers of up to 2^52, of both signs, and what is not finite.
    let mut wides = |bits: u32| -> Vec<f64> {
        let edges = [0.0, 1.0, -1.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
        let mut any = || {
            let size = (random.bits() as u64) << 32 | random.bits() as u64;
            let size = (size >> (64 - bits + random.below(bits))) as f64;
            if random.bits() % 2 == 0 { size } else { -size }
        };
        edges.into_iter().chain((0..500).map(|_| any())).collect()
    };
    let (a, b, c) = (wides(52), wides(52), wides(26));
    let mut e = b.clone();
    (0..e.len()).step_by(3).for_each(|i| e[i] = a[i]);
    let turned = |x: &[f64]| x.iter().rev().copied().collect::<Vec<_>>();
    all.push(case("add_wide", [Wide(a.clone()), Wide(b.clone())], |[a, b]| a + b));
    all.push(case("subtract_wide", [Wide(a.clone()), Wide(b.clone())], |[a, b]| a - b));
    all.push(case("multiply_wide", [Wide(c.clone()), Wide(turned(&c))], |[a, b]| a * b));
    all.push(case("less_wide", [Wide(a.clone()), Wide(e.clone())], |[a, b]| (a < b) as u8 as f64));
    all.push(case("equal_wide", [Wide(a.clone()), Wide(e.clone())], |[a, b]| (a == b) as u8 as f64));
    all.push(case("is_not_zero_wide", [Wide(a.clone())], |[x]| (x != 0.0) as u8 as f64));
    all.push(case("real_of_wide", [Wide(a.clone())], |[x]| x as f32 as f64));
    // Quotients that are whole, and those just before a whole number.
    let by: Vec<f64> = c.iter().map(|&x| if x == 0.0 { 3.0 } else { x }).collect();
    let near: Vec<f64> = by.iter().zip(turned(&c)).enumerate().map(|(i, (b, c))| b * c + (i % 3) as f64 - 1.0).collect();
    let floor = |[a, b]: [f64; 2]| {
        if a.is_finite() && b.is_finite() { (a as i128).div_euclid(b as i128) as f64 - ((b < 0.0 && (a as i128).rem_euclid(b as i128) != 0) as u8 as f64) } else { (a / b).floor() }
    };
    all.push(case("quotient_wide", [Wide(near), Wide(by)], floor));
    all
}

fn half(bits: u16) -> f64 {
    let (sign, exponent, rest) = (bits >> 15, bits >> 10 & 31, (bits & 1023) as f64);
    let size = match exponent {
        0 => rest * 2f64.powi(-24),
        31 => if rest == 0.0 { f64::INFINITY } else { f64::NAN },
        e => (1024.0 + rest) * 2f64.powi(e as i32 - 25),
    };
    if sign == 1 { -size } else { size }
}
fn brain(bits: u16) -> f64 {
    f32::from_bits((bits as u32) << 16) as f64
}
/// The bits of the closest number of 16 bits, the even one when two are as close.
fn closest(x: f32, of: fn(u16) -> f64, infinity: u16) -> u16 {
    if x.is_nan() {
        return infinity + 1;
    }
    let sign = if x.is_sign_negative() { 0x8000 } else { 0 };
    let size = x.abs() as f64;
    let (mut low, mut high) = (0, infinity);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if of(middle) <= size { low = middle } else { high = middle }
    }
    // After the largest number comes the one that would follow without a limit.
    let after = if high == infinity { 2.0 * of(low) - of(low - 1) } else { of(high) };
    let (down, up) = (size - of(low), after - size);
    let is_up = x.is_infinite() || down > up || down == up && low % 2 == 1;
    sign | if is_up { high } else { low }
}

/// Reading: the table holds every pattern of bits, or random ones.
fn readings() -> Vec<(&'static str, Vec<u8>, Vec<f64>)> {
    let mut random = Random(11);
    let words: Vec<u32> = (0..1024).map(|_| random.bits()).collect();
    let halves: Vec<u16> = (0..=u16::MAX).collect();
    let fours = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
    let four = |x: u8| if x & 8 == 0 { fours[x as usize & 7] } else { -fours[x as usize & 7] };
    let eight = |x: u8| {
        let (sign, exponent, rest) = (if x >> 7 == 1 { -1.0 } else { 1.0 }, (x >> 3 & 15) as i32, (x & 7) as f64);
        match (exponent, rest) {
            (15, 7.0) => f64::NAN,
            (0, rest) => sign * rest / 8.0 * 2f64.powi(-6),
            (e, rest) => sign * (1.0 + rest / 8.0) * 2f64.powi(e - 7),
        }
    };
    let single: Vec<f32> = reals(12, 5.0);
    let wide: Vec<f64> = words.iter().map(|&x| x as f64 * 1e6).collect();
    let small: Vec<u8> = (0..=u8::MAX).collect();
    vec![
        ("read_real_4", small.clone(), small.iter().flat_map(|&x| [four(x & 15), four(x >> 4)]).collect()),
        ("read_real_8", small.clone(), small.iter().map(|&x| eight(x)).collect()),
        ("read_real_16", bytes(&halves).to_vec(), halves.iter().map(|&x| half(x)).collect()),
        ("read_bfloat_16", bytes(&halves).to_vec(), halves.iter().map(|&x| brain(x)).collect()),
        ("read_real_32", bytes(&single).to_vec(), single.iter().map(|&x| x as f64).collect()),
        ("read_natural", bytes(&words).to_vec(), words.iter().map(|&x| x as f64).collect()),
        ("read_wide", bytes(&wide).to_vec(), wide),
    ]
}

/// A code that reads a table with `piece`, and what is wrong in what it reads.
fn wrong_reading(on: &mut dyn Backend, piece: &str, table: &[u8], wanted: &[f64]) -> Option<String> {
    let mut lines = Lines::new();
    let thread = lines.call("thread", &[]);
    let (from, to) = (lines.call("table", &[Given::Natural(0)]), lines.call("table", &[Given::Natural(1)]));
    let x = lines.call(piece, &[from, thread]);
    let of = base::piece(piece).unwrap().gives.unwrap();
    lines.call(write(of), &[to, thread, x]);
    let wide = if of == Type::Wide { 8 } else { 4 };
    // A wrong piece can read larger numbers, so room is left after the table.
    let mut room = table.to_vec();
    room.resize(table.len() * 16 + 64, 0);
    let (result, _) = run(on, &lines.end(), &[&room], &[], wanted.len() as u64, wanted.len() * wide);
    result.chunks_exact(wide).zip(wanted).enumerate().find_map(|(i, (x, &wanted))| {
        let found = match of {
            Type::Real => f32::from_le_bytes(x.try_into().unwrap()) as f64,
            Type::Natural => u32::from_le_bytes(x.try_into().unwrap()) as f64,
            _ => f64::from_le_bytes(x.try_into().unwrap()),
        };
        let is_right = found == wanted || found.is_nan() && wanted.is_nan();
        (!is_right).then(|| format!("{piece} gives {found:e} at {i}, not {wanted:e}"))
    })
}

fn writings() -> Vec<(&'static str, Column, Vec<u8>)> {
    // Between two numbers of 16 bits, and close to it.
    let mut x: Vec<f32> = reals(14, 70000.0);
    let mut random = Random(15);
    for _ in 0..2000 {
        let bits = random.below(0x7C00) as u16;
        let (a, b) = (half(bits) as f32, half((bits + 1).min(0x7BFF)) as f32);
        x.extend([a, (a + b) / 2.0, ((a + b) / 2.0).next_up(), -((a + b) / 2.0).next_down()]);
        let bits = (random.below(254) + 1) << 23 | (random.bits() & 0x7F) << 16 | 0x8000;
        x.extend([bits, bits + 1, bits - 1].map(f32::from_bits));
    }
    x.extend([65519.0, 65520.0, -65520.0, 65504.0]);
    let whole: Vec<u32> = (0..1000).map(|_| random.bits()).collect();
    let wide: Vec<f64> = whole.iter().map(|&x| x as f64 * -3e5).collect();
    let halves: Vec<u16> = x.iter().map(|&x| closest(x, half, 0x7C00)).collect();
    let brains: Vec<u16> = x.iter().map(|&x| closest(x, brain, 0x7F80)).collect();
    vec![
        ("write_real_16", Real(x.clone()), bytes(&halves).to_vec()),
        ("write_bfloat_16", Real(x.clone()), bytes(&brains).to_vec()),
        ("write_real_32", Real(x.clone()), bytes(&x).to_vec()),
        ("write_natural", Natural(whole.clone()), bytes(&whole).to_vec()),
        ("write_wide", Wide(wide.clone()), bytes(&wide).to_vec()),
    ]
}

fn wrong_writing(on: &mut dyn Backend, piece: &str, given: &Column, wanted: &[u8]) -> Option<String> {
    let mut lines = Lines::new();
    let thread = lines.call("thread", &[]);
    let (from, to) = (lines.call("table", &[Given::Natural(0)]), lines.call("table", &[Given::Natural(1)]));
    let x = lines.call(read(given.of()), &[from, thread]);
    lines.call(piece, &[to, thread, x]);
    let count = given.len();
    let (result, _) = run(on, &lines.end(), &[given.bytes()], &[], count as u64, count * 8);
    let wide = wanted.len() / count;
    (0..count).find_map(|i| {
        let (found, wanted) = (&result[i * wide..][..wide], &wanted[i * wide..][..wide]);
        // Any NaN is right.
        let is_nan = |x: &[u8], infinity: u16| x.len() == 2 && u16::from_le_bytes([x[0], x[1]]) & 0x7FFF > infinity;
        let infinity = if piece == "write_bfloat_16" { 0x7F80 } else { 0x7C00 };
        let is_right = found == wanted || is_nan(found, infinity) && is_nan(wanted, infinity) || wide == 4 && given.at(i).is_nan();
        (!is_right).then(|| format!("{piece} writes {found:x?} for {:e}, not {wanted:x?}", given.at(i)))
    })
}

/// The pieces that say who calculates and with what.
fn wrong_place(on: &mut dyn Backend) -> Vec<String> {
    let mut all = vec![];
    // Each thread writes 7 × its number + the size 1, and one more thread than there are numbers writes nothing.
    let mut lines = Lines::new();
    let (thread, seven) = (lines.call("thread", &[]), lines.call("size", &[Given::Natural(0)]));
    let more = lines.call("size", &[Given::Natural(1)]);
    let x = lines.call("multiply_natural", &[thread, seven]);
    let x = lines.call("add_natural", &[x, more]);
    let to = lines.call("table", &[Given::Natural(1)]);
    lines.call("write_natural", &[to, thread, x]);
    let code = lines.end();
    for count in [1u32, 63, 64, 65, 1000, 70001] {
        let (result, done) = run(on, &code, &[&[0; 4]], &[7, 5], count as u64, count as usize * 4 + 1024);
        let wanted: Vec<u32> = (0..count + 256).map(|i| if i < count { i * 7 + 5 } else { 0 }).collect();
        if result != bytes(&wanted) || done.outside.is_some() || !done.is_finished {
            all.push(format!("thread, count, size or table: {count} threads do not write what they have to"));
        }
    }
    // Only the thread 40 says that it reads outside, and that it has steps left.
    let mut lines = Lines::new();
    let thread = lines.call("thread", &[]);
    let condition = lines.call("equal_natural", &[thread, Given::Natural(40)]);
    let is_outside = Line::Call { piece: "outside".into(), given: vec![Given::Natural(9), Given::Wide(-3.0), Given::Natural(12)], to: None };
    lines.1.push(Line::If { condition, yes: vec![is_outside, Line::Call { piece: "unfinished".into(), given: vec![], to: None }], no: vec![] });
    let code = lines.end();
    for (count, wanted) in [(41, Some(Outside { step: 9, place: -3.0, size: 12 })), (40, None)] {
        let (_, done) = run(on, &code, &[], &[], count, 4);
        if done.outside != wanted {
            all.push(format!("outside: {:?}, not {wanted:?}", done.outside));
        }
        if done.is_finished != wanted.is_none() {
            all.push(format!("unfinished: {} with {count} threads", !done.is_finished));
        }
    }
    all
}

/// Loops inside loops, and a choice inside, give what the same loops give here.
fn wrong_control(on: &mut dyn Backend) -> Option<String> {
    let mut lines = Lines::new();
    let thread = lines.call("thread", &[]);
    let (i, j, sum) = (lines.0.var(Type::Natural), lines.0.var(Type::Natural), lines.0.var(Type::Natural));
    lines.1.push(Line::Set { to: sum, from: Given::Natural(1) });
    let mut inner = Lines(std::mem::take(&mut lines.0), vec![]);
    let condition = inner.call("less_natural", &[j.into(), Given::Natural(3)]);
    let mut yes = Lines(std::mem::take(&mut inner.0), vec![]);
    let x = yes.call("multiply_natural", &[sum.into(), Given::Natural(3)]);
    let x = yes.call("add_natural", &[x, i.into()]);
    yes.1.push(Line::Set { to: sum, from: x });
    let mut no = Lines(yes.0, vec![]);
    let x = no.call("add_natural", &[sum.into(), j.into()]);
    no.1.push(Line::Set { to: sum, from: x });
    inner.1.push(Line::If { condition, yes: yes.1, no: no.1 });
    let body = vec![Line::Repeat { index: j, count: i.into(), body: inner.1 }];
    lines.0 = no.0;
    lines.1.push(Line::Repeat { index: i, count: thread, body });
    let to = lines.call("table", &[Given::Natural(0)]);
    lines.call("write_natural", &[to, thread, sum.into()]);
    let wanted: Vec<u32> = (0..100u32)
        .map(|thread| {
            let mut sum = 1u32;
            for i in 0..thread {
                for j in 0..i {
                    sum = if j < 3 { sum.wrapping_mul(3).wrapping_add(i) } else { sum.wrapping_add(j) };
                }
            }
            sum
        })
        .collect();
    let (result, _) = run(on, &lines.end(), &[], &[], 100, 400);
    (result != bytes(&wanted)).then(|| "repeat or if: the loops do not give what they have to".into())
}

/// The launches of a stage can run at the same time, and the next stage reads what all of them wrote.
fn wrong_stages(on: &mut dyn Backend) -> Option<String> {
    const COUNT: u32 = 100_000;
    // Each number of the last table becomes the sum of those of all the others, plus the size 0.
    let sum = |tables: u64| {
        let mut lines = Lines::new();
        let thread = lines.call("thread", &[]);
        let mut sum = lines.call("size", &[Given::Natural(0)]);
        for k in 0..tables {
            let table = lines.call("table", &[Given::Natural(k)]);
            let x = lines.call("read_natural", &[table, thread]);
            sum = lines.call("add_natural", &[sum, x]);
        }
        let to = lines.call("table", &[Given::Natural(tables)]);
        lines.call("write_natural", &[to, thread, sum]);
        lines.end()
    };
    let (one, four) = (on.prepare(&sum(1)).unwrap(), on.prepare(&sum(4)).unwrap());
    let tables: Vec<_> = (0..6).map(|_| on.new_memory(COUNT as u64 * 4).unwrap()).collect();
    let start: Vec<u32> = (0..COUNT).collect();
    on.write(tables[0], 0, bytes(&start)).unwrap();
    let launch = |code, all: &[usize], more| Launch { code, tables: all.iter().map(|&k| (tables[k], 0)).collect(), sizes: vec![more], threads: Threads::Each { first: 0, end: COUNT as u64 }, next: None };
    let beside: Vec<_> = (1..5).map(|k| launch(one, &[0, k], k as u64)).collect();
    // Three times over, so each round reads what the one before wrote.
    let round = [beside, vec![launch(four, &[1, 2, 3, 4, 5], 0)], vec![launch(one, &[5, 0], 0)]];
    let done = on.run(&[&round[..], &round, &round].concat()).unwrap();
    let mut found = vec![0u32; COUNT as usize];
    let room = unsafe { std::slice::from_raw_parts_mut(found.as_mut_ptr().cast(), COUNT as usize * 4) };
    on.read(tables[0], 0, room).unwrap();
    tables.into_iter().for_each(|x| on.free_memory(x));
    on.free_prepared(one);
    on.free_prepared(four);
    let round = |x: u32| 4 * x + 10;
    let is_right = done.times.len() == 9 && (0..COUNT).all(|i| found[i as usize] == round(round(round(i))));
    (!is_right).then(|| "stages: one of them does not read what the one before wrote".into())
}

/// The same hardware, with naturals of 64 bits in each code.
struct Large(Box<dyn Backend>);
impl Backend for Large {
    fn longest(&self) -> std::time::Duration {
        self.0.longest()
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.0.facts()
    }
    fn free_bytes(&self) -> u64 {
        self.0.free_bytes()
    }
    fn largest_memory(&self) -> u64 {
        self.0.largest_memory()
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        self.0.new_memory(bytes)
    }
    fn free_memory(&mut self, memory: Memory) {
        self.0.free_memory(memory);
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        self.0.write(to, start, bytes)
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        self.0.read(from, start, bytes)
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        self.0.prepare(&Code { is_large: true, ..code.clone() })
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        self.0.prepare_kernel(kernel)
    }
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        self.0.pieces(of)
    }
    fn at_once(&self, of: &KernelWork, first: u64, most: u64) -> u64 {
        self.0.at_once(of, first, most)
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.0.free_prepared(code);
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        self.0.run(stages)
    }
}

/// Whole numbers over 32 bits, in each piece that takes or gives a natural, and threads counted from over 2³².
#[test]
fn naturals_of_64_bits_hold_more_than_32() {
    const X: u64 = (1 << 33) + 12345;
    const Y: u64 = (1 << 32) + 7;
    const FIRST: u64 = (1 << 32) + 100;
    for (on, _) in machines() {
        let mut on = Large(on);
        let mut lines = Lines::new();
        let (x, y) = (lines.call("size", &[Given::Natural(0)]), lines.call("size", &[Given::Natural(1)]));
        let (first, three) = (lines.call("size", &[Given::Natural(2)]), Given::Natural(3));
        let (thread, count) = (lines.call("thread", &[]), lines.call("count", &[]));
        let place = lines.call("subtract_natural", &[thread, first]);
        let (wide, from) = (lines.call("wide_of_natural", &[x]), lines.call("table", &[Given::Natural(0)]));
        let all = [
            (lines.call("add_natural", &[x, y]), X + Y),
            (lines.call("subtract_natural", &[x, y]), X - Y),
            (lines.call("multiply_natural", &[x, three]), X * 3),
            (lines.call("quotient_natural", &[x, three]), X / 3),
            (lines.call("remainder_natural", &[x, y]), X % Y),
            (lines.call("less_natural", &[y, x]), 1),
            (lines.call("less_natural", &[x, y]), 0),
            // The same in their first 32 bits.
            (lines.call("equal_natural", &[y, Given::Natural(7)]), 0),
            (lines.call("equal_natural", &[y, Given::Natural(Y)]), 1),
            (lines.call("natural_of_wide", &[wide]), X),
            (lines.call("read_held", &[from, Given::Natural(1)]), X << 9),
            (count, FIRST + 3),
        ];
        let to = lines.call("table", &[Given::Natural(1)]);
        let row = lines.call("multiply_natural", &[place, Given::Natural(all.len() as u64)]);
        let mut inside = vec![];
        for (k, (found, _)) in all.iter().enumerate() {
            let at = lines.call("add_natural", &[row, Given::Natural(k as u64)]);
            inside.push(Line::Call { piece: "write_held".into(), given: vec![to, at, *found], to: None });
        }
        let is_inside = lines.call("less_natural", &[thread, count]);
        lines.1.push(Line::If { condition: is_inside, yes: inside, no: vec![] });
        let prepared = on.prepare(&Code { lines: lines.1, ..lines.0 }).unwrap();
        let tables = [on.new_memory(16).unwrap(), on.new_memory(3 * 8 * all.len() as u64).unwrap()];
        on.write(tables[0], 0, bytes(&[1u64, X << 9])).unwrap();
        let launch = Launch { code: prepared, tables: tables.map(|x| (x, 0)).to_vec(), sizes: vec![X, Y, FIRST], threads: Threads::Each { first: FIRST, end: FIRST + 3 }, next: None };
        on.run(&[vec![launch]]).unwrap();
        let mut found = vec![0; 3 * 8 * all.len()];
        on.read(tables[1], 0, &mut found).unwrap();
        let found: Vec<u64> = found.chunks(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect();
        assert_eq!(found, all.map(|x| x.1).repeat(3));
    }
}

#[test]
fn every_basic_piece_is_right_and_every_other_piece_in_its_place_is_seen() {
    let large = machines().into_iter().map(|(on, hardware)| (Box::new(Large(on)) as Box<dyn Backend>, hardware));
    for (mut on, hardware) in machines().into_iter().chain(large) {
        let on = on.as_mut();
        let cases = calculations(hardware);
        let (readings, writings) = (readings(), writings());
        let mut faults = wrong_place(on);
        faults.extend(wrong_control(on));
        faults.extend(wrong_stages(on));
        faults.extend(cases.iter().filter_map(|x| wrong(on, x, x.piece)));
        faults.extend(readings.iter().filter_map(|(piece, table, wanted)| wrong_reading(on, piece, table, wanted)));
        faults.extend(writings.iter().filter_map(|(piece, given, wanted)| wrong_writing(on, piece, given, wanted)));
        assert!(faults.is_empty(), "\n{}", faults.join("\n"));

        let mut tested: BTreeSet<&str> = ["table", "size", "thread", "count", "outside", "unfinished", "read_held", "write_held"].into();
        tested.extend(cases.iter().map(|x| x.piece));
        tested.extend(readings.iter().map(|x| x.0).chain(writings.iter().map(|x| x.0)));
        assert_eq!(tested, base::PIECES.iter().map(|x| x.name).collect(), "every piece has a test");

        // A test that accepts another piece would not see a mistake in this one.
        let others = |name: &str| {
            let mine = base::piece(name).unwrap();
            // With 32 bits, a natural is held as it is in a table. The test of naturals of 64 bits tells them apart.
            let is_like = |x: &&base::Piece| x.takes == mine.takes && x.gives == mine.gives && x.name != mine.name && !x.name.ends_with("_held");
            base::PIECES.iter().filter(is_like).map(|x| x.name).collect::<Vec<_>>()
        };
        let mut unseen = vec![];
        for case in &cases {
            unseen.extend(others(case.piece).into_iter().filter(|x| wrong(on, case, x).is_none()).map(|x| (case.piece, x)));
        }
        for (piece, table, wanted) in &readings {
            unseen.extend(others(piece).into_iter().filter(|x| wrong_reading(on, x, table, wanted).is_none()).map(|x| (*piece, x)));
        }
        for (piece, given, wanted) in &writings {
            unseen.extend(others(piece).into_iter().filter(|x| wrong_writing(on, x, given, wanted).is_none()).map(|x| (*piece, x)));
        }
        assert!(unseen.is_empty(), "not seen in the place of the right piece: {unseen:?}");
    }
}
