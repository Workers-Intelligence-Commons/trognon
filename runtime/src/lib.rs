//! The C interface, described in `include/trognon.h` (ADR 0039, ADR 0049).

mod held;
mod write;

use std::{
    any::Any,
    cell::RefCell,
    env,
    ffi::{CStr, CString, c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    ptr::null,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};
use trognon_gen::{
    mistake::{Mistake, MistakeKind, Place},
    operation::Operation,
};
use trognon_vulkan::{
    Device, Failure, glsl,
    known::Known,
    runner::{Runner, Stop},
    workshop::{Trouble, Workshop},
};
use write::Writing;

#[repr(C)]
pub struct Error {
    code: i32,
    line: i32,
    column: i32,
    length: i32,
    message: *const c_char,
}

#[derive(Debug, Clone)]
pub(crate) struct Said {
    code: i32,
    place: Place,
    message: String,
}

impl Said {
    /// Something that is not in a text.
    fn new(code: i32, message: impl Into<String>) -> Said {
        Said {
            code,
            place: Place::default(),
            message: message.into(),
        }
    }
}

thread_local! {
    /// The last error of this thread, and the message it points to.
    static LAST: RefCell<Option<(Box<Error>, CString)>> = const { RefCell::new(None) };
}

fn code(kind: &MistakeKind) -> i32 {
    use MistakeKind::*;
    match kind {
        Expected(_) | UnknownCharacter(_) | BadName(_) | UnknownWord { .. } => 101,
        NoVersion { .. } => 102,
        UnknownVersion { .. } => 103,
        NameTaken(_) | GivenTwice(_) => 104,
        UnknownValue { .. } => 105,
        UnknownOperation { .. } => 106,
        WrongCount { .. } | ChangedTwice { .. } | Needed(_) => 107,
        UnknownNumber { .. } | MissingNumber { .. } | WrongNumber(_) | TooManyNumbers { .. } => 108,
        WrongResults { .. } => 109,
        WrongType { .. } | WholeNumbers(_) | OnlyNumbers(_) | NotScaled(_) => 110,
        WrongSize { .. } | Uneven { .. } | WrongPart { .. } | Empty(_) | Zero(_) | NotShared(_) => {
            111
        }
        OnlyPart(_) | ChosenTwice(_) | NotRows(_) | NotWhole(_) => 112,
        NothingWanted => 114,
        TooLarge(_) | TooMuchMemory(_) => 115,
        OtherPlace { .. } | OtherRows { .. } | NotGiven(_) | Scales(_) | HasPowers(_) => 117,
        TooDeep => 118,
        NoPrefix(_) => 119,
        UnknownKernel(_)
        | UnknownName(_)
        | UnknownFeature { .. }
        | EndlessEach
        | LooseEnd
        | NoGroups
        | NoCode(_)
        | NotDescribed { .. }
        | NoOperation => 120,
        // Only the text of a program can be wrong in these ways, and the interface reads none.
        ChangedName { .. } | Replaced(_) | Overwritten(_) => FAULT,
    }
}

const FAULT: i32 = 402;

impl From<Mistake> for Said {
    fn from(mistake: Mistake) -> Said {
        Said {
            code: code(&mistake.kind),
            place: mistake.place,
            message: mistake.to_string(),
        }
    }
}

impl From<Trouble> for Said {
    fn from(trouble: Trouble) -> Said {
        match trouble {
            Trouble::NothingRuns(operation) => Said::new(
                303,
                format!(
                    "no kernel that this machine can run does `{operation}` on values of these types and sizes"
                ),
            ),
            Trouble::OutsideKernels { names, said } => Said::new(
                120,
                format!(
                    "the compiler refuses the added kernel `{}`, which is now removed:\n{said}",
                    names.join("`, or `")
                ),
            ),
            Trouble::Store(error) => Said::new(
                306,
                format!("the folder where Trognon keeps what it learned cannot be used: {error}"),
            ),
            Trouble::Refused(glsl::Refusal::NoCompiler(error)) => Said::new(
                304,
                format!("the compiler `glslang` could not be run: {error}"),
            ),
            Trouble::Refused(refusal) => {
                Said::new(FAULT, format!("Trognon wrote a wrong kernel: {refusal:?}"))
            }
            Trouble::Card(failure) => match failure {
                Failure::NoDevice => {
                    Said::new(301, "no graphics card of this machine speaks Vulkan")
                }
                Failure::Unsupported => Said::new(
                    301,
                    "the graphics card, or its driver, lacks something that the kernels need",
                ),
                Failure::NoMemory => Said::new(302, "the graphics card has not enough memory left"),
                Failure::RefusedKernel => {
                    Said::new(305, "the driver of the graphics card refused a kernel")
                }
                Failure::DeviceLost => Said::new(
                    307,
                    "the driver gave up on the graphics card, so its programs have to be freed and written again",
                ),
                Failure::Driver(code) => Said::new(
                    305,
                    format!("the driver of the graphics card failed with code {code}"),
                ),
            },
        }
    }
}

fn fault(panic: Box<dyn Any + Send>) -> Said {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let text = text.or(panic.downcast_ref::<&str>().copied());
    Said::new(
        FAULT,
        format!("Trognon has a fault: {}", text.unwrap_or("unknown")),
    )
}

/// Runs what a function of the interface does. Nothing may unwind into C.
fn answer(work: impl FnOnce() -> Result<(), Said>) -> *const Error {
    let done = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| Err(fault(panic)));
    LAST.with(|last| {
        let Err(said) = done else {
            *last.borrow_mut() = None;
            return null();
        };
        let message = CString::new(said.message.replace('\0', "")).unwrap_or_default();
        let number = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        let error = Box::new(Error {
            code: said.code,
            line: number(said.place.line),
            column: number(said.place.column),
            length: number(said.place.length),
            message: message.as_ptr(),
        });
        let place: *const Error = &*error;
        *last.borrow_mut() = Some((error, message));
        place
    })
}

