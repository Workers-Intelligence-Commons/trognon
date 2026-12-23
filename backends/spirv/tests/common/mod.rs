//! What the tests and the measurements share: numbers to calculate with, and the way from a
//! program to kernels on the graphics card.
#![allow(dead_code)]

pub mod draw;
pub mod reference;

use std::{rc::Rc, time::Duration};
use trognon_gen::{
    parts::fastest,
    program::Program,
    schedule::{Kind, Schedule},
};
use trognon_spec::tolerance::{F16, Format, stored};
use trognon_vulkan::{Buffer, Device, Launch, Pipeline, Plan, glsl, half, known::Known};

pub struct Random(pub u64);

impl Random {
    /// A whole number from 0, below this one.
    pub fn below(&mut self, below: usize) -> usize {
        (self.next() >> 20) as usize % below
    }
    pub fn one<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// From 0 to 1.
    pub fn share(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Between -scale and scale, exact in 16 bits.
    pub fn halves(&mut self, n: usize, scale: f32) -> Vec<f32> {
        (0..n)
            .map(|_| half::to(half::from((self.share() * 2.0 - 1.0) * scale)))
            .collect()
    }
    /// Numbers of one kind, exact in 16 bits.
    pub fn of_kind(&mut self, n: usize, kind: Numbers) -> Vec<f32> {
        match kind {
            Numbers::Ordinary => self.halves(n, 1.0),
            Numbers::Huge => self.halves(n, 65504.0),
            Numbers::Tiny => self.halves(n, 1e-4),
            Numbers::Spread => (0..n)
                .map(|_| {
                    let size = 2f32.powf(self.share() * 40.0 - 24.0).min(65504.0);
                    half::to(half::from(if self.next() % 2 == 0 { size } else { -size }))
                })
                .collect(),
            Numbers::Zero => vec![0.0; n],
            Numbers::Whole => self.whole(n, 3),
        }
    }
    pub fn whole(&mut self, n: usize, largest: u64) -> Vec<f32> {
        (0..n)
            .map(|_| (self.next() % (2 * largest + 1)) as f32 - largest as f32)
            .collect()
    }
}

/// What a kernel may meet. Every test of an operation tries them all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Numbers {
    Ordinary,
    /// Up to the largest number of 16 bits.
    Huge,
    /// Around the smallest number of 16 bits that keeps its full precision, and below.
    Tiny,
    /// Of every size a number of 16 bits can have.
    Spread,
    Zero,
    /// From -3 to 3. A few sums and products of these are exact in 16 bits.
    Whole,
}

pub const NUMBERS: [Numbers; 6] = [
    Numbers::Whole,
    Numbers::Ordinary,
    Numbers::Huge,
    Numbers::Tiny,
    Numbers::Spread,
    Numbers::Zero,
];

/// The result of the reference, and how far a kernel may be from it. Where an operation does not say
/// what the result is, nothing can be asked: the result is not valid, with an infinite tolerance.
#[derive(Debug, Clone, Copy)]
pub struct Expected {
    pub result: f64,
    pub tolerance: f64,
    /// The smallest and the largest number accepted, for a number stored in 8 or 4 bits. One can be
    /// further from the result than the other.
    pub between: Option<(f64, f64)>,
}

impl Expected {
    pub fn new(result: f64, tolerance: f64) -> Expected {
        Expected {
            result,
            tolerance,
            between: None,
        }
    }

    /// Whether this number is accepted, or is at most `more` away from an accepted one.
    pub fn accepts(&self, got: f64, more: f64) -> bool {
        let tolerance = self.tolerance.max(0.0);
        let around = (self.result - tolerance, self.result + tolerance);
        let (low, high) = self.between.unwrap_or(around);
        got >= low - more && got <= high + more
    }
}

/// The tolerance of a number that is only copied, or that says a place.
pub const EXACT: f64 = -1.0;

