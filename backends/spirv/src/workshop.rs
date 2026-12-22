//! Prepares a program for this card: compiles its parts, measures them, calculates the fastest
//! whole, and remembers what it learned (ADR 0027, ADR 0038).

use crate::{
    Buffer, Device, Failure, Launch, Pipeline, Plan,
    glsl::{self, Refusal},
    known::{self, Known},
};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    io,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use trognon_gen::{
    mistake::Mistake,
    parts::{self, Part},
    program::Program,
    schedule::{Kind, Place, Schedule, Value},
};
use trognon_registry::{
    race::{Other, Rivals, Witness, middle, race},
    store::Store,
};

pub struct Workshop {
    pub device: Rc<Device>,
    known: Arc<Known>,
    kernels: Store,
    times: Store,
    /// The compiler, when this machine has one.
    compiler: Option<String>,
}

/// How to calculate a program on this card.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub parts: Vec<Part>,
    /// The time of each part, or nothing for one that this card cannot run.
    pub times: Vec<Option<Duration>>,
    /// The parts to run, in their order. Two values in memory with the same name are the same.
    pub chosen: Vec<usize>,
    /// The sum of the times of the parts to run.
    pub expected: Duration,
    /// What they took once run one after the other.
    pub whole: Duration,
    /// Parts measured for this program. The others were known already.
    pub measured: usize,
}

impl Prepared {
    /// Whether the whole takes a time far from the sum of its parts. The choice can then be wrong.
    pub fn is_surprising(&self) -> bool {
        let (whole, expected) = (self.whole.as_secs_f64(), self.expected.as_secs_f64());
        (whole - expected).abs() > expected / 4.0
    }
}

#[derive(Debug)]
pub enum Trouble {
    Refused(Refusal),
    Card(Failure),
    Store(io::Error),
    /// No kernel that this card can run does this operation on values of these types and sizes.
    NothingRuns(String),
    /// The compiler refused one of these kernels from outside, for the reasons it gives.
    OutsideKernels {
        names: Vec<String>,
        said: String,
    },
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

/// A measurement lasts at least this long, by launching short parts again and again.
const LONG_ENOUGH: Duration = Duration::from_micros(200);
const MOST_REPEATS: u32 = 8;
/// Runs that wake the card up before the first measurement.
const WAKING: usize = 5;
/// Changes when parts are measured in another way, so that no time from before is used.
const METHOD: &str = "measured 2";
/// Bytes read before each measurement, so that the caches hold nothing of the earlier ones.
const FORGET: usize = 32 << 20;
/// Bytes that one group reads.
const TOUCHED: usize = 1 << 16;
/// Reads a whole value, and does nothing with it.
const TOUCH: &str = "#version 450
layout(local_size_x = 64) in;
layout(binding = 0) readonly buffer Value { uvec4 value[]; };
layout(binding = 1) buffer Sum { uint kept; };
void main() {
    uvec4 sum = uvec4(0);
    for (uint i = 0; i < 64; i++) {
        uint at = gl_WorkGroupID.x * 4096 + i * 64 + gl_LocalInvocationID.x;
        if (at < value.length()) sum ^= value[at];
    }
    // Never true for the numbers used here, but the compiler cannot know it.
    if (sum == uvec4(1, 2, 3, 4)) kept = sum.x;
}
";
/// Compilers at work at the same time, so that the machine stays usable.
const COMPILERS: usize = 4;

struct Ready {
    pipeline: Rc<Pipeline>,
    buffers: Vec<Rc<Buffer>>,
    groups: [u32; 3],
}

impl Ready {
    fn launch(&self) -> Launch<'_> {
        Launch {
            pipeline: &self.pipeline,
            buffers: &self.buffers,
            constants: &[],
            groups: self.groups,
        }
    }
}

/// What a part needs to be measured. Two layers of a model give the same.
struct Same {
    /// All that its time depends on.
    question: Vec<u8>,
    source: String,
    /// The first part of the program like this one.
    part: usize,
    /// The values that an operation before it has just written.
    warm: Vec<String>,
}

type Memory = BTreeMap<String, Rc<Buffer>>;

