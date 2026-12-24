//! Programs that are ready to run, with their values on the card (ADR 0039).

use crate::{
    Buffer, Launch, Pipeline, Plan, glsl,
    workshop::{Trouble, Workshop},
};
use std::{cell::Cell, collections::BTreeMap, rc::Rc, sync::Arc};
use trognon_gen::program::{Id, Program, Value};

/// A value on the card that the software can see. Several programs can use it.
pub struct Held {
    pub value: Value,
    /// The value that holds its powers of two, when it has some.
    pub powers: Option<Arc<Held>>,
    /// The one of the first program that uses it.
    pub workshop: Rc<Workshop>,
    buffer: Rc<Buffer>,
    /// Whether it holds numbers yet.
    filled: Cell<bool>,
    /// Whether a program takes its numbers from the software.
    given: Cell<bool>,
    /// Whether it is a result of a program.
    wanted: Cell<bool>,
}

impl Held {
    pub fn bytes(&self) -> usize {
        self.buffer.bytes()
    }
    pub fn is_filled(&self) -> bool {
        self.filled.get()
    }
    pub fn is_given(&self) -> bool {
        self.given.get()
    }
    pub fn is_wanted(&self) -> bool {
        self.wanted.get()
    }

    /// Replaces all its numbers.
    pub fn write(&self, numbers: &[u8]) {
        self.buffer.write(numbers);
        self.filled.set(true);
    }

    pub fn read(&self, numbers: &mut [u8]) {
        self.buffer.read_into(numbers);
    }
}

pub struct Runner {
    program: Program,
    /// The values that the program gives or wants.
    seen: BTreeMap<Id, Arc<Held>>,
    plan: Plan,
}

/// Why a program did not run.
#[derive(Debug)]
pub enum Stop {
    /// This value, by its place among those that come from outside, never received any numbers.
    NeverGiven(usize),
    Trouble(Trouble),
}

impl Runner {
    /// Prepares a program to run. The values in `shared` use the memory of another program, on the
    /// same card.
    pub fn new(
        workshop: Rc<Workshop>,
        program: Program,
        shared: BTreeMap<Id, Arc<Held>>,
    ) -> Result<Runner, Trouble> {
        let prepared = workshop.prepare(&program)?;
        let make = |value: &Value| workshop.device.buffer(value.bytes() as usize).map(Rc::new);
        let mut seen = shared;
        for id in program.given.iter().chain(&program.results) {
            if !seen.contains_key(id) {
                let value = program.values[*id].clone();
                let powers = value.scaled.as_deref().and_then(|p| program.named(p));
                let held = Held {
                    buffer: make(&value)?,
                    // They come before the value that they scale.
                    powers: powers.map(|p| seen[&p].clone()),
                    workshop: workshop.clone(),
                    value,
                    filled: Cell::new(false),
                    given: Cell::new(false),
                    wanted: Cell::new(false),
                };
                seen.insert(*id, Arc::new(held));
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
        // Nothing can fail any more, so a program that is refused changes nothing in another one.
        program.given.iter().for_each(|id| seen[id].given.set(true));
        program
            .results
            .iter()
            .for_each(|id| seen[id].wanted.set(true));
        Ok(Runner {
            seen,
            plan,
            program,
        })
    }

    /// The memory of a value that the program gives or wants.
    pub fn held(&self, id: Id) -> Option<&Arc<Held>> {
        self.seen.get(&id)
    }

    /// The values that come from outside, in their order.
    pub fn given(&self) -> impl Iterator<Item = &Arc<Held>> {
        self.program.given.iter().map(|id| &self.seen[id])
    }

    /// The results, in their order.
    pub fn wanted(&self) -> impl Iterator<Item = &Arc<Held>> {
        self.program.results.iter().map(|id| &self.seen[id])
    }

    /// Calculates, and waits for the end. When the card fails, what it was writing has to be given
    /// again.
    pub fn run(&self) -> Result<(), Stop> {
        if let Some(empty) = self.given().position(|held| !held.is_filled()) {
            return Err(Stop::NeverGiven(empty));
        }
        self.wanted().for_each(|held| held.filled.set(false));
        self.plan.run().map_err(|f| Stop::Trouble(f.into()))?;
        self.wanted().for_each(|held| held.filled.set(true));
        Ok(())
    }
}
