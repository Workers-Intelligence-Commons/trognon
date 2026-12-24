//! Which memory each variable of the software leads to, in the whole process.

use crate::unbroken;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};
use trognon_vulkan::runner::Held;

/// A `trognon_value`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Value {
    pub program: u32,
    /// From 1, because zero stands for no value.
    index: u32,
}

impl Value {
    pub fn new(program: u32, variable: usize) -> Value {
        let index = u32::try_from(variable + 1).expect("fewer variables");
        Value { program, index }
    }

    /// Its number among the variables of its program.
    pub fn variable(self) -> Option<usize> {
        (self.index as usize).checked_sub(1)
    }
}

/// The memory is there as long as a program uses it.
struct Shared(Weak<Held>);

// The header asks that two threads never use at the same time the same program, or programs that
// share memory. All that is done here to one of these is done for a call on its programs.
unsafe impl Send for Shared {}

static HELD: Mutex<BTreeMap<Value, Shared>> = Mutex::new(BTreeMap::new());

pub fn add(value: Value, held: &Arc<Held>) {
    unbroken(&HELD).insert(value, Shared(Arc::downgrade(held)));
}

pub fn find(value: Value) -> Option<Arc<Held>> {
    unbroken(&HELD).get(&value)?.0.upgrade()
}

/// Forgets the variables whose memory is gone, whatever program they belong to.
pub fn clean() {
    unbroken(&HELD).retain(|_, shared| shared.0.strong_count() > 0);
}