/// Judges results stored in 16 bits. One too large for them has to be infinite,
/// with the right sign. An invalid number is always refused.
pub fn judge(what: &str, got: &[f32], expected: impl IntoIterator<Item = Expected>) {
    judge_as(F16, what, got, expected)
}

pub fn judge_as(
    format: Format,
    what: &str,
    got: &[f32],
    expected: impl IntoIterator<Item = Expected>,
) {
    // From here on, a number is rounded to an infinite one.
    let too_large = format.largest * (1.0 + format.unit / 2.0);
    let mut count = 0;
    for (i, expected) in expected.into_iter().enumerate() {
        let Expected {
            result, tolerance, ..
        } = expected;
        count += 1;
        if result.is_nan() && tolerance == f64::INFINITY {
            continue;
        }
        let good = if tolerance == EXACT {
            got[i] as f64 == result
        } else if got[i].is_infinite() {
            result.abs() + tolerance >= too_large && got[i].is_sign_positive() == (result > 0.0)
        } else {
            expected.accepts(got[i] as f64, stored(format, result))
        };
        assert!(
            good,
            "{what}, result {i}: {} for {result}, {tolerance:e} accepted",
            got[i]
        );
    }
    assert_eq!(count, got.len(), "{what}: some results were not judged");
}

/// Threads of a group, which is also the number of values that a head of linear attention has.
pub const VALUES: u32 = glsl::THREADS;
/// Added to the mean of the squares of a row before its root is taken.
pub const FLOOR: &str = "0.000001";

/// A program: some streams are mixed, then normalized, as before each layer of a model.
#[derive(Debug, Clone, Copy)]
pub struct Streams {
    pub rows: u32,
    pub width: u32,
    pub streams: u32,
}

impl Streams {
    fn program(&self, values: &[&str], lines: &str) -> Program {
        let Streams {
            rows,
            width,
            streams: count,
        } = *self;
        let give = |name: &&str| match *name {
            "streams" => format!("give streams half {width} x {}\n", rows * count),
            "weights" => format!("give weights single {count} x {rows}\n"),
            "gains" => format!("give gains single 1 x {rows}\n"),
            "scale" => format!("give scale half {width} x 1\n"),
            name => format!("give {name} half {width} x {rows}\n"),
        };
        program(&(values.iter().map(give).collect::<String>() + lines))
    }

    pub fn mix(&self) -> Program {
        self.program(
            &["streams", "weights"],
            "want mixed = mix(streams, weights)",
        )
    }

    pub fn norm(&self) -> Program {
        self.program(
            &["mixed", "scale"],
            &format!("want result = rms_norm(mixed, scale, floor = {FLOOR})"),
        )
    }

    pub fn both(&self) -> Program {
        let line = format!("want result = rms_norm(mix(streams, weights), scale, floor = {FLOOR})");
        self.program(&["streams", "weights", "scale"], &line)
    }

    /// The same, then each row is multiplied by its own number: a mix of one stream.
    pub fn three(&self) -> Program {
        let lines = format!(
            "mixed = mix(streams, weights)\nresult = rms_norm(mixed, scale, floor = {FLOOR})\nwant last = mix(result, gains)"
        );
        self.program(&["streams", "weights", "scale", "gains"], &lines)
    }
}

/// Reads a program after its first line, which is always the same.
pub fn program(lines: &str) -> Program {
    let text = format!("trognon program 1\n{lines}");
    Known::own()
        .read(&text)
        .unwrap_or_else(|mistake| panic!("{mistake:?}\n{text}"))
}

/// A program: a matrix product gives the values of linear attention.
#[derive(Debug, Clone, Copy)]
pub struct Layer {
    pub tokens: u32,
    pub terms: u32,
    pub heads: u32,
    pub key: u32,
    pub corrections: u32,
}

impl Layer {
    /// The values of a token, which are the columns of the product.
    pub fn results(&self) -> u32 {
        self.heads * self.corrections * VALUES
    }