fn missing(function: &str, name: &str) -> Said {
    Said::new(401, format!("{function}: `{name}` cannot be NULL"))
}

/// Where Trognon keeps what it learned on this machine.
fn folder() -> Result<PathBuf, Said> {
    let path = |name: &str| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    path("TROGNON_CACHE")
        .or_else(|| path("XDG_CACHE_HOME").map(|p| p.join("trognon")))
        .or_else(|| path("LOCALAPPDATA").map(|p| p.join("trognon")))
        .or_else(|| path("HOME").map(|p| p.join(".cache/trognon")))
        .ok_or_else(|| {
            Said::new(
                306,
                "no folder to keep what Trognon learns: set TROGNON_CACHE or HOME",
            )
        })
}

/// What the programs that end from now on can use, in the whole process. A program that already
/// ended keeps what it was made with.
fn known() -> MutexGuard<'static, Arc<Known>> {
    static KNOWN: OnceLock<Mutex<Arc<Known>>> = OnceLock::new();
    unbroken(KNOWN.get_or_init(|| Mutex::new(Known::own())))
}

/// The operations added from outside. A `trognon_operation` holds a place in this list, from 1.
fn added() -> MutexGuard<'static, Vec<Arc<Operation>>> {
    static ADDED: Mutex<Vec<Arc<Operation>>> = Mutex::new(vec![]);
    unbroken(&ADDED)
}

/// What these hold is always replaced in one step, so a panic elsewhere cannot leave it half done.
fn unbroken<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// What the software holds, without seeing inside.
pub struct Program {
    /// The one that its variables hold.
    number: u32,
    /// Nothing before it ends, or when it could not.
    runner: Option<Runner>,
}

