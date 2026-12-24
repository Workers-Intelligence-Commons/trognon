//! What the tests and the measurements share: numbers to calculate with, and the way from a
//! program to kernels on the graphics card.
#![allow(dead_code, unused_imports)]

use trognon_gen::{program::Program, schedule::Schedule};
pub use trognon_tests::{
    EXACT, Expected, FLOOR, NUMBERS, Numbers, Random, Streams, draw, every_way, judge, judge_as,
    program, reference,
    reference::decoded,
    vulkan::{Ready, card, card_with, halves, read_halves, ready, singles},
    wide,
};
use trognon_vulkan::{glsl, half, known::Known};

/// Threads of a group, which is also the number of values that a head of linear attention has.
pub const VALUES: u32 = glsl::THREADS;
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
    every_way(program, &glsl::parts(&Known::own(), program, features))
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