    fn program(&self, from: &str, lines: &str) -> Program {
        let Layer {
            tokens,
            terms,
            heads,
            key,
            corrections,
        } = *self;
        let given = match from {
            "input" => {
                let results = self.results();
                format!(
                    "give input half {terms} x {tokens}\ngive weights half {terms} x {results}\n"
                )
            }
            _ => format!("give values half {} x {tokens}\n", self.results()),
        };
        let rest = format!(
            "give queries half {} x {tokens}\ngive keys half {} x {tokens}\ngive keep single {heads} x {tokens}\ngive strength single {} x {tokens}\ngive state single {key} x {}\n",
            heads * key,
            heads * corrections * key,
            heads * corrections,
            heads * VALUES
        );
        program(&(given + if lines.contains("state") { &rest } else { "" } + lines))
    }

    pub fn product(&self) -> Program {
        self.program("input", "want values = matrix_product(input, weights)")
    }

    pub fn attention(&self) -> Program {
        self.program(
            "values",
            "want result, state = linear_attention(queries, keys, values, keep, strength, state)",
        )
    }

    pub fn both(&self) -> Program {
        let product = "values = matrix_product(input, weights)";
        self.program(
            "input",
            &format!(
                "{product}\nwant result, state = linear_attention(queries, keys, values, keep, strength, state)"
            ),
        )
    }
}

/// The graphics card, with these features only, when it has them. On a processor, those that the
/// variable does not name are left out too.
pub fn card_with(features: &[&str]) -> Device {
    match std::env::var("TROGNON_TEST_ON_PROCESSOR") {
        Ok(able) => {
            let able: Vec<&str> = able.split_whitespace().collect();
            let features: Vec<&str> = features
                .iter()
                .copied()
                .filter(|f| able.contains(f))
                .collect();
            Device::open_with(&features, true).unwrap()
        }
        Err(_) => Device::open_with(features, false).unwrap(),
    }
}

/// The graphics card, with all that it has. When the variable `TROGNON_TEST_ON_PROCESSOR` is set,
/// the tests run on a processor that imitates one. The variable names the features to use, or none
/// of them, and the tests then only use what every card has.
pub fn card() -> Device {
    match std::env::var_os("TROGNON_TEST_ON_PROCESSOR") {
        Some(_) => card_with(&glsl::FEATURES),
        None => Device::open().unwrap(),
    }
}

/// Every way this backend has to calculate a program: parts that hold each operation once.
pub fn ways(program: &Program) -> Vec<Vec<Schedule>> {
    ways_with(program, &glsl::FEATURES)
}

/// The same, on a card with these features.
pub fn ways_with(program: &Program, features: &[&str]) -> Vec<Vec<Schedule>> {
    let parts = glsl::parts(&Known::own(), program, features);
    let mut found = vec![];
    let mut open: Vec<Vec<usize>> = vec![vec![]];
    while let Some(chosen) = open.pop() {
        let done = |o: &usize| chosen.iter().any(|p| parts[*p].operations.contains(o));
        let Some(next) = (0..program.operations.len()).find(|o| !done(o)) else {
            // Nothing when two of them need each other.
            let time = |p| chosen.contains(&p).then_some(Duration::from_micros(1));
            let times: Vec<_> = (0..parts.len()).map(time).collect();
            if let Some((order, _)) = fastest(program, &parts, &times) {
                found.push(order.iter().map(|p| parts[*p].schedule.clone()).collect());
            }
            continue;
        };
        let fits = |p: &usize| {
            let operations = &parts[*p].operations;
            operations.contains(&next) && !operations.iter().any(done)
        };
        let wider = (0..parts.len())
            .filter(fits)
            .map(|p| [&chosen[..], &[p]].concat());
        open.extend(wider);
    }
    assert!(!found.is_empty(), "no way to calculate {program:?}");
    found
}

fn bytes_of(device: &Device, codes: Vec<f32>) -> Rc<Buffer> {
    let buffer = device.buffer(codes.len()).unwrap();
    buffer.write(&codes.iter().map(|c| *c as u8).collect::<Vec<u8>>());
    Rc::new(buffer)
}

