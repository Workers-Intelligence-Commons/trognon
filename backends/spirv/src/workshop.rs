//! Makes the kernels of a calculation, measures the variants on this card, and
//! remembers both (ADR 0010, ADR 0027).

use crate::{
    Buffer, Device, Failure, Kernel, Launch, Plan, bricks,
    compose::{self, Refusal},
};
use std::{collections::BTreeMap, io, path::Path, rc::Rc, time::Duration};
use trognon_gen::{
    assembly::{Composition, Kind, Place, Value},
    graph::Graph,
    join::variants,
};
use trognon_registry::{race::race, store::Store};

/// Compositions that run in order. Two values in memory with the same name are the same.
pub type Variant = Vec<Composition>;

pub struct Workshop {
    pub device: Device,
    kernels: Store,
    choices: Store,
    /// The compiler, when this machine has one.
    compiler: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub best: usize,
    /// The time of each variant, or nothing for one that this card cannot run.
    pub times: Vec<Option<Duration>>,
    /// Whether it comes from an earlier measurement.
    pub remembered: bool,
}

#[derive(Debug)]
pub enum Trouble {
    Refused(Refusal),
    Card(Failure),
    Store(io::Error),
    /// Two compositions give different sizes to the value of this name.
    SizesDiffer(String),
    /// This card can run none of the variants.
    NothingRuns,
}

impl From<Refusal> for Trouble {
    fn from(refusal: Refusal) -> Trouble {
        Trouble::Refused(refusal)
    }
}
impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Trouble {
        Trouble::Card(failure)
    }
}
impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Trouble {
        Trouble::Store(error)
    }
}

/// A measurement lasts at least this long, by launching short variants again and again.
const LONG_ENOUGH: Duration = Duration::from_micros(200);
const MOST_REPEATS: u32 = 64;
/// Compilers at work at the same time, so that the machine stays usable.
const COMPILERS: usize = 4;

struct Ready {
    kernel: Rc<Kernel>,
    buffers: Vec<Rc<Buffer>>,
    groups: [u32; 3],
}

impl Workshop {
    /// Keeps what it makes in `folder`.
    pub fn open(device: Device, folder: &Path) -> Result<Workshop, Trouble> {
        Ok(Workshop {
            device,
            kernels: Store::open(&folder.join("kernels"))?,
            choices: Store::open(&folder.join("choices"))?,
            compiler: compose::compiler(),
        })
    }

    /// What was made with another compiler is made again, unless this machine has none.
    fn is_current(&self, tool: &str) -> bool {
        self.compiler
            .as_deref()
            .is_none_or(|compiler| compiler == tool)
    }

    /// The compiled kernels, in the order of their sources. Compiles only what was never compiled.
    fn compiled(&self, sources: &[&str]) -> Result<Vec<Vec<u8>>, Trouble> {
        let mut codes: Vec<Option<Vec<u8>>> = sources
            .iter()
            .map(|source| {
                let kept = self.kernels.find(source.as_bytes())?;
                self.is_current(&kept.tool).then_some(kept.bytes)
            })
            .collect();
        let mut missing: Vec<_> = codes
            .iter_mut()
            .zip(sources)
            .filter(|(c, _)| c.is_none())
            .collect();
        for some in missing.chunks_mut(COMPILERS) {
            let made: Vec<_> = std::thread::scope(|scope| {
                let work: Vec<_> = some
                    .iter()
                    .map(|(_, source)| scope.spawn(|| compose::compile(source)))
                    .collect();
                work.into_iter().map(|w| w.join().unwrap()).collect()
            });
            for ((code, source), made) in some.iter_mut().zip(made) {
                let made = made?;
                let tool = self.compiler.as_deref().unwrap_or("");
                self.kernels.keep(source.as_bytes(), &made, tool)?;
                **code = Some(made);
            }
        }
        Ok(codes.into_iter().map(|c| c.unwrap()).collect())
    }

    /// Loads one composition, ready to be launched with its values in memory in order.
    pub fn kernel(&self, composition: &Composition) -> Result<Kernel, Trouble> {
        let source = compose::glsl(composition)?;
        let code = self.compiled(&[&source])?;
        self.load(composition, &code[0])
    }

    fn load(&self, composition: &Composition, code: &[u8]) -> Result<Kernel, Trouble> {
        let buffers = compose::buffers(composition).len();
        Ok(self
            .device
            .kernel(&compose::words(code), buffers, 0, compose::THREADS)?)
    }

    /// Every way this backend knows to calculate a graph.
    pub fn variants(&self, graph: &Graph) -> Vec<Variant> {
        let works: Vec<_> = (0..graph.operations.len())
            .map(|o| bricks::works(graph, o))
            .collect();
        variants(graph, &works)
    }

