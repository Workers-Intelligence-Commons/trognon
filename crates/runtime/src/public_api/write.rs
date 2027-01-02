//! The functions that write a program.

use crate::public_api::{
    device::Device,
    error::{Error, Held},
    run::Ready,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, c_char, c_void},
    mem::take,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use trognon_user_program::{Format, Id, One, Place, Range, Set, Two, Writing, Wrong};

/// A step as C holds it. It is never a true address: the high half says which program it belongs to, so
/// that a step of another program is seen, and the low half says which step it is, from 1.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Let {
    step: *const c_void,
}

/// `trognon_set`. A plain number, because C can give any.
pub type SetOfC = u32;

pub fn set(of: SetOfC) -> Option<Set> {
    Some(match of {
        0 => Set::Real(Format::Real4),
        1 => Set::Real(Format::Real8),
        2 => Set::Real(Format::Real16),
        3 => Set::Real(Format::Real32),
        4 => Set::Natural,
        5 => Set::Real(Format::Bfloat16),
        _ => return None,
    })
}

pub struct Program {
    number: u32,
    state: State,
    /// Where the software has the numbers of each constant, until the program ends.
    constants: HashMap<Id, *const c_void>,
}

enum State {
    Written(Writing),
    Done(Arc<Ready>),
    Wrong(Held),
}

thread_local! {
    static OPEN: Cell<*mut Program> = const { Cell::new(null_mut()) };
    static HERE: RefCell<Place> = RefCell::new(Place { file: "".into(), line: 0, column: 0 });
}

pub fn id_of(program: u32, x: Let) -> Id {
    let (number, step) = (x.step as usize >> 32, x.step as usize as u32);
    if number == program as usize && step > 0 { Id(step - 1) } else { Id(u32::MAX) }
}

impl Program {
    fn let_of(&self, id: Id) -> Let {
        Let {
            step: ((self.number as usize) << 32 | (id.at() + 1)) as *const c_void,
        }
    }
    /// A step that no program has when `x` is not one of this program, so the writing refuses it.
    fn id_of(&self, x: Let) -> Id {
        id_of(self.number, x)
    }
    /// What its runs need, when it ended well.
    pub fn ready(&self) -> Option<Arc<Ready>> {
        if let State::Done(ready) = &self.state { Some(ready.clone()) } else { None }
    }
    fn ids_of(&self, count: i32, all: *const Let) -> Vec<Id> {
        let count = usize::try_from(count).unwrap_or(0);
        (0..count)
            .map(|i| self.id_of(unsafe { *all.add(i) }))
            .collect()
    }
}

/// A program that ended well, as Trognon understood it, and which step of it this is. The tests give it to the reference.
///
/// # Safety
/// `program` comes from `trognon_begin`.
pub unsafe fn understood(program: *const c_void, x: *const c_void) -> Option<(trognon_user_program::Program, Id)> {
    let program = unsafe { program.cast::<Program>().as_ref() }?;
    Some((program.ready()?.program().clone(), program.id_of(Let { step: x })))
}

/// Does this with the program that this thread writes. Without one, there is nowhere to write a step, and
/// what is given back belongs to no program.
fn write(what: impl FnOnce(&Program, &mut Writing) -> Id) -> Let {
    let open = OPEN.get();
    let Some(program) = (unsafe { open.as_mut() }) else {
        return Let { step: null() };
    };
    let State::Written(mut writing) =
        std::mem::replace(&mut program.state, State::Written(Writing::new()))
    else {
        unreachable!("a program that ended is not open")
    };
    writing.is_at(HERE.with_borrow(Place::clone));
    let id = what(program, &mut writing);
    program.state = State::Written(writing);
    program.let_of(id)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_begin() -> *mut Program {
    static COUNT: AtomicU32 = AtomicU32::new(1);
    let program = Box::into_raw(Box::new(Program {
        number: COUNT.fetch_add(1, Ordering::Relaxed),
        state: State::Written(Writing::new()),
        constants: HashMap::new(),
    }));
    OPEN.set(program);
    program
}

/// # Safety
/// `program` comes from `trognon_begin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_end(program: *mut Program) -> Error {
    if OPEN.get() == program {
        OPEN.set(null_mut());
    }
    let Some(program) = (unsafe { program.as_mut() }) else {
        return Error::NONE;
    };
    if let State::Written(writing) = &mut program.state {
        for (id, count) in writing.divisors() {
            let from = program.constants.get(&id).copied().unwrap_or(std::ptr::null()).cast::<u32>();
            if !from.is_null() && count > 0 {
                // SAFETY: a constant has as many numbers as its sizes say, until this function returns.
                let numbers = (0..count as usize).map(|k| unsafe { from.add(k).read_unaligned() } as f64);
                let range = numbers.map(Range::only).reduce(Range::with).expect("it has a number");
                writing.holds(id, range);
            }
        }
        program.state = match take(writing).end() {
            Ok(done) => State::Done(Arc::new(unsafe { Ready::new(program.number, done, &program.constants) })),
            Err(mistake) => State::Wrong(mistake.into()),
        };
        program.constants.clear();
    }
    match &program.state {
        State::Wrong(held) => held.error(),
        _ => Error::NONE,
    }
}