/// One way to calculate a program, ready to run on numbers.
pub struct Ready {
    /// Its kernels, with their settings.
    pub what: String,
    program: Program,
    kernels: Vec<(Rc<Pipeline>, Vec<String>, [u32; 3])>,
}

pub fn ready(device: &Device, program: &Program, variant: &[Schedule]) -> Ready {
    let kernels = variant.iter().map(|schedule| {
        let glsl = glsl::write(&Known::own(), schedule, device.features()).unwrap();
        let code = glsl::words(&glsl::compile(&glsl).unwrap_or_else(|r| match r {
            glsl::Refusal::Compiler { said, .. } => panic!("{said}\n{glsl}"),
            other => panic!("{other:?}"),
        }));
        let names: Vec<_> = glsl::buffers(schedule)
            .iter()
            .map(|n| n.to_string())
            .collect();
        let kernel = device.pipeline(&code, names.len(), 0).unwrap();
        (Rc::new(kernel), names, glsl::groups(schedule))
    });
    let named = variant.iter().map(|s| {
        let kernels = s.kernels.iter();
        let kernels: Vec<_> = kernels
            .map(|k| format!("{} {:?}", k.name, k.settings))
            .collect();
        kernels.join(" with ")
    });
    Ready {
        what: named.collect::<Vec<_>>().join(", then "),
        program: program.clone(),
        kernels: kernels.collect(),
    }
}

impl Ready {
    /// Gives the results of the program, in their order. What the program does not give is
    /// filled with invalid numbers, so that a number never written shows.
    pub fn run(&self, device: &Device, given: &[(&str, &[f32])]) -> Vec<Vec<f32>> {
        let memory = self.memory(device, given);
        self.launches(device, &memory, 1).run().unwrap();
        let read = |id: &usize| match self.program.values[*id].kind {
            Kind::Single => memory[*id].read(),
            Kind::Whole => {
                let numbers = memory[*id].read::<u32>();
                numbers.into_iter().map(|n| n as f32).collect()
            }
            Kind::Half => read_halves(&memory[*id]),
            kind => {
                let value = &self.program.values[*id];
                let mut numbers = decoded(kind, &memory[*id].read::<u8>());
                numbers.truncate((value.row * value.rows) as usize);
                numbers.iter().map(|x| *x as f32).collect()
            }
        };
        self.program.results.iter().map(read).collect()
    }

    /// The whole calculation, several times in a row, to measure it.
    pub fn plan(&self, device: &Device, given: &[(&str, &[f32])], repeats: usize) -> Plan {
        self.launches(device, &self.memory(device, given), repeats)
    }

    fn memory(&self, device: &Device, given: &[(&str, &[f32])]) -> Vec<Rc<Buffer>> {
        (0..self.program.values.len())
            .map(|id| {
                let value = &self.program.values[id];
                let size = (value.row * value.rows) as usize;
                let numbers = given.iter().find(|g| g.0 == value.name).map(|g| g.1);
                let nothing = vec![f32::NAN; if numbers.is_none() { size } else { 0 }];
                let numbers = numbers.unwrap_or(&nothing);
                assert_eq!(numbers.len(), size, "{}", value.name);
                match value.kind {
                    Kind::Single => singles(device, numbers),
                    Kind::Whole => {
                        let buffer = device.buffer(size * 4).unwrap();
                        // What was never written is a place that no value has.
                        let whole = |x: &f32| if x.is_nan() { u32::MAX } else { *x as u32 };
                        buffer.write(&numbers.iter().map(whole).collect::<Vec<u32>>());
                        Rc::new(buffer)
                    }
                    // Each number given is a code. An invalid number stands for what was never
                    // written. It becomes the code 255, which holds no number, or the code 15 in 4
                    // bits, where every code holds a number.
                    Kind::Quarter | Kind::Power => {
                        let code = |x: &f32| if x.is_nan() { 255.0 } else { *x };
                        bytes_of(device, numbers.iter().map(code).collect())
                    }
                    Kind::Eighth => {
                        let code = |x: &f32| if x.is_nan() { 15.0 } else { *x };
                        let two = |two: &[f32]| code(&two[0]) + 16.0 * two.get(1).map_or(0.0, code);
                        bytes_of(device, numbers.chunks(2).map(two).collect())
                    }
                    _ => halves(device, numbers),
                }
            })
            .collect()
    }

