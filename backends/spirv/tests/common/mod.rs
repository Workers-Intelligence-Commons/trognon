//! What the tests and the measurements share: numbers to calculate with, and
//! the way from a composition to a kernel on the graphics card.
#![allow(dead_code)]

use std::rc::Rc;
use trognon_gen::{
    assembly::Composition,
    compositions::{Layer, VALUES},
};
use trognon_vulkan::{Buffer, Device, Kernel, compose, half};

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
    pub fn whole(&mut self, n: usize, largest: u64) -> Vec<f32> {
        (0..n)
            .map(|_| (self.next() % (2 * largest + 1)) as f32 - largest as f32)
            .collect()
    }
}

pub struct Ready {
    pub kernel: Rc<Kernel>,
    pub groups: [u32; 3],
}

pub fn ready(device: &Device, text: &str) -> Ready {
    let composition = Composition::parse(text).unwrap_or_else(|m| panic!("{m:?} in\n{text}"));
    let glsl = compose::glsl(&composition).unwrap();
    let code = compose::compile(&glsl).unwrap_or_else(|r| panic!("{r:?}\n{glsl}"));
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
