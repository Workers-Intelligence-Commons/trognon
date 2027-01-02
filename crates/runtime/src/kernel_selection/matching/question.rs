//! What a search is asked, written so that the same maths are the same question wherever they are in a program.
//!
//! The layers of a model repeat the same maths with other tables. So a question does not say which step of the program each table
//! and each index is: it gives them numbers in the order in which it meets them. What stands behind these numbers is beside it.

use crate::kernel_selection::matching::graph::{Inside, Name, Op, Shape};
use std::collections::HashMap;
use trognon_user_program::Id;

/// The writings of one value, and the indices that it goes along.
pub struct Value<T> {
    pub along: Vec<Name>,
    pub value: T,
    /// Another writing of it, when there is one.
    pub same: Option<T>,
    /// Two writings of a read, then the row that it reads.
    pub reads: Vec<[T; 3]>,
    pub pieces: Vec<T>,
}
impl<T> Value<T> {
    fn map<U>(&self, mut change: impl FnMut(&T) -> U) -> Value<U> {
        Value {
            along: self.along.clone(),
            value: change(&self.value),
            same: self.same.as_ref().map(&mut change),
            reads: self.reads.iter().map(|x| x.each_ref().map(&mut change)).collect(),
            pieces: self.pieces.iter().map(change).collect(),
        }
    }
}

/// Two questions are equal when they have the same numbers.
pub type Question = Vec<u32>;

/// A question, with what its numbers are in the program.
pub struct Asked {
    pub question: Question,
    pub values: Vec<Value<Shape>>,
    /// The new name of each name.
    pub names: HashMap<Name, Name>,
    /// The step behind each table and each size.
    pub steps: Vec<Id>,
}

/// An argument of a part: an index, or another part by its number.
#[derive(PartialEq, Eq, Hash)]
enum Argument {
    Name(Name),
    Part(u32),
}

/// Every part of the questions so far. Each one is there once, so that two long writings are compared by one number.
#[derive(Default)]
pub struct Questions {
    parts: HashMap<(Op, Vec<Name>, Vec<Argument>), (u32, Shape)>,
}

struct Renaming<'a> {
    parts: &'a mut HashMap<(Op, Vec<Name>, Vec<Argument>), (u32, Shape)>,
    names: HashMap<Name, Name>,
    steps: Vec<Id>,
    ranks: HashMap<u32, u32>,
    /// What each part became, by the address of what it is made of. The part is kept, so that nothing else gets this address.
    done: HashMap<(*const Inside, Op), (Shape, (u32, Shape))>,
}

impl Questions {
    /// `names` are those that something binds, in the order in which they were made.
    pub fn ask(&mut self, values: &[Value<Shape>], names: &[Name]) -> Asked {
        let mut to = Renaming { parts: &mut self.parts, names: HashMap::new(), steps: vec![], ranks: HashMap::new(), done: HashMap::new() };
        let all: Vec<Value<(u32, Shape)>> = values
            .iter()
            .map(|x| {
                let along = x.along.iter().map(|x| to.name(*x)).collect();
                Value { along, ..x.map(|x| to.part(x)) }
            })
            .collect();
        let names: Vec<Name> = names.iter().map(|x| to.name(*x)).collect();
        let mut question: Question = vec![names.len() as u32];
        question.extend(&names);
        for x in &all {
            // How many there are of each comes first, so that two lists never read as one.
            question.extend([x.along.len() as u32, x.same.is_some() as u32, x.reads.len() as u32, x.pieces.len() as u32]);
            question.extend(&x.along);
            question.extend([&x.value].into_iter().chain(&x.same).chain(x.reads.iter().flatten()).chain(&x.pieces).map(|x| x.0));
        }
        let values = all.iter().map(|x| x.map(|x| x.1.clone())).collect();
        Asked { question, values, names: to.names, steps: to.steps }
    }
}

impl Renaming<'_> {
    fn name(&mut self, name: Name) -> Name {
        let next = self.names.len() as Name;
        *self.names.entry(name).or_insert(next)
    }
    fn step(&mut self, step: u32) -> u32 {
        *self.ranks.entry(step).or_insert_with(|| {
            self.steps.push(Id(step));
            self.steps.len() as u32 - 1
        })
    }
    /// The number of this part, and the part with its new names.
    fn part(&mut self, x: &Shape) -> (u32, Shape) {
        let Shape::Node { op, bound, args } = x else { unreachable!("the maths of a program have no hole") };
        let address = (args.as_ptr(), *op);
        if !args.is_empty()
            && let Some((same, there)) = self.done.get(&address)
            && matches!(same, Shape::Node { bound: b, args: a, .. } if b == bound && a.len() == args.len())
        {
            return there.clone();
        }
        let new_op = match *op {
            Op::Table(step) => Op::Table(self.step(step)),
            Op::Fixed(step) => Op::Fixed(self.step(step)),
            op => op,
        };
        let new_bound: Vec<Name> = bound.iter().map(|x| self.name(*x)).collect();
        let (arguments, new_args): (Vec<Argument>, Vec<Inside>) = args
            .iter()
            .map(|x| match x {
                Inside::Name(x) => {
                    let name = self.name(*x);
                    (Argument::Name(name), Inside::Name(name))
                }
                Inside::Shape(x) => {
                    let (number, x) = self.part(x);
                    (Argument::Part(number), Inside::Shape(x))
                }
            })
            .unzip();
        let next = self.parts.len() as u32;
        let new = || (next, Shape::Node { op: new_op, bound: new_bound.clone(), args: new_args.into() });
        let there = self.parts.entry((new_op, new_bound.clone(), arguments)).or_insert_with(new).clone();
        if !args.is_empty() {
            self.done.insert(address, (x.clone(), there.clone()));
        }
        there
    }
}