/// # Safety
/// `program` comes from `trognon_begin` and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_free_program(program: *mut Program) {
    if program.is_null() {
        return;
    }
    if OPEN.get() == program {
        OPEN.set(null_mut());
    }
    drop(unsafe { Box::from_raw(program) });
}

/// # Safety
/// `file` is a text that ends with 0, or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_source_location(file: *const c_char, line: i32, column: i32) {
    let file = if file.is_null() {
        c""
    } else {
        unsafe { CStr::from_ptr(file) }
    };
    HERE.with_borrow_mut(|here| {
        // Called for each step, so the name is kept while it stays the same.
        if here.file.as_bytes() != file.to_bytes() {
            here.file = Arc::from(file.to_string_lossy());
        }
        (here.line, here.column) = (line, column);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_same(x: Let) -> Let {
    x
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_number(x: f64) -> Let {
    write(|_, w| w.number(x))
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_at_most_(most: u32) -> Let {
    write(|_, w| w.at_most(most))
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_runs() -> Let {
    write(|_, w| w.runs())
}

macro_rules! ones {
    ($($name:ident $what:ident)*) => { $(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(a: Let) -> Let {
            write(|p, w| w.one(One::$what, p.id_of(a)))
        }
    )* };
}
macro_rules! twos {
    ($($name:ident $what:ident)*) => { $(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(a: Let, b: Let) -> Let {
            write(|p, w| w.two(Two::$what, p.id_of(a), p.id_of(b)))
        }
    )* };
}
ones! { trognon_exp_ Exp trognon_log_ Log trognon_sin_ Sin trognon_cos_ Cos trognon_floor_ Floor }
twos! {
    trognon_add_ Add trognon_subtract_ Subtract trognon_multiply_ Multiply trognon_divide_ Divide
    trognon_less_ Less trognon_equal_ Equal
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_if_(condition: Let, yes: Let, no: Let) -> Let {
    write(|p, w| w.choose(p.id_of(condition), p.id_of(yes), p.id_of(no)))
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_in_(limit: Let) -> Let {
    write(|p, w| w.within(p.id_of(limit)))
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_size_of(index: Let) -> Let {
    write(|p, w| w.size_of(p.id_of(index)))
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_before_(index: Let, start: Let) -> Let {
    write(|p, w| w.before(p.id_of(index), p.id_of(start)))
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_next(before: Let, value: Let) {
    write(|p, w| {
        let before = p.id_of(before);
        w.next(before, p.id_of(value));
        before
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn trognon_last(before: Let) -> Let {
    write(|p, w| w.last(p.id_of(before)))
}

/// # Safety
/// `all` holds `count` steps. This holds for each function below that takes them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_at_(table: Let, count: i32, all: *const Let) -> Let {
    write(|p, w| w.read(p.id_of(table), &p.ids_of(count, all)))
}
/// # Safety
/// See `trognon_at_`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_for_all_(value: Let, count: i32, all: *const Let) -> Let {
    write(|p, w| w.for_all(p.id_of(value), &p.ids_of(count, all)))
}
/// # Safety
/// See `trognon_at_`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_replace_(table: Let, by: Let, count: i32, all: *const Let) -> Let {
    write(|p, w| w.replace(p.id_of(table), p.id_of(by), &p.ids_of(count, all)))
}
/// # Safety
/// See `trognon_at_`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_given_(of: SetOfC, count: i32, all: *const Let) -> Let {
    write(|p, w| {
        let set = set(of).unwrap_or_else(|| {
            w.refuse(Wrong::UnknownSet);
            Set::Natural
        });
        w.given(set, &p.ids_of(count, all))
    })
}
/// # Safety
/// See `trognon_at_`. The numbers stay there until the program ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_constant_(
    of: SetOfC,
    numbers: *const c_void,
    count: i32,
    all: *const Let,
) -> Let {
    let x = write(|p, w| {
        let set = set(of).unwrap_or_else(|| {
            w.refuse(Wrong::UnknownSet);
            Set::Natural
        });
        let sizes = p.ids_of(count, all);
        // The numbers do not change before the program ends, so the same ones at the same address are one table.
        let known = p.constants.iter().find(|x| *x.1 == numbers && w.is_constant(*x.0, set, &sizes)).map(|x| *x.0);
        known.unwrap_or_else(|| w.constant(set, &sizes))
    });
    if let Some(program) = unsafe { OPEN.get().as_mut() } {
        program.constants.insert(program.id_of(x), numbers);
    }
    x
}

thread_local! {
    /// What `trognon_with_dependencies` marked last, for the `trognon_copy` around it.
    static WHOLE: Cell<*const c_void> = const { Cell::new(null()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_with_dependencies(x: Let) -> Let {
    WHOLE.set(x.step);
    x
}
/// # Safety
/// `device` comes from `trognon_open_device`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_copy(x: Let, device: *const Device) -> Let {
    let with_dependencies = WHOLE.replace(null()) == x.step && !x.step.is_null();
    let number = unsafe { device.as_ref() }.map(|device| device.number);
    write(|p, w| {
        let number = number.unwrap_or_else(|| {
            w.refuse(Wrong::NoDevice);
            0
        });
        w.copy(p.id_of(x), number, with_dependencies)
    })
}
