//! What the tests and the measurements share: numbers to calculate with, and the way from a
//! program to kernels on the graphics card.
#![allow(dead_code, unused_imports)]

use std::time::Duration;
use trognon_gen::{parts::fastest, program::Program, schedule::Schedule};
use trognon_spec::tolerance::{F16, Format, stored};
pub use trognon_tests::{
    EXACT, Expected, Numbers, Random, draw, reference,
    vulkan::{Ready, card, card_with, decoded, halves, read_halves, ready, singles},
    wide,
};
use trognon_vulkan::{glsl, half, known::Known};

pub const NUMBERS: [Numbers; 6] = [
    Numbers::Whole,
    Numbers::Ordinary,
    Numbers::Huge,
    Numbers::Tiny,
    Numbers::Spread,
    Numbers::Zero,
];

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
