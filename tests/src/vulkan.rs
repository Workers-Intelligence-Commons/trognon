//! The backend for all graphics cards, through Vulkan.

use crate::{Backend, Calculation, Folder, Machine, Prepared, not_tested, reference::decoded};
use std::{collections::BTreeMap, rc::Rc, time::Duration};
use trognon_gen::{
    kernel::Kernel,
    parts::Part,
    program::Program,
    schedule::{Kind, Schedule},
};
use trognon_vulkan::{
    Buffer, Device, Launch, Pipeline, Plan, glsl, half, known::Known, runner::Runner,
    workshop::Workshop,
};

pub struct Vulkan;

impl Backend for Vulkan {
    fn folder(&self) -> &'static str {
        "spirv"
    }

    fn kernels(&self) -> Vec<Kernel> {
        Known::own().kernels.clone()
    }

    fn open(&self, without: &[&str]) -> Box<dyn Machine> {
        let features = glsl::FEATURES.into_iter();
        let features: Vec<&str> = features.filter(|f| !without.contains(f)).collect();
        let folder = Folder::new();
        Box::new(Card {
            workshop: Rc::new(Workshop::open(card_with(&features), &folder.0).unwrap()),
            _folder: folder,
        })
    }
}

struct Card {
    workshop: Rc<Workshop>,
    /// Removed with the card.
    _folder: Folder,
}

/// How often a program runs in a row, because one run is too short to be measured well.
const REPEATS: usize = 64;

impl Machine for Card {
    fn kernels(&self) -> Vec<Kernel> {
        let has = |u: &String| self.workshop.device.features().contains(&u.as_str());
        let mut kernels = Vulkan.kernels();
        kernels.retain(|k| k.uses.iter().all(has));
        kernels
    }

    fn says_times(&self) -> bool {
        // The times of a processor that imitates a card say nothing of a card.
        std::env::var_os("TROGNON_TEST_ON_PROCESSOR").is_none()
    }

    fn parts(&self, program: &Program) -> Vec<Part> {
        let device = &self.workshop.device;
        let mut parts = glsl::parts(&Known::own(), program, device.features());
        parts.retain(|part| {
            let fits =
                glsl::group_memory(&part.schedule, device.features()) <= device.group_memory();
            if !fits {
                let kernels = part.schedule.kernels.iter().map(|k| &k.source[..]);
                let kernels = kernels.collect::<Vec<_>>().join(" with ");
                not_tested(&format!(
                    "`{kernels}` of `spirv` for some sizes: a group of this card has too little memory"
                ));
            }
            fits
        });
        parts
    }

    fn ready(&self, program: &Program, way: &[Schedule]) -> Box<dyn Calculation> {
        let device = self.workshop.device.clone();
        let ready = ready(&device, program, way);
        Box::new(OnCard { device, ready })
    }

    fn chosen(&self, program: &Program) -> Vec<(Part, Duration)> {
        let prepared = self.workshop.prepare(program).unwrap();
        let part = |p: &usize| (prepared.parts[*p].clone(), prepared.times[*p].unwrap());
        prepared.chosen.iter().map(part).collect()
    }

    fn prepared(&self, text: &str) -> Box<dyn Prepared> {
        let program = crate::read(text).unwrap_or_else(|mistake| panic!("{mistake}"));
        let runner = Runner::new(self.workshop.clone(), program, BTreeMap::new());
        Box::new(runner.unwrap_or_else(|e| panic!("{e:?}")))
    }
}

struct OnCard {
    device: Rc<Device>,
    ready: Ready,
}

impl Calculation for OnCard {
    fn what(&self) -> &str {
        &self.ready.what
    }

    fn run(&self, given: &[(&str, &[f32])]) -> Vec<Vec<f32>> {
        self.ready.run(&self.device, given)
    }

    fn timed(&self, given: &[(&str, &[f32])]) -> Box<dyn Fn() -> Duration> {
        let plan = self.ready.plan(&self.device, given, REPEATS);
        Box::new(move || plan.run().unwrap() / REPEATS as u32)
    }
}

impl Prepared for Runner {
    fn run(&self, given: &[Option<&[u8]>]) {
        for (held, numbers) in self.given().zip(given) {
            if let Some(numbers) = numbers {
                held.write(numbers);
            }
        }
        Runner::run(self).unwrap();
    }

    fn read(&self, result: usize, bytes: &mut [u8]) {
        self.wanted().nth(result).unwrap().read(bytes);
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
