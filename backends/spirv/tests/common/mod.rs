//! What the tests and the measurements share: numbers to calculate with, and
//! the way from a program to
//! kernels on the graphics card.
#![allow(dead_code)]

use std::rc::Rc;
use trognon_gen::{
    assembly::Kind,
    graph::{Graph, Operation::*},
    join::variants,
};
use trognon_spec::tolerance::{F16, stored};
use trognon_vulkan::{
    Buffer, Device, Kernel, Launch, Plan, bricks, compose, half, workshop::Variant,
};

pub struct Random(pub u64);

impl Random {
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
}

pub const NUMBERS: [Numbers; 5] = [
    Numbers::Ordinary,
    Numbers::Huge,
    Numbers::Tiny,
    Numbers::Spread,
    Numbers::Zero,
];

/// The result of the reference, and how far a kernel may be from it.
pub struct Expected {
    pub result: f64,
    pub tolerance: f64,
}

/// Judges results stored in 16 bits. One too large for them has to be infinite,
/// with the right sign. An invalid number is always refused.
pub fn judge(what: &str, got: &[f32], expected: impl IntoIterator<Item = Expected>) {
    const TOO_LARGE: f64 = 65520.0;
    let mut count = 0;
    for (i, Expected { result, tolerance }) in expected.into_iter().enumerate() {
        let far = got[i] as f64 - result;
        let good = if got[i].is_infinite() {
            result.abs() + tolerance >= TOO_LARGE && got[i].is_sign_positive() == (result > 0.0)
        } else {
            far.abs() <= tolerance + stored(F16, result)
        };
        assert!(
            good,
            "{what}, result {i}: {} for {result}, {tolerance:e} accepted",
            got[i]
        );
        count += 1;
    }
    assert_eq!(count, got.len(), "{what}: some results were not judged");
}

/// Threads of a group, which is also the number of values that a head of linear attention has.
pub const VALUES: u32 = compose::THREADS;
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
    pub fn mix(&self) -> Graph {
        let mut graph = Graph::default();
        let Streams {
            rows,
            width,
            streams: count,
        } = *self;
        let streams = graph.value("streams", Kind::Half4, width, rows * count);
        let weights = graph.value("weights", Kind::Single, count, rows);
        let result = graph.value("mixed", Kind::Half4, width, rows);
        graph.operations = vec![Mix {
            streams,
            weights,
            result,
        }];
        graph.results = vec![result];
        graph
    }

    pub fn norm(&self) -> Graph {
        let mut graph = Graph::default();
        let input = graph.value("mixed", Kind::Half4, self.width, self.rows);
        let scale = graph.value("scale", Kind::Half4, self.width, 1);
        let result = graph.value("result", Kind::Half4, self.width, self.rows);
        graph.operations = vec![RmsNorm {
            input,
            scale,
            floor: FLOOR.to_string(),
            result,
        }];
        graph.results = vec![result];
        graph
    }

    pub fn both(&self) -> Graph {
        let mut graph = self.mix();
        let input = graph.results[0];
        let scale = graph.value("scale", Kind::Half4, self.width, 1);
        let result = graph.value("result", Kind::Half4, self.width, self.rows);
        graph.operations.push(RmsNorm {
            input,
            scale,
            floor: FLOOR.to_string(),
            result,
        });
        graph.results = vec![result];
        graph
    }

    /// The same, then each row is multiplied by its own number: a mix of one stream.
    pub fn three(&self) -> Graph {
        let mut graph = self.both();
        let streams = graph.results[0];
        let weights = graph.value("gains", Kind::Single, 1, self.rows);
        let result = graph.value("last", Kind::Half4, self.width, self.rows);
        graph.operations.push(Mix {
            streams,
            weights,
            result,
        });
        graph.results = vec![result];
        graph
    }
}

/// A program: a matrix product gives the queries, keys and values of linear attention.
#[derive(Debug, Clone, Copy)]
pub struct Layer {
    pub tokens: u32,
    pub terms: u32,
    pub heads: u32,
    pub key: u32,
    pub corrections: u32,
}

impl Layer {
    /// Numbers one head takes from the product: a query, then keys, then values.
    pub fn per_head(&self) -> u32 {
        self.key + self.corrections * (self.key + VALUES)
    }

    pub fn results(&self) -> u32 {
        self.heads * self.per_head()
    }

    pub fn product(&self) -> Graph {
        let mut graph = Graph::default();
        let left = graph.value("input", Kind::Half4, self.terms, self.tokens);
        let right = graph.value("weights", Kind::Half4, 16, self.results() / 16 * self.terms);
        let result = graph.value("mixed", Kind::Half4, self.results(), self.tokens);
        graph.operations = vec![MatrixProduct {
            left,
            right,
            result,
        }];
        graph.results = vec![result];
        graph
    }

