//! What the tests and the measurements share: numbers to calculate with, and
//! the way from a composition to a kernel on the graphics card.
#![allow(dead_code)]

use std::rc::Rc;
use trognon_gen::{
    assembly::Composition,
    compositions::{Layer, VALUES},
};
use trognon_spec::tolerance::{F16, stored};
use trognon_vulkan::{Buffer, Device, Kernel, Launch, compose, half};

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

pub struct Ready {
    pub kernel: Rc<Kernel>,
    pub groups: [u32; 3],
}

impl Ready {
    pub fn run(&self, device: &Device, buffers: &[Rc<Buffer>]) {
        let launch = Launch {
            kernel: &self.kernel,
            buffers,
            constants: &[],
            groups: self.groups,
        };
        device.plan(&[launch]).unwrap().run().unwrap();
    }
}

/// A place for `n` results, filled with invalid numbers so that a result never written shows.
pub fn empty(device: &Device, n: usize) -> Rc<Buffer> {
    halves(device, &vec![f32::NAN; n])
}

pub fn wide(x: &[f32]) -> Vec<f64> {
    x.iter().map(|x| *x as f64).collect()
}

pub fn ready(device: &Device, text: &str) -> Ready {
    let composition = Composition::parse(text).unwrap_or_else(|m| panic!("{m:?} in\n{text}"));
    let glsl = compose::glsl(&composition).unwrap();
    let code = compose::words(&compose::compile(&glsl).unwrap_or_else(|r| panic!("{r:?}\n{glsl}")));
    let buffers = compose::buffers(&composition).len();
    let kernel = device.kernel(&code, buffers, 0, compose::THREADS).unwrap();
    Ready {
        kernel: Rc::new(kernel),
        groups: compose::groups(&composition),
    }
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
