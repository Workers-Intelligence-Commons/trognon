//! Programs that are ready to run, with their values on the card (ADR 0039).

use crate::{
    Buffer, Failure, Launch, Pipeline, Plan, glsl,
    workshop::{Trouble, Workshop},
};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};
use trognon_gen::{
    mistake::{Mistake, MistakeKind},
    program::{Id, Program, Value},
};

/// A value on the card.
struct Held {
    value: Value,
    buffer: Rc<Buffer>,
    /// Whether it holds numbers yet.
    filled: Cell<bool>,
}

pub struct Runner {
    workshop: Rc<Workshop>,
    text: String,
    program: Program,
    /// The values that the program gives or wants.
    seen: BTreeMap<Id, Rc<Held>>,
    plan: Plan,
}

#[derive(Debug)]
pub enum Refusal {
    /// Something is wrong with the text of the program, or with the values it is run on.
    Mistake(Mistake),
    Trouble(Trouble),
}

impl From<Mistake> for Refusal {
    fn from(mistake: Mistake) -> Refusal {
        Refusal::Mistake(mistake)
    }
}
impl From<Trouble> for Refusal {
    fn from(trouble: Trouble) -> Refusal {
        Refusal::Trouble(trouble)
    }
}
impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Refusal {
        Refusal::Trouble(failure.into())
    }
}

fn bytes(value: &Value) -> u64 {
    value.row as u64 * value.rows as u64 * value.kind.bytes() as u64
}

impl Runner {
    /// Prepares a program to run. What it gives or wants under a name that the program beside
    /// also gives or wants is the same memory.
    pub fn new(
        workshop: Rc<Workshop>,
        text: &str,
        beside: Option<&Runner>,
    ) -> Result<Runner, Refusal> {
        let program = Workshop::read(text)?;
        let mistake = |id: Id, kind: fn(String) -> MistakeKind| {
            let name = program.values[id].name.clone();
            Mistake::new(text, program.places[id], kind(name))
        };
        if let Some(id) =
            (0..program.values.len()).find(|id| bytes(&program.values[*id]) > u32::MAX as u64)
        {
            return Err(mistake(id, MistakeKind::TooMuchMemory).into());
        }
        let mut seen = BTreeMap::new();
        for id in program.given.iter().chain(&program.results) {
            let value = &program.values[*id];
            let shared = beside.and_then(|b| b.seen.values().find(|h| h.value.name == value.name));
            let Some(held) = shared else { continue };
            if held.value != *value {
                let size = |v: &Value| (v.kind, v.row, v.rows);
                let kind = MistakeKind::OtherBeside {
                    name: value.name.clone(),
                    beside: size(&held.value),
                    here: size(value),
                };
                return Err(Mistake::new(text, program.places[*id], kind).into());
            }
            seen.insert(*id, held.clone());
        }

        let prepared = workshop.prepare(&program)?;
        let make = |value: &Value| workshop.device.buffer(bytes(value) as usize).map(Rc::new);
        for id in program.given.iter().chain(&program.results) {
            if !seen.contains_key(id) {
                let value = program.values[*id].clone();
                let held = Held {
                    buffer: make(&value)?,
                    value,
                    filled: Cell::new(false),
                };
                seen.insert(*id, Rc::new(held));
            }
        }
        let mut memory: BTreeMap<&str, Rc<Buffer>> = seen
            .iter()
            .map(|(id, held)| (program.values[*id].name.as_str(), held.buffer.clone()))
            .collect();
        let mut chain: Vec<(Rc<Pipeline>, Vec<Rc<Buffer>>, [u32; 3])> = vec![];
        for part in prepared.chosen.iter().map(|p| &prepared.parts[*p]) {
            // The plain form is the one already compiled.
            let pipeline = workshop.pipeline(&part.schedule.plain().0)?;
            let mut buffers = vec![];
            for name in glsl::buffers(&part.schedule) {
                let id = program.named(name).expect("a value of the program");
                let name = program.values[id].name.as_str();
                if !memory.contains_key(name) {
                    memory.insert(name, make(&program.values[id])?);
                }
                buffers.push(memory[name].clone());
            }
            chain.push((Rc::new(pipeline), buffers, glsl::groups(&part.schedule)));
        }
        let launches: Vec<Launch> = chain
            .iter()
            .map(|(pipeline, buffers, groups)| Launch {
                pipeline,
                buffers,
                constants: &[],
                groups: *groups,
            })
            .collect();
        let plan = workshop.device.plan(&launches)?;
        Ok(Runner {
            text: text.to_string(),
            seen,
            plan,
            program,
            workshop,
        })
    }

    pub fn workshop(&self) -> &Rc<Workshop> {
        &self.workshop
    }

    /// The bytes of each given value, in the order of the text.
    pub fn given(&self) -> impl Iterator<Item = usize> {
        self.program
            .given
            .iter()
            .map(|id| self.seen[id].buffer.bytes())
    }

    /// The bytes of each wanted value, in the order of the text.
    pub fn wanted(&self) -> impl Iterator<Item = usize> {
        self.program
            .results
            .iter()
            .map(|id| self.seen[id].buffer.bytes())
    }

    /// Calculates, and waits for the end. A given value left out keeps the numbers it had.
    /// When the card fails, what it was writing has to be given again.
    pub fn run(&self, given: &[Option<&[u8]>]) -> Result<(), Refusal> {
        let ids = &self.program.given;
        for (id, numbers) in ids.iter().zip(given) {
            if numbers.is_none() && !self.seen[id].filled.get() {
                let kind = MistakeKind::NeverGiven(self.program.values[*id].name.clone());
                return Err(Mistake::new(&self.text, self.program.places[*id], kind).into());
            }
        }
        for (id, numbers) in ids.iter().zip(given) {
            if let Some(numbers) = numbers {
                self.seen[id].buffer.write(numbers);
                self.seen[id].filled.set(true);
            }
        }
        let results = || self.program.results.iter().map(|id| &self.seen[id]);
        results().for_each(|held| held.filled.set(false));
        self.plan.run()?;
        results().for_each(|held| held.filled.set(true));
        Ok(())
    }

    /// Copies a wanted value, by its place among them.
    pub fn read(&self, wanted: usize, numbers: &mut [u8]) {
        let id = self.program.results[wanted];
        self.seen[&id].buffer.read_into(numbers);
    }
}