    fn add_attention(&self, graph: &mut Graph, input: usize) {
        let Layer {
            tokens,
            heads,
            key,
            corrections,
            ..
        } = *self;
        let keep = graph.value("keep", Kind::Single, heads, tokens);
        let strength = graph.value("strength", Kind::Single, heads * corrections, tokens);
        let state = graph.value("state", Kind::Single, key, heads * VALUES);
        let result = graph.value("result", Kind::Half, heads * VALUES, tokens);
        graph.operations.push(LinearAttention {
            input,
            keep,
            strength,
            state,
            result,
        });
        graph.results = vec![result, state];
    }

    pub fn attention(&self) -> Graph {
        let mut graph = Graph::default();
        let input = graph.value("mixed", Kind::Half4, self.results(), self.tokens);
        self.add_attention(&mut graph, input);
        graph
    }

    pub fn both(&self) -> Graph {
        let mut graph = self.product();
        let input = graph.results[0];
        self.add_attention(&mut graph, input);
        graph
    }
}

/// Every way this backend has to calculate a graph.
pub fn ways(graph: &Graph) -> Vec<Variant> {
    let works: Vec<_> = (0..graph.operations.len())
        .map(|o| bricks::works(graph, o))
        .collect();
    let found = variants(graph, &works);
    assert!(!found.is_empty(), "no way to calculate {graph:?}");
    found
}

/// One way to calculate a graph, ready to run on numbers.
pub struct Ready {
    graph: Graph,
    kernels: Vec<(Rc<Kernel>, Vec<String>, [u32; 3])>,
}

pub fn ready(device: &Device, graph: &Graph, variant: &Variant) -> Ready {
    let kernels = variant.iter().map(|composition| {
        let glsl = compose::glsl(composition).unwrap();
        let code =
            compose::words(&compose::compile(&glsl).unwrap_or_else(|r| panic!("{r:?}\n{glsl}")));
        let names: Vec<_> = compose::buffers(composition)
            .iter()
            .map(|n| n.to_string())
            .collect();
        let kernel = device
            .kernel(&code, names.len(), 0, compose::THREADS)
            .unwrap();
        (Rc::new(kernel), names, compose::groups(composition))
    });
    Ready {
        graph: graph.clone(),
        kernels: kernels.collect(),
    }
}

impl Ready {
    /// Gives the results of the graph, in their order. What the program does not give is
    /// filled with invalid numbers, so that a number never written shows.
    pub fn run(&self, device: &Device, given: &[(&str, &[f32])]) -> Vec<Vec<f32>> {
        let memory = self.memory(device, given);
        self.launches(device, &memory, 1).run().unwrap();
        let read = |id: &usize| match self.graph.values[*id].kind {
            Kind::Single => memory[*id].read(),
            _ => read_halves(&memory[*id]),
        };
        self.graph.results.iter().map(read).collect()
    }

    /// The whole calculation, several times in a row, to measure it.
    pub fn plan(&self, device: &Device, given: &[(&str, &[f32])], repeats: usize) -> Plan {
        self.launches(device, &self.memory(device, given), repeats)
    }

    fn memory(&self, device: &Device, given: &[(&str, &[f32])]) -> Vec<Rc<Buffer>> {
        (0..self.graph.values.len())
            .map(|id| {
                let value = &self.graph.values[id];
                let size = (self.graph.row(id) * self.graph.rows(id)) as usize;
                let numbers = given.iter().find(|g| g.0 == value.name).map(|g| g.1);
                let nothing = vec![f32::NAN; if numbers.is_none() { size } else { 0 }];
                let numbers = numbers.unwrap_or(&nothing);
                assert_eq!(numbers.len(), size, "{}", value.name);
                if value.kind == Kind::Single {
                    singles(device, numbers)
                } else {
                    halves(device, numbers)
                }
            })
            .collect()
    }

    fn launches(&self, device: &Device, memory: &[Rc<Buffer>], repeats: usize) -> Plan {
        let at = |name: &String| {
            self.graph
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
                kernel,
                buffers,
                constants: &[],
                groups: *groups,
            })
            .collect();
        device.plan(&launches.repeat(repeats)).unwrap()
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

/// `weights[column][term]`, packed as the product reads them.
pub fn packed(layer: &Layer, weights: &[f32]) -> Vec<f32> {
    let (terms, results) = (layer.terms as usize, layer.results() as usize);
    let mut packed = vec![0.0; weights.len()];
    for column in 0..results {
        for term in 0..terms {
            packed[(column / 16 * terms + term) * 16 + column % 16] =
                weights[column * terms + term];
        }
    }
    packed
}

/// The numbers linear attention takes besides queries, keys and values.
pub struct Rest {
    pub keep: Vec<f32>,
    pub strength: Vec<f32>,
    pub state: Vec<f32>,
}

pub fn rest(layer: &Layer, random: &mut Random) -> Rest {
    let (tokens, heads) = (layer.tokens as usize, layer.heads as usize);
    let state = heads * (VALUES * layer.key) as usize;
    Rest {
        keep: (0..tokens * heads)
            .map(|_| 0.8 + 0.2 * random.share())
            .collect(),
        strength: (0..tokens * heads * layer.corrections as usize)
            .map(|_| random.share())
            .collect(),
        state: (0..state).map(|_| random.share() - 0.5).collect(),
    }
}