    fn launches(&self, device: &Device, memory: &[Rc<Buffer>], repeats: usize) -> Plan {
        let at = |name: &String| {
            self.program
                .values
                .iter()
                .position(|v| v.name == *name)
                .unwrap()
        };
        let buffers: Vec<Vec<_>> = self
            .kernels
            .iter()
            .map(|k| k.1.iter().map(|n| memory[at(n)].clone()).collect())
            .collect();
        let launches: Vec<_> = self
            .kernels
            .iter()
            .zip(&buffers)
            .map(|((kernel, _, groups), buffers)| Launch {
                pipeline: kernel,
                buffers,
                constants: &[],
                groups: *groups,
            })
            .collect();
        device.plan(&launches.repeat(repeats)).unwrap()
    }
}

/// The numbers that these codes stand for. A code that holds no number gives an invalid number.
pub fn decoded(kind: Kind, bytes: &[u8]) -> Vec<f64> {
    let number = |code| reference::number_of(kind, code).unwrap_or(f64::NAN);
    match kind {
        Kind::Eighth => {
            let two = |b: &u8| [number(b & 15), number(b >> 4)];
            bytes.iter().flat_map(two).collect()
        }
        _ => bytes.iter().map(|b| number(*b)).collect(),
    }
}

pub fn wide(x: &[f32]) -> Vec<f64> {
    x.iter().map(|x| *x as f64).collect()
}

pub fn halves(device: &Device, numbers: &[f32]) -> Rc<Buffer> {
    let buffer = device.buffer(numbers.len() * 2).unwrap();
    buffer.write(&numbers.iter().map(|x| half::from(*x)).collect::<Vec<u16>>());
    Rc::new(buffer)
}

pub fn singles(device: &Device, numbers: &[f32]) -> Rc<Buffer> {
    let buffer = device.buffer(numbers.len() * 4).unwrap();
    buffer.write(numbers);
    Rc::new(buffer)
}

pub fn read_halves(buffer: &Buffer) -> Vec<f32> {
    buffer.read::<u16>().into_iter().map(half::to).collect()
}

/// The numbers linear attention takes besides the values.
pub struct Rest {
    /// Each one of length one, as a model gives them. The keys too.
    pub queries: Vec<f32>,
    pub keys: Vec<f32>,
    pub keep: Vec<f32>,
    pub strength: Vec<f32>,
    pub state: Vec<f32>,
}

pub fn rest(layer: &Layer, random: &mut Random) -> Rest {
    let (tokens, heads) = (layer.tokens as usize, layer.heads as usize);
    let state = heads * (VALUES * layer.key) as usize;
    let mut normal = |count: usize| {
        let mut all = random.halves(tokens * heads * count * layer.key as usize, 1.0);
        for key in all.chunks_mut(layer.key as usize) {
            let length = key.iter().map(|x| x * x).sum::<f32>().sqrt();
            key.iter_mut()
                .for_each(|x| *x = half::to(half::from(*x / length)));
        }
        all
    };
    Rest {
        queries: normal(1),
        keys: normal(layer.corrections as usize),
        keep: (0..tokens * heads)
            .map(|_| 0.8 + 0.2 * random.share())
            .collect(),
        strength: (0..tokens * heads * layer.corrections as usize)
            .map(|_| random.share())
            .collect(),
        state: (0..state).map(|_| random.share() - 0.5).collect(),
    }
}
