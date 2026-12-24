//! The functions that add something to the program that a thread is writing. After a mistake, they do
//! nothing.

use crate::{
    Said, added, code, fault,
    held::{self, Value},
    known, wrong_moment,
};
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use trognon_gen::{
    calls::{Calls, Variable},
    formula::{Function, Sign},
    mistake::{MistakeKind, Place},
    operation::Role,
    schedule::Kind,
};
use trognon_vulkan::runner::Held;

/// A `trognon_numbers`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Numbers(Value);

/// A `trognon_places`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Places(Value);

/// A `trognon_operation`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Outside {
    /// From 1, because zero stands for no operation.
    index: u32,
}

impl Outside {
    pub fn new(index: usize) -> Outside {
        let index = u32::try_from(index).expect("fewer operations");
        Outside { index }
    }
}

/// A program that is not whole yet.
pub struct Writing {
    number: u32,
    pub calls: Calls,
    /// The values of other programs that it uses, with their memory.
    pub shared: Vec<(Variable, Arc<Held>)>,
    mistake: Option<Said>,
}

#[derive(Default)]
struct Thread {
    writing: Option<Writing>,
    /// The mistake of a call made while the thread writes no program.
    outside: Option<Said>,
}

thread_local! {
    static THREAD: RefCell<Thread> = RefCell::default();
}

/// Begins a program and gives its number.
pub fn begin() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    THREAD.with_borrow_mut(|thread| {
        thread.outside = None;
        let mistake = thread.writing.is_some().then(|| {
            wrong_moment(
                "trognon_begin_program: this thread began another program that did not end",
            )
        });
        // Nobody can tell to which of the two the next calls belong.
        thread.writing = Some(Writing {
            number,
            calls: Calls::default(),
            shared: vec![],
            mistake,
        });
    });
    number
}

/// The first mistake of what this thread writes.
pub fn mistake() -> Option<Said> {
    THREAD.with_borrow(|thread| match &thread.writing {
        Some(writing) => writing.mistake.clone(),
        None => thread.outside.clone(),
    })
}

/// The program of this number, which the thread stops writing.
pub fn end(number: u32) -> Result<Writing, Said> {
    THREAD.with_borrow_mut(|thread| {
        let writing = thread.writing.take_if(|w| w.number == number);
        let mut writing = writing.ok_or_else(|| {
            wrong_moment("trognon_end_program: this thread is not writing this program")
        })?;
        match writing.mistake.take() {
            Some(mistake) => Err(mistake),
            None => Ok(writing),
        }
    })
}

pub fn forget(number: u32) {
    THREAD.with_borrow_mut(|thread| {
        thread.writing.take_if(|w| w.number == number);
    });
}

/// A mistake of a call to this function.
pub fn said(function: &str, kind: MistakeKind) -> Said {
    Said {
        code: code(&kind),
        place: Place::default(),
        message: format!("{function}: {kind}"),
    }
}

/// Why a call adds nothing.
enum Wrong {
    Mistake(MistakeKind),
    /// Something that is not about what the program calculates, with its code.
    Other(i32, String),
}

impl From<MistakeKind> for Wrong {
    fn from(kind: MistakeKind) -> Wrong {
        Wrong::Mistake(kind)
    }
}

/// Adds something to the program of this thread. After a mistake, it gives what stands for no value.
fn call<T: Default>(function: &str, work: impl FnOnce(&mut Writing) -> Result<T, Wrong>) -> T {
    THREAD.with_borrow_mut(|thread| {
        let Some(writing) = &mut thread.writing else {
            let early =
                "trognon_begin_program comes before this call, and trognon_end_program after";
            let early = || wrong_moment(&format!("{function}: {early}"));
            thread.outside.get_or_insert_with(early);
            return T::default();
        };
        if writing.mistake.is_some() {
            return T::default();
        }
        // Nothing may unwind into C.
        let done = catch_unwind(AssertUnwindSafe(|| work(writing)));
        writing.mistake = match done {
            Ok(Ok(made)) => return made,
            Ok(Err(Wrong::Mistake(kind))) => Some(said(function, kind)),
            Ok(Err(Wrong::Other(code, message))) => {
                Some(Said::new(code, format!("{function}: {message}")))
            }
            Err(panic) => Some(fault(panic)),
        };
        T::default()
    })
}

