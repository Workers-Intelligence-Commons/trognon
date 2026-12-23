//! The C interface, described in `include/trognon.h` (ADR 0039).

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
use trognon_gen::mistake::{Mistake, MistakeKind, Place};
use trognon_vulkan::{
    Device, Failure, glsl,
    known::Known,
    runner::{Refusal, Runner},
    workshop::{Trouble, Workshop},
};

#[repr(C)]
pub struct Error {
    code: i32,
    line: i32,
    column: i32,
    length: i32,
    message: *const c_char,
}

struct Said {
    code: i32,
    place: Place,
    message: String,
}

impl Said {
    /// Something that is not in the text.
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
        WrongCount { .. } | ChangedTwice { .. } => 107,
        UnknownNumber { .. } | MissingNumber { .. } => 108,
        WrongResults { .. } | ChangedName { .. } => 109,
        WrongType { .. } | WholeNumbers(_) | Powers(_) => 110,
        WrongSize { .. } | Uneven { .. } | WrongPart { .. } | Empty(_) => 111,
        Replaced(_) => 112,
        Overwritten(_) => 113,
        NothingWanted => 114,
        TooLarge(_) | TooMuchMemory(_) => 115,
        OtherBeside { .. } => 116,
        OtherPlace { .. } | OtherRows { .. } => 117,
        TooDeep => 118,
        NoPrefix(_) => 119,
        NeverGiven(_) => 201,
        UnknownKernel(_)
        | UnknownName(_)
        | UnknownFeature { .. }
        | EndlessEach
        | LooseEnd
        | NoGroups
        | NoCode(_)
        | NotDescribed { .. }
        | NoOperation => 120,
    }
}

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
                Said::new(402, format!("Trognon wrote a wrong kernel: {refusal:?}"))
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
                    "the driver gave up on the graphics card, so its programs have to be prepared again",
                ),
                Failure::Driver(code) => Said::new(
                    305,
                    format!("the driver of the graphics card failed with code {code}"),
                ),
            },
        }
    }
}

impl From<Refusal> for Said {
    fn from(refusal: Refusal) -> Said {
        match refusal {
            Refusal::Mistake(mistake) => mistake.into(),
            Refusal::Trouble(trouble) => trouble.into(),
        }
    }
}

fn fault(panic: Box<dyn Any + Send>) -> Said {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let text = text.or(panic.downcast_ref::<&str>().copied());
    Said::new(
        402,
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

fn missing(name: &str) -> Said {
    Said::new(401, format!("`{name}` cannot be NULL"))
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

/// # Safety
/// `text` ends with a zero, and `beside` was prepared here and not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_prepare(
    text: *const c_char,
    beside: *const Runner,
    program: *mut *mut Runner,
) -> *const Error {
    answer(|| {
        let program = unsafe { program.as_mut() }.ok_or(missing("program"))?;
        *program = std::ptr::null_mut();
        if text.is_null() {
            return Err(missing("text"));
        }
        // A byte that is no character becomes one that means nothing, and is told as such.
        let text = &unsafe { CStr::from_ptr(text) }.to_string_lossy();
        let beside = unsafe { beside.as_ref() };
        let known = known().clone();
        let workshop = match beside {
            Some(beside) => beside.workshop().knowing(known),
            None => {
                // A wrong text is told even where no card can run it.
                known.read(text).map_err(Said::from)?;
                let device = Device::open().map_err(Trouble::from)?;
                Workshop::open(device, &folder()?)?.knowing(known)
            }
        };
        let runner = Runner::new(Rc::new(workshop), text, beside);
        // The next programs do without it, and the software can add it again once corrected.
        if let Err(Refusal::Trouble(Trouble::OutsideKernels { names, .. })) = &runner {
            let mut known = self::known();
            *known = Arc::new(known.without(names));
        }
        *program = Box::into_raw(Box::new(runner?));
        Ok(())
    })
}

/// What the programs prepared from now on can use, in the whole process. A program that is
/// already prepared keeps what it was made with.
fn known() -> MutexGuard<'static, Arc<Known>> {
    static KNOWN: OnceLock<Mutex<Arc<Known>>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| Mutex::new(Known::own()));
    // It is replaced in one step, so a panic elsewhere cannot leave it half done.
    known.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// # Safety
/// `text` ends with a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_add(text: *const c_char) -> *const Error {
    answer(|| {
        if text.is_null() {
            return Err(missing("text"));
        }
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
        let mut known = known();
        *known = Arc::new(known.with(&text)?);
        Ok(())
    })
}

/// # Safety
/// `program` was prepared here and not freed. The lists have as many pointers as the program
/// has values, and each pointer that is not null leads to all the numbers of its value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_run(
    program: *mut Runner,
    given: *const *const c_void,
    wanted: *const *mut c_void,
) -> *const Error {
    answer(|| {
        let program = unsafe { program.as_ref() }.ok_or(missing("program"))?;
        let given: Vec<Option<&[u8]>> = program
            .given()
            .enumerate()
            .map(|(i, bytes)| unsafe {
                let start = if given.is_null() {
                    null()
                } else {
                    *given.add(i)
                };
                (!start.is_null()).then(|| std::slice::from_raw_parts(start.cast(), bytes))
            })
            .collect();
        program.run(&given)?;
        // A result can go where a given value came from, which nobody reads any more.
        for (i, bytes) in program.wanted().enumerate().filter(|_| !wanted.is_null()) {
            let start = unsafe { *wanted.add(i) };
            if !start.is_null() {
                let numbers = unsafe { std::slice::from_raw_parts_mut(start.cast(), bytes) };
                program.read(i, numbers);
            }
        }
        Ok(())
    })
}

/// # Safety
/// `program` was prepared here and not freed, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_free(program: *mut Runner) {
    if !program.is_null() {
        let free = || drop(unsafe { Box::from_raw(program) });
        // There is nobody to tell.
        let _ = catch_unwind(AssertUnwindSafe(free));
    }
}