/// A call that comes too early or too late.
fn wrong_moment(message: &str) -> Said {
    Said::new(202, message)
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_begin_program() -> *mut Program {
    let begin = || {
        Box::into_raw(Box::new(Program {
            number: write::begin(),
            runner: None,
        }))
    };
    catch_unwind(begin).unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_mistake() -> *const Error {
    answer(|| write::mistake().map_or(Ok(()), Err))
}

/// # Safety
/// `program` was begun here and not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_end_program(program: *mut Program) -> *const Error {
    answer(|| {
        let program =
            unsafe { program.as_mut() }.ok_or(missing("trognon_end_program", "program"))?;
        let writing = write::end(program.number)?;
        let Writing { calls, shared, .. } = writing;
        let named = |kind: MistakeKind| write::said("trognon_end_program", kind);
        let ended = calls.end().map_err(named)?;
        let used = known().clone();
        let workshop = match shared.first() {
            Some((_, held)) => held.workshop.knowing(used.clone()),
            None => {
                let device = Device::open().map_err(Trouble::from)?;
                Workshop::open(device, &folder()?)?.knowing(used.clone())
            }
        };
        let values = shared.iter().map(|(variable, held)| {
            // Nothing leaves out what comes from outside.
            let id = ended.values[*variable].expect("a value that the program gives");
            (id, held.clone())
        });
        let runner = Runner::new(Rc::new(workshop), ended.program, values.collect());
        // The next programs do without it, and the software can add it again once corrected.
        if let Err(Trouble::OutsideKernels { names, .. }) = &runner {
            let mut known = known();
            // Otherwise another thread already changed it, and may have added a corrected kernel.
            if Arc::ptr_eq(&known, &used) {
                *known = Arc::new(known.without(names));
            }
        }
        let runner = runner?;
        for (variable, id) in ended.values.iter().enumerate() {
            if let Some(held) = id.and_then(|id| runner.held(id)) {
                held::add(held::Value::new(program.number, variable), held);
            }
        }
        program.runner = Some(runner);
        Ok(())
    })
}

/// # Safety
/// `program` was begun here and not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_run(program: *mut Program) -> *const Error {
    answer(|| {
        let program = unsafe { program.as_ref() }.ok_or(missing("trognon_run", "program"))?;
        let early = "trognon_run: this program did not end without a mistake, so it cannot run";
        let runner = program.runner.as_ref().ok_or(wrong_moment(early))?;
        runner.run().map_err(|stop| match stop {
            Stop::Trouble(trouble) => trouble.into(),
            Stop::NeverGiven(place) => {
                let held = runner.given().nth(place).expect("a given value");
                let (kind, row, rows, _) = held.value.shape();
                let kind = kind.name();
                Said::new(
                    201,
                    format!(
                        "trognon_run: a value that the program gives never received any numbers. It is number {} of those that it gives, and holds `{kind}` numbers in {rows} rows of {row}",
                        place + 1
                    ),
                )
            }
        })
    })
}

/// # Safety
/// `numbers` leads to all the numbers of the value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_set(value: held::Value, numbers: *const c_void) -> *const Error {
    answer(|| {
        let held = held::find(value).filter(|held| held.is_given());
        let held = held.ok_or(Said::new(
            105,
            "trognon_set: this variable does not stand for a value that a program gives, once this program has ended",
        ))?;
        if numbers.is_null() {
            return Err(missing("trognon_set", "numbers"));
        }
        held.write(unsafe { std::slice::from_raw_parts(numbers.cast(), held.bytes()) });
        Ok(())
    })
}

/// # Safety
/// `numbers` has room for all the numbers of the value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_get(value: held::Value, numbers: *mut c_void) -> *const Error {
    answer(|| {
        let held = held::find(value).filter(|held| held.is_wanted());
        let held = held.ok_or(Said::new(
            105,
            "trognon_get: this variable does not stand for a result of a program, once this program has ended",
        ))?;
        if numbers.is_null() {
            return Err(missing("trognon_get", "numbers"));
        }
        if !held.is_filled() {
            let early =
                "trognon_get: this result has no numbers yet, because its program did not run";
            return Err(Said::new(201, early));
        }
        held.read(unsafe { std::slice::from_raw_parts_mut(numbers.cast(), held.bytes()) });
        Ok(())
    })
}

/// # Safety
/// `program` was begun here and not freed, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_free(program: *mut Program) {
    if program.is_null() {
        return;
    }
    let free = || {
        let program = unsafe { Box::from_raw(program) };
        // A program can be freed before it ends.
        write::forget(program.number);
        drop(program.runner);
        held::clean();
    };
    // There is nobody to tell.
    let _ = catch_unwind(AssertUnwindSafe(free));
}

/// # Safety
/// `text` ends with a zero.
unsafe fn text<'a>(function: &str, text: *const c_char) -> Result<std::borrow::Cow<'a, str>, Said> {
    if text.is_null() {
        return Err(missing(function, "text"));
    }
    // A byte that is no character becomes one that means nothing, and is told as such.
    Ok(unsafe { CStr::from_ptr(text) }.to_string_lossy())
}

/// # Safety
/// `text` ends with a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_add_operation(
    text: *const c_char,
    operation: *mut write::Outside,
) -> *const Error {
    answer(|| {
        let place =
            unsafe { operation.as_mut() }.ok_or(missing("trognon_add_operation", "operation"))?;
        *place = write::Outside::default();
        let text = unsafe { self::text("trognon_add_operation", text) }?;
        let mut known = known();
        let (new, operation) = known.with_operation(&text)?;
        let mut added = added();
        added.push(operation);
        *known = Arc::new(new);
        *place = write::Outside::new(added.len());
        Ok(())
    })
}

/// # Safety
/// `text` ends with a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_add_kernel(text: *const c_char) -> *const Error {
    answer(|| {
        let text = unsafe { self::text("trognon_add_kernel", text) }?;
        let mut known = known();
        *known = Arc::new(known.with_kernel(&text)?);
        Ok(())
    })
}