impl Writing {
    fn made(&self, variable: Variable) -> Value {
        Value::new(self.number, variable)
    }

    /// What a variable of the software stands for in this program.
    fn own(&mut self, value: Value, name: &str) -> Result<Variable, Wrong> {
        if value.program == self.number {
            let variable = value.variable().filter(|v| *v < self.calls.count());
            return variable.ok_or_else(|| unknown(name));
        }
        let held = held::find(value).ok_or_else(|| unknown(name))?;
        let first = self.shared.first();
        if first.is_some_and(|f| !Rc::ptr_eq(&f.1.workshop.device, &held.workshop.device)) {
            let message = format!(
                "`{name}` belongs to a program that shares no memory with the others whose values this one uses"
            );
            return Err(Wrong::Other(116, message));
        }
        Ok(self.give_again(&held)?)
    }

    /// Gives a value that another program holds.
    fn give_again(&mut self, held: &Arc<Held>) -> Result<Variable, MistakeKind> {
        if let Some(known) = self.shared.iter().find(|s| Arc::ptr_eq(&s.1, held)) {
            return Ok(known.0);
        }
        let powers = held.powers.as_ref().map(|powers| self.give_again(powers));
        let (kind, row, rows, below) = held.value.shape();
        let given = self
            .calls
            .give(kind, [row, rows], below, powers.transpose()?)?;
        self.shared.push((given, held.clone()));
        Ok(given)
    }

    /// Applies an operation of Trognon that gives one result.
    fn apply(
        &mut self,
        operation: &str,
        values: &[(Value, &str)],
        numbers: &[f64],
    ) -> Result<Value, Wrong> {
        let own = values.iter().map(|(value, name)| self.own(*value, name));
        let own = own.collect::<Result<Vec<_>, _>>()?;
        let operation = known().operations[operation].clone();
        let takes = operation.ports.iter().filter(|p| p.role != Role::Gives);
        assert!(takes.map(|p| &p.name[..]).eq(values.iter().map(|v| v.1)));
        let made = self.calls.apply(&operation, &own, numbers)?;
        Ok(self.made(made[0]))
    }
}

fn unknown(name: &str) -> Wrong {
    let message = format!(
        "the variable `{name}` stands for no value that this program can use. It is empty, or its program was freed, or it is not a value that another program gives or wants"
    );
    Wrong::Other(105, message)
}

