//! What a program wants calculated: values, and the operations between them.
//! Nothing here names a kernel (ADR 0029).

use crate::assembly::{Kind, Place, Value};

/// A value of a graph, by its number.
pub type Id = usize;

#[derive(Debug, Clone, PartialEq)]
pub enum Operation {
    /// Each row of `left` with each column of `right`, which comes packed: 16 columns side
    /// by side, all their terms, then the next 16.
    MatrixProduct { left: Id, right: Id, result: Id },
    /// Each row of `input` holds, head after head, a query, then keys, then values. The rows
    /// of `state` are those of the first head, then of the next. The state is changed.
    LinearAttention {
        input: Id,
        keep: Id,
        strength: Id,
        state: Id,
        result: Id,
    },
    /// A row of the result is the sum of the rows of its streams, which follow one another,
    /// each multiplied by its weight.
    Mix {
        streams: Id,
        weights: Id,
        result: Id,
    },
    /// `floor` is a decimal number, added to the mean of the squares of a row.
    RmsNorm {
        input: Id,
        scale: Id,
        floor: String,
        result: Id,
    },
}

use Operation::*;

impl Operation {
    pub fn reads(&self) -> Vec<Id> {
        match *self {
            MatrixProduct { left, right, .. } => vec![left, right],
            LinearAttention {
                input,
                keep,
                strength,
                state,
                ..
            } => vec![input, keep, strength, state],
            Mix {
                streams, weights, ..
            } => vec![streams, weights],
            RmsNorm { input, scale, .. } => vec![input, scale],
        }
    }

    pub fn writes(&self) -> Vec<Id> {
        match *self {
            LinearAttention { state, result, .. } => vec![result, state],
            MatrixProduct { result, .. } | Mix { result, .. } | RmsNorm { result, .. } => {
                vec![result]
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub values: Vec<Value>,
    /// In an order where each one comes after those it needs.
    pub operations: Vec<Operation>,
    /// The values the program reads afterwards, which must be in memory at the end.
    pub results: Vec<Id>,
}

impl Graph {
    /// A value of `rows` rows of `row` numbers. Its name has to be one of the assembly language.
    pub fn value(&mut self, name: &str, kind: Kind, row: u32, rows: u32) -> Id {
        let place = Place::Memory { rows };
        self.values.push(Value {
            name: name.to_string(),
            place,
            kind,
            row,
        });
        self.values.len() - 1
    }

    pub fn rows(&self, id: Id) -> u32 {
        match self.values[id].place {
            Place::Memory { rows } => rows,
            _ => unreachable!("a graph only holds values in memory"),
        }
    }

    pub fn row(&self, id: Id) -> u32 {
        self.values[id].row
    }

    /// The operations that give a value to another one, when nothing else ever needs it.
    pub fn passages(&self) -> Vec<Passage> {
        let mut found = vec![];
        for (from, operation) in self.operations.iter().enumerate() {
            for value in operation.writes() {
                let uses =
                    |o: &Operation| o.reads().contains(&value) || o.writes().contains(&value);
                let users: Vec<_> = (0..self.operations.len())
                    .filter(|o| uses(&self.operations[*o]))
                    .collect();
                if let [a, b] = users[..]
                    && a == from
                    && !operation.reads().contains(&value)
                    && !self.operations[b].writes().contains(&value)
                    && !self.results.contains(&value)
                {
                    found.push(Passage { from, to: b, value });
                }
            }
        }
        found
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Passage {
    pub from: usize,
    pub to: usize,
    pub value: Id,
}