    /// Finds the fastest variant on this card, by measuring them the first time only.
    pub fn choose(&self, variants: &[Variant]) -> Result<Choice, Trouble> {
        let sources: Vec<Vec<String>> = variants
            .iter()
            .map(|v| v.iter().map(compose::glsl).collect())
            .collect::<Result<_, _>>()?;
        let question = self.question(variants, &sources);
        if let Some(kept) = self.choices.find(&question)
            && self.is_current(&kept.tool)
            && let Some(times) = read_times(&kept.bytes, variants.len())
        {
            return choice(times, true);
        }

        let limit = self.device.group_memory();
        let able: Vec<usize> = (0..variants.len())
            .filter(|v| {
                variants[*v]
                    .iter()
                    .all(|c| compose::group_memory(c) <= limit)
            })
            .collect();
        let needed: Vec<&str> = able
            .iter()
            .flat_map(|v| &sources[*v])
            .map(String::as_str)
            .collect();
        let mut codes = self.compiled(&needed)?.into_iter();
        let memory = self.memory(able.iter().flat_map(|v| &variants[*v]))?;
        let mut plans = vec![];
        for v in &able {
            let mut chain = vec![];
            for composition in &variants[*v] {
                let kernel = Rc::new(self.load(composition, &codes.next().unwrap())?);
                let names = compose::buffers(composition);
                let buffers = names.iter().map(|n| memory[*n].clone()).collect();
                chain.push(Ready {
                    kernel,
                    buffers,
                    groups: compose::groups(composition),
                });
            }
            // The first run also wakes the card up, so it only says how often to repeat.
            let once = self.plan(&chain, 1)?;
            let time = once.run()?.min(once.run()?).max(Duration::from_nanos(1));
            let repeats = LONG_ENOUGH
                .div_duration_f64(time)
                .ceil()
                .min(MOST_REPEATS as f64) as u32;
            plans.push((
                if repeats > 1 {
                    self.plan(&chain, repeats)?
                } else {
                    once
                },
                repeats,
            ));
        }
        let measured = race(plans.len(), |v| {
            plans[v].0.run().map(|time| time / plans[v].1)
        })?;
        let mut times = vec![None; variants.len()];
        for (v, time) in able.iter().zip(measured) {
            times[*v] = Some(time);
        }
        let tool = self.compiler.as_deref().unwrap_or("");
        self.choices
            .keep(&question, write_times(&times).as_bytes(), tool)?;
        choice(times, false)
    }

    /// Everything the times depend on. The source of a kernel does not hold the size of its
    /// values nor how many groups run, so the same kernel can be fast for one size only.
    fn question(&self, variants: &[Variant], sources: &[Vec<String>]) -> Vec<u8> {
        let mut question = self.device.identity().to_vec();
        for (variant, sources) in variants.iter().zip(sources) {
            question.extend(b"\nvariant");
            for (composition, source) in variant.iter().zip(sources) {
                question.extend(format!("\ngroups {:?}", compose::groups(composition)).bytes());
                for Value {
                    name, place, row, ..
                } in &composition.values
                {
                    if let Place::Memory { rows } = place {
                        question.extend(format!("\n{name} {row} x {rows}").bytes());
                    }
                }
                question.push(b'\n');
                question.extend(source.bytes());
            }
        }
        question
    }

    fn plan(&self, chain: &[Ready], repeats: u32) -> Result<Plan, Failure> {
        let launches: Vec<Launch> = (0..repeats)
            .flat_map(|_| chain)
            .map(|r| Launch {
                kernel: &r.kernel,
                buffers: &r.buffers,
                constants: &[],
                groups: r.groups,
            })
            .collect();
        self.device.plan(&launches)
    }

    /// One place for each name, filled with small ordinary numbers to calculate with.
    fn memory<'a>(
        &self,
        compositions: impl Iterator<Item = &'a Composition>,
    ) -> Result<BTreeMap<&'a str, Rc<Buffer>>, Trouble> {
        let mut found: BTreeMap<&str, (u32, Kind)> = BTreeMap::new();
        for Value {
            name,
            place,
            kind,
            row,
        } in compositions.flat_map(|c| &c.values)
        {
            if let Place::Memory { rows } = place {
                let size = (row * rows, *kind);
                if *found.entry(name).or_insert(size) != size {
                    return Err(Trouble::SizesDiffer(name.clone()));
                }
            }
        }
        let mut memory = BTreeMap::new();
        for (name, (numbers, kind)) in found {
            let buffer = self
                .device
                .buffer(numbers as usize * kind.bytes() as usize)?;
            match kind {
                Kind::Single => buffer.write(&vec![0.01f32; numbers as usize]),
                _ => buffer.write(&vec![crate::half::from(0.01); numbers as usize]),
            }
            memory.insert(name, Rc::new(buffer));
        }
        Ok(memory)
    }
}

fn choice(times: Vec<Option<Duration>>, remembered: bool) -> Result<Choice, Trouble> {
    let ran = (0..times.len()).filter(|v| times[*v].is_some());
    let best = ran.min_by_key(|v| times[*v]).ok_or(Trouble::NothingRuns)?;
    Ok(Choice {
        best,
        times,
        remembered,
    })
}

/// One line for each variant: its time in nanoseconds, or a dash.
fn write_times(times: &[Option<Duration>]) -> String {
    let line = |time: &Option<Duration>| time.map_or("-".to_string(), |t| t.as_nanos().to_string());
    times.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn read_times(bytes: &[u8], variants: usize) -> Option<Vec<Option<Duration>>> {
    let read = |line: &str| match line {
        "-" => Some(None),
        _ => line.parse().ok().map(|t| Some(Duration::from_nanos(t))),
    };
    let times: Vec<_> = std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .map(read)
        .collect::<Option<_>>()?;
    (times.len() == variants).then_some(times)
}