fn kind(number: u32) -> Result<Kind, Wrong> {
    Ok(match number {
        1 => Kind::Half,
        2 => Kind::Single,
        3 => Kind::Quarter,
        4 => Kind::Eighth,
        5 => Kind::Power,
        _ => {
            let message = format!("{number} is not one of the types of `trognon_type`");
            return Err(Wrong::Other(110, message));
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_give(kind: u32, row: u32, rows: u32) -> Numbers {
    call("trognon_give", |writing| {
        let kind = self::kind(kind)?;
        let given = writing.calls.give(kind, [row, rows], None, None)?;
        Ok(Numbers(writing.made(given)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_give_scaled(kind: u32, row: u32, rows: u32, powers: Numbers) -> Numbers {
    call("trognon_give_scaled", |writing| {
        let kind = self::kind(kind)?;
        let powers = writing.own(powers.0, "powers")?;
        let given = writing.calls.give(kind, [row, rows], None, Some(powers))?;
        Ok(Numbers(writing.made(given)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_give_places(row: u32, rows: u32, below: u32) -> Places {
    call("trognon_give_places", |writing| {
        let given = writing
            .calls
            .give(Kind::Whole, [row, rows], Some(below), None)?;
        Ok(Places(writing.made(given)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_want(value: Value) {
    call("trognon_want", |writing| {
        let value = writing.own(value, "value")?;
        Ok(writing.calls.want(value)?)
    })
}

/// A call that takes `x` and gives other numbers.
fn on(
    function: &str,
    x: Numbers,
    work: impl FnOnce(&mut Calls, Variable) -> Result<Variable, MistakeKind>,
) -> Numbers {
    call(function, |writing| {
        let x = writing.own(x.0, "x")?;
        let made = work(&mut writing.calls, x)?;
        Ok(Numbers(writing.made(made)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_part(x: Numbers, from: u32, to: u32) -> Numbers {
    on("trognon_part", x, |calls, x| calls.part(x, from, to))
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_columns(x: Numbers, chosen: Places) -> Numbers {
    call("trognon_columns", |writing| {
        let x = writing.own(x.0, "x")?;
        let chosen = writing.own(chosen.0, "chosen")?;
        let made = writing.calls.columns(x, chosen)?;
        Ok(Numbers(writing.made(made)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_rows(x: Numbers, chosen: Places, together: u32) -> Numbers {
    call("trognon_rows", |writing| {
        let x = writing.own(x.0, "x")?;
        let chosen = writing.own(chosen.0, "chosen")?;
        let made = writing.calls.rows(x, chosen, together)?;
        Ok(Numbers(writing.made(made)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_repeated(x: Numbers, times: u32) -> Numbers {
    on("trognon_repeated", x, |calls, x| calls.repeated(x, times))
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_put(memory: Numbers, x: Numbers) {
    call("trognon_put", |writing| {
        let memory = writing.own(memory.0, "memory")?;
        let x = writing.own(x.0, "x")?;
        Ok(writing.calls.put(memory, x)?)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_number(number: f64) -> Numbers {
    call("trognon_number", |writing| {
        let made = writing.calls.number(number)?;
        Ok(Numbers(writing.made(made)))
    })
}

/// A call that takes two values of a formula.
fn pair(function: &str, a: Numbers, sign: Sign, b: Numbers) -> Numbers {
    call(function, |writing| {
        let (a, b) = (writing.own(a.0, "a")?, writing.own(b.0, "b")?);
        let made = writing.calls.pair(a, sign, b)?;
        Ok(Numbers(writing.made(made)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_plus(a: Numbers, b: Numbers) -> Numbers {
    pair("trognon_plus", a, Sign::Plus, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_minus(a: Numbers, b: Numbers) -> Numbers {
    pair("trognon_minus", a, Sign::Minus, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_times(a: Numbers, b: Numbers) -> Numbers {
    pair("trognon_times", a, Sign::Times, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_over(a: Numbers, b: Numbers) -> Numbers {
    pair("trognon_over", a, Sign::Over, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_max(a: Numbers, b: Numbers) -> Numbers {
    pair("trognon_max", a, Sign::Largest, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_opposite(x: Numbers) -> Numbers {
    on("trognon_opposite", x, Calls::opposite)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_exp(x: Numbers) -> Numbers {
    on("trognon_exp", x, |calls, x| calls.of(Function::Exp, x))
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_log(x: Numbers) -> Numbers {
    on("trognon_log", x, |calls, x| calls.of(Function::Log, x))
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_sqrt(x: Numbers) -> Numbers {
    on("trognon_sqrt", x, |calls, x| calls.of(Function::Sqrt, x))
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_tanh(x: Numbers) -> Numbers {
    on("trognon_tanh", x, |calls, x| calls.of(Function::Tanh, x))
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_sum(x: Numbers) -> Numbers {
    on("trognon_sum", x, Calls::sum)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_stored(kind: u32, x: Numbers) -> Numbers {
    call("trognon_stored", |writing| {
        let kind = self::kind(kind)?;
        let x = writing.own(x.0, "x")?;
        let made = writing.calls.stored(kind, x)?;
        Ok(Numbers(writing.made(made)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_matrix_product(left: Numbers, right: Numbers, matrices: u32) -> Numbers {
    call("trognon_matrix_product", |writing| {
        let values = [(left.0, "left"), (right.0, "right")];
        let made = writing.apply("matrix_product", &values, &[matrices.into()]);
        made.map(Numbers)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_rms_norm(
    input: Numbers,
    scale: Numbers,
    floor: f64,
    groups: u32,
) -> Numbers {
    call("trognon_rms_norm", |writing| {
        let values = [(input.0, "input"), (scale.0, "scale")];
        let made = writing.apply("rms_norm", &values, &[floor, groups.into()]);
        made.map(Numbers)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_mix(streams: Numbers, weights: Numbers) -> Numbers {
    call("trognon_mix", |writing| {
        let values = [(streams.0, "streams"), (weights.0, "weights")];
        writing.apply("mix", &values, &[]).map(Numbers)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_attention(
    queries: Numbers,
    keys: Numbers,
    values: Numbers,
    among: Places,
    sets: u32,
) -> Numbers {
    call("trognon_attention", |writing| {
        let values = [
            (queries.0, "queries"),
            (keys.0, "keys"),
            (values.0, "values"),
            (among.0, "among"),
        ];
        let made = writing.apply("attention", &values, &[sets.into()]);
        made.map(Numbers)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_linear_attention(
    queries: Numbers,
    keys: Numbers,
    values: Numbers,
    keep: Numbers,
    strength: Numbers,
    state: Numbers,
) -> Numbers {
    call("trognon_linear_attention", |writing| {
        let values = [
            (queries.0, "queries"),
            (keys.0, "keys"),
            (values.0, "values"),
            (keep.0, "keep"),
            (strength.0, "strength"),
            (state.0, "state"),
        ];
        writing.apply("linear_attention", &values, &[]).map(Numbers)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_short_convolution(
    input: Numbers,
    weights: Numbers,
    before: Numbers,
) -> Numbers {
    call("trognon_short_convolution", |writing| {
        let values = [
            (input.0, "input"),
            (weights.0, "weights"),
            (before.0, "before"),
        ];
        writing
            .apply("short_convolution", &values, &[])
            .map(Numbers)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_choose(input: Numbers, among: Places, count: u32) -> Places {
    call("trognon_choose", |writing| {
        let values = [(input.0, "input"), (among.0, "among")];
        let made = writing.apply("choose", &values, &[count.into()]);
        made.map(Places)
    })
}

/// # Safety
/// Each list has as many things as its count says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_apply(
    operation: Outside,
    values: *const Value,
    value_count: u32,
    numbers: *const f64,
    number_count: u32,
    results: *mut Value,
    result_count: u32,
) {
    // `results` can be the same list as `values`, so the values are read before it changes.
    let taken: Vec<Value> = match values.is_null() {
        true => vec![],
        false => (0..value_count as usize)
            .map(|i| unsafe { *values.add(i) })
            .collect(),
    };
    if !results.is_null() {
        // After a mistake, they stand for no value.
        (0..result_count as usize).for_each(|i| unsafe { results.add(i).write(Value::default()) });
    }
    call("trognon_apply", |writing| {
        let lists = [
            ("values", values.is_null(), value_count),
            ("numbers", numbers.is_null(), number_count),
            ("results", results.is_null(), result_count),
        ];
        if let Some((name, ..)) = lists.into_iter().find(|l| l.1 && l.2 > 0) {
            return Err(Wrong::Other(401, format!("`{name}` cannot be NULL")));
        }
        // An empty list can be NULL, which a slice cannot be.
        let (numbers, results) = unsafe {
            (
                (0..number_count as usize).map(|i| *numbers.add(i)),
                (0..result_count as usize).map(|i| results.add(i)),
            )
        };
        let index = (operation.index as usize).checked_sub(1);
        let operation = index.and_then(|index| added().get(index).cloned());
        let operation = operation.ok_or_else(|| {
            let message = "the variable `operation` stands for no operation that was added";
            Wrong::Other(106, message.to_string())
        })?;
        let gives = operation.with(Role::Gives).map(|p| p.1.name.clone());
        let gives: Vec<String> = gives.collect();
        if gives.len() != result_count as usize {
            let message = format!(
                "there is room for {result_count} results, but `{}` gives {}: `{}`",
                operation.name,
                gives.len(),
                gives.join("`, `")
            );
            return Err(Wrong::Other(109, message));
        }
        let own = taken.iter().enumerate();
        let own = own.map(|(i, value)| writing.own(*value, &format!("values[{i}]")));
        let own = own.collect::<Result<Vec<_>, _>>()?;
        let numbers: Vec<f64> = numbers.collect();
        let made = writing.calls.apply(&operation, &own, &numbers)?;
        for (place, variable) in results.zip(made) {
            unsafe { place.write(writing.made(variable)) };
        }
        Ok(())
    })
}