/// What runs around each measurement.
struct Surroundings {
    touch: Rc<Pipeline>,
    sum: Rc<Buffer>,
    forget: Ready,
}

impl Workshop {
    /// Keeps what it makes in `folder`.
    pub fn open(device: Device, folder: &Path) -> Result<Workshop, Trouble> {
        Ok(Workshop {
            device: Rc::new(device),
            known: Known::own(),
            kernels: Store::open(&folder.join("kernels"))?,
            times: Store::open(&folder.join("times"))?,
            compiler: glsl::compiler(),
        })
    }

    /// The same workshop, which knows other operations and kernels.
    pub fn knowing(&self, known: Arc<Known>) -> Workshop {
        Workshop {
            device: self.device.clone(),
            known,
            kernels: self.kernels.clone(),
            times: self.times.clone(),
            compiler: self.compiler.clone(),
        }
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
                    .map(|(_, source)| scope.spawn(|| glsl::compile(source)))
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

    /// Loads one schedule, ready to be launched with its values in memory in order.
    pub fn pipeline(&self, schedule: &Schedule) -> Result<Pipeline, Trouble> {
        let source = glsl::write(&self.known, schedule)?;
        let code = self.compiled(&[&source])?;
        self.load(schedule, &code[0])
    }

    fn load(&self, schedule: &Schedule, code: &[u8]) -> Result<Pipeline, Trouble> {
        let buffers = glsl::buffers(schedule).len();
        Ok(self
            .device
            .pipeline(&glsl::words(code), buffers, 0, glsl::THREADS)?)
    }

    /// Reads what someone wants calculated.
    pub fn read(&self, text: &str) -> Result<Program, Mistake> {
        self.known.read(text)
    }

    /// Finds the fastest way to calculate a program on this card. Each part is compiled and
    /// measured the first time only, whichever program it comes from.
    pub fn prepare(&self, program: &Program) -> Result<Prepared, Trouble> {
        let parts = glsl::parts(&self.known, program, self.device.features());
        let limit = self.device.group_memory();
        let mut found: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
        let mut unique: Vec<Same> = vec![];
        // For each part, what it is measured as.
        let mut same = vec![None; parts.len()];
        for (p, part) in parts.iter().enumerate() {
            if glsl::group_memory(&part.schedule) <= limit {
                let new = self.same(program, p, part)?;
                same[p] = Some(match found.entry(new.question.clone()) {
                    Entry::Occupied(known) => *known.get(),
                    Entry::Vacant(place) => {
                        unique.push(new);
                        *place.insert(unique.len() - 1)
                    }
                });
            }
        }

        let known = |s: &Same| self.known(&s.question);
        let mut known: Vec<Option<Duration>> = unique.iter().map(known).collect();
        let missing: Vec<usize> = (0..unique.len()).filter(|s| known[*s].is_none()).collect();
        let mut memory = Memory::new();
        let mut witness = Witness::default();
        if !missing.is_empty() {
            // Parts that do the same operations are rivals.
            let mut rivals: BTreeMap<&[usize], BTreeSet<usize>> = BTreeMap::new();
            for (part, same) in parts.iter().zip(&same) {
                if let Some(at) = same.and_then(|s| missing.iter().position(|m| *m == s)) {
                    rivals.entry(&part.operations).or_default().insert(at);
                }
            }
            let groups: Vec<&[usize]> = rivals.keys().copied().collect();
            // Joined operations are of no use when each one alone does better.
            let alone = |operation: &usize| {
                let single = |p: &&Part| p.operations == [*operation];
                let times = parts.iter().zip(&same).filter(|(p, _)| single(p));
                Other {
                    group: groups.iter().position(|g| *g == [*operation]),
                    known: times.filter_map(|(_, s)| known[(*s)?]).min(),
                }
            };
            let instead = |operations: &[usize]| match operations {
                [_] => vec![],
                joined => joined.iter().map(alone).collect(),
            };
            let rivals: Vec<Rivals> = rivals
                .iter()
                .map(|(operations, runners)| Rivals {
                    runners: runners.iter().copied().collect(),
                    instead: instead(operations),
                })
                .collect();
            let missing_parts: Vec<&Same> = missing.iter().map(|s| &unique[*s]).collect();
            let measured =
                self.measure(&parts, &missing_parts, &rivals, &mut memory, &mut witness)?;
            for (s, time) in missing.iter().zip(measured) {
                self.keep(&unique[*s].question, time)?;
                known[*s] = Some(time);
            }
        }

        let times: Vec<_> = same.iter().map(|s| s.and_then(|s| known[s])).collect();
        let (chosen, expected) = parts::fastest(program, &parts, &times).ok_or_else(|| {
            let done = |o: &usize| {
                let mut able = parts.iter().zip(&times).filter(|p| p.1.is_some());
                able.any(|p| p.0.operations == [*o])
            };
            let missing = (0..program.operations.len()).find(|o| !done(o));
            let name = missing.map(|o| program.operations[o].operation.name.clone());
            Trouble::NothingRuns(name.unwrap_or_default())
        })?;
        let mut question = b"whole".to_vec();
        for p in &chosen {
            question.extend(&unique[same[*p].unwrap()].question);
        }
        let whole = match self.known(&question) {
            Some(time) => time,
            None => {
                let schedules: Vec<&Schedule> =
                    chosen.iter().map(|p| &parts[*p].schedule).collect();
                let time = self.run_whole(&schedules, &mut memory, &mut witness)?;
                self.keep(&question, time)?;
                time
            }
        };
        Ok(Prepared {
            measured: missing.len(),
            parts,
            times,
            chosen,
            expected,
            whole,
        })
    }

    fn known(&self, question: &[u8]) -> Option<Duration> {
        let kept = self
            .times
            .find(question)
            .filter(|k| self.is_current(&k.tool))?;
        let nanoseconds = std::str::from_utf8(&kept.bytes).ok()?.parse().ok()?;
        Some(Duration::from_nanos(nanoseconds))
    }

    fn keep(&self, question: &[u8], time: Duration) -> Result<(), Trouble> {
        let tool = self.compiler.as_deref().unwrap_or("");
        self.times
            .keep(question, time.as_nanos().to_string().as_bytes(), tool)?;
        Ok(())
    }

    /// The source of a shader does not hold the size of its values nor how many groups run, so
    /// the same shader can be fast for one size only.
    fn same(&self, program: &Program, number: usize, part: &Part) -> Result<Same, Trouble> {
        let (plain, names) = part.schedule.plain();
        let first = part.operations[0];
        let outside = (0..first).filter(|o| !part.operations.contains(o));
        let written: BTreeSet<usize> = outside
            .flat_map(|o| program.operations[o].writes())
            .collect();
        let read = part
            .operations
            .iter()
            .flat_map(|o| program.operations[*o].reads());
        let warm: BTreeSet<&str> = read
            .filter(|v| written.contains(v))
            .map(|v| program.values[v].name.as_str())
            .collect();
        let warm_at: Vec<usize> = (0..names.len())
            .filter(|n| warm.contains(names[*n].as_str()))
            .collect();
        let source = glsl::write(&self.known, &plain)?;
        let mut question = self.device.identity().to_vec();
        let groups = glsl::groups(&plain);
        question.extend(
            format!("\n{METHOD}\nwarm {warm_at:?}\ngroups {groups:?}\n{plain}\n{source}").bytes(),
        );
        Ok(Same {
            question,
            source,
            part: number,
            warm: warm_at.into_iter().map(|n| names[n].clone()).collect(),
        })
    }

    /// The time of each of these parts, in the conditions that they meet inside a model.
    fn measure(
        &self,
        parts: &[Part],
        some: &[&Same],
        rivals: &[Rivals],
        memory: &mut Memory,
        witness: &mut Witness,
    ) -> Result<Vec<Duration>, Trouble> {
        let sources: Vec<&str> = some.iter().map(|s| s.source.as_str()).collect();
        let codes = self.compiled(&sources).map_err(|trouble| {
            let Trouble::Refused(Refusal::Compiler { source, said }) = trouble else {
                return trouble;
            };
            let part = some.iter().find(|s| s.source == source);
            let kernels = part.map_or(&[][..], |s| &parts[s.part].schedule.kernels);
            let mut reasons = glsl::reasons(&said);
            let guilty = reasons.first().map(|r| r.0);
            reasons.retain(|r| Some(r.0) == guilty);
            // Without a line, any of those from outside can be the wrong one.
            let suspects = kernels.iter().enumerate();
            let suspects = suspects.filter(|(i, _)| guilty.is_none_or(|g| g == *i));
            let names = suspects.filter_map(|(_, k)| known::outside(&k.source));
            let names: Vec<_> = names.map(str::to_string).collect();
            if names.is_empty() {
                return Trouble::Refused(Refusal::Compiler { source, said });
            }
            let reasons: Vec<_> = reasons.into_iter().map(|r| r.1).collect();
            let said = if reasons.is_empty() {
                said
            } else {
                reasons.join("\n")
            };
            Trouble::OutsideKernels { names, said }
        })?;
        let around = self.surroundings()?;
        // The witness has to know its time on a card that is awake.
        let awake = self.plan(&around, &[], &[], 1)?;
        for _ in 0..WAKING {
            witness.watch(|| run(&awake))?;
        }
        let mut plans: Vec<Option<Plan>> = some.iter().map(|_| None).collect();
        race(plans.len(), rivals, |p| {
            if let Some(plan) = &plans[p] {
                return Ok(witness.watch(|| run(plan))?);
            }
            // The run that says how often to repeat a part is also its first time in the race, so
            // a slow one runs only once.
            let schedule = &parts[some[p].part].schedule;
            let pipeline = Rc::new(self.load(&schedule.plain().0, &codes[p])?);
            let part = self.ready(schedule, pipeline, memory)?;
            let warm = some[p].warm.iter().map(|n| around.touch(&memory[n]));
            let warm: Vec<Ready> = warm.collect();
            let (plan, time) = self.long_enough(&around, &warm, &[&part], witness)?;
            plans[p] = Some(plan);
            Ok(time)
        })
    }

    fn run_whole(
        &self,
        schedules: &[&Schedule],
        memory: &mut Memory,
        witness: &mut Witness,
    ) -> Result<Duration, Trouble> {
        let around = self.surroundings()?;
        let mut chain = vec![];
        for schedule in schedules {
            // The plain form is the one already compiled.
            let pipeline = Rc::new(self.pipeline(&schedule.plain().0)?);
            chain.push(self.ready(schedule, pipeline, memory)?);
        }
        let chain: Vec<&Ready> = chain.iter().collect();
        // Its first runs only load the code, because nothing comes after to correct a bad time.
        let (plan, _) = self.long_enough(&around, &[], &chain, witness)?;
        Ok(witness.watch(|| run(&plan))?)
    }

    fn surroundings(&self) -> Result<Surroundings, Trouble> {
        let code = self.compiled(&[TOUCH])?;
        let touch = Rc::new(
            self.device
                .pipeline(&glsl::words(&code[0]), 2, 0, glsl::THREADS)?,
        );
        let sum = Rc::new(self.device.buffer(4)?);
        let large = Rc::new(self.device.buffer(FORGET)?);
        large.write(&vec![0u32; FORGET / 4]);
        let forget = Ready {
            pipeline: touch.clone(),
            buffers: vec![large, sum.clone()],
            groups: [(FORGET / TOUCHED) as u32, 1, 1],
        };
        Ok(Surroundings { touch, sum, forget })
    }

    /// The schedule with the memory of its values, which is made when it is not there yet.
    fn ready(
        &self,
        schedule: &Schedule,
        pipeline: Rc<Pipeline>,
        memory: &mut Memory,
    ) -> Result<Ready, Trouble> {
        let mut buffers = vec![];
        for value in &schedule.values {
            let Place::Memory { rows } = value.place else {
                continue;
            };
            if !memory.contains_key(&value.name) {
                let buffer = self.random(value, rows)?;
                memory.insert(value.name.clone(), Rc::new(buffer));
            }
            buffers.push(memory[&value.name].clone());
        }
        Ok(Ready {
            pipeline,
            buffers,
            groups: glsl::groups(schedule),
        })
    }

    /// Numbers between -1 and 1 drawn at random, always the same ones so that two measurements
    /// can be compared.
    fn random(&self, value: &Value, rows: u32) -> Result<Buffer, Trouble> {
        let count = value.row as usize * rows as usize;
        let buffer = self.device.buffer(count * value.kind.bits() as usize / 8)?;
        let mut seed = 1u64;
        let mut draw = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        };
        match value.kind {
            // Places that a kernel can read without leaving the value.
            Kind::Whole => {
                let below = value.below.unwrap_or(1);
                let mut place = || ((draw() + 1.0) / 2.0 * below as f32) as u32 % below;
                buffer.write(&(0..count).map(|_| place()).collect::<Vec<_>>())
            }
            // Every code holds a number, and the power is always 2^-6, which keeps them small.
            Kind::Power => buffer.write(&vec![121u8; count]),
            Kind::Quarter | Kind::Quarter4 | Kind::Eighth | Kind::Eighth4 => {
                let mut byte = || ((draw() + 1.0) * 128.0) as u8 & 0xf7;
                let bytes = count * value.kind.bits() as usize / 8;
                buffer.write(&(0..bytes).map(|_| byte()).collect::<Vec<u8>>())
            }
            Kind::Single => buffer.write(&(0..count).map(|_| draw()).collect::<Vec<f32>>()),
            _ => buffer.write(
                &(0..count)
                    .map(|_| crate::half::from(draw()))
                    .collect::<Vec<u16>>(),
            ),
        }
        Ok(buffer)
    }

