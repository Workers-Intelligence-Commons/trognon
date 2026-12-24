//! The backend for all graphics cards, through Vulkan.

use crate::{Backend, Machine, reference};
use std::{path::Path, rc::Rc, time::Duration};
use trognon_gen::{
    kernel::Kernel,
    program::Program,
    schedule::{Kind, Schedule},
};
use trognon_vulkan::{
    Buffer, Device, Launch, Pipeline, Plan, glsl, half, known::Known, workshop::Workshop,
};

pub struct Vulkan;

impl Backend for Vulkan {
    fn folder(&self) -> &'static str {
        "spirv"
    }

    fn kernels(&self) -> Vec<Kernel> {
        Known::own().kernels.clone()
    }

    fn open(&self, memory: &Path) -> Option<Box<dyn Machine>> {
        // The times of a processor that imitates a card say nothing of a card.
        if std::env::var_os("TROGNON_TEST_ON_PROCESSOR").is_some() {
            return None;
        }
        Some(Box::new(Card {
            workshop: Workshop::open(card(), memory).unwrap(),
            device: card(),
        }))
    }
}

struct Card {
    workshop: Workshop,
    /// The workshop keeps its own, and remembers the time of a program instead of running it again.
    device: Device,
}

/// How often a program runs in a row, because one run is too short to be measured well.
const REPEATS: usize = 64;

impl Machine for Card {
    fn has_what_it_uses(&self, kernel: &Kernel) -> bool {
        let has = |u: &String| self.device.features().contains(&u.as_str());
        kernel.uses.iter().all(has)
    }

    fn chosen(&self, program: &Program) -> Vec<Schedule> {
        let prepared = self.workshop.prepare(program).unwrap();
        let parts = prepared.chosen.iter();
        parts.map(|p| prepared.parts[*p].schedule.clone()).collect()
    }

    fn ready(&self, program: &Program, given: &[Vec<f32>]) -> Box<dyn Fn() -> Duration> {
        let names = program.given.iter().map(|id| &program.values[*id].name[..]);
        let given: Vec<_> = names.zip(given.iter().map(|n| &n[..])).collect();
        let ready = ready(&self.device, program, &self.chosen(program));
        let plan = ready.plan(&self.device, &given, REPEATS);
        Box::new(move || plan.run().unwrap() / REPEATS as u32)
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