    /// Repeats short work, so that it can be measured well. Gives the time of this work too.
    fn long_enough(
        &self,
        around: &Surroundings,
        warm: &[Ready],
        work: &[&Ready],
        witness: &mut Witness,
    ) -> Result<(Plan, Duration), Failure> {
        let once = self.plan(around, warm, work, 1)?;
        let time = witness.watch(|| run(&once))?;
        if time >= LONG_ENOUGH {
            return Ok((once, time));
        }
        // The first run of a short part also loads its code.
        let time = time.min(run(&once)?.1).max(Duration::from_nanos(1));
        let repeats = LONG_ENOUGH.div_duration_f64(time).ceil();
        let plan = self.plan(around, warm, work, repeats.min(MOST_REPEATS as f64) as u32)?;
        let time = witness.watch(|| run(&plan))?;
        Ok((plan, time))
    }

    /// Repeats three stretches: fill the caches with something else, read the values that would
    /// have just been written, then do the work.
    fn plan(
        &self,
        around: &Surroundings,
        warm: &[Ready],
        work: &[&Ready],
        repeats: u32,
    ) -> Result<Plan, Failure> {
        let forget = [around.forget.launch()];
        let warm: Vec<Launch> = warm.iter().map(Ready::launch).collect();
        let work: Vec<Launch> = work.iter().map(|r| r.launch()).collect();
        let round: [&[Launch]; 3] = [&forget, &warm, &work];
        let mut stretches = round.repeat(repeats as usize);
        // The last stamp of a plan comes late, so nothing that is measured ends on it.
        stretches.push(&[]);
        self.device.plan_stretches(&stretches)
    }
}

impl Surroundings {
    fn touch(&self, buffer: &Rc<Buffer>) -> Ready {
        Ready {
            pipeline: self.touch.clone(),
            buffers: vec![buffer.clone(), self.sum.clone()],
            groups: [buffer.bytes().div_ceil(TOUCHED) as u32, 1, 1],
        }
    }
}

/// The time to fill the caches, which is the same work each time, then the time of the work.
fn run(plan: &Plan) -> Result<(Duration, Duration), Failure> {
    let times = plan.run_stretches()?;
    let (rounds, _) = times.as_chunks::<3>();
    let of = |stretch: usize| {
        let mut times: Vec<Duration> = rounds.iter().map(|r| r[stretch]).collect();
        times.sort();
        middle(&times)
    };
    Ok((of(0), of(2)))
}
