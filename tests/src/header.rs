//! The functions of the C header, as C sees them.

use std::ffi::{c_char, c_int, c_void};
// Their code is in this library.
use trognon as _;

macro_rules! hidden {
    ($($name:ident)*) => { $(#[repr(C)] pub struct $name { _hidden: [u8; 0] })* };
}
hidden! { Program Run Device }

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Let(pub *const c_void);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Error {
    pub code: c_int,
    pub message: *const c_char,
}
pub const NO_ERROR: c_int = 0;
pub const WRONG_PROGRAM: c_int = 1;
pub const NOT_GIVEN: c_int = 2;
pub const OUTSIDE: c_int = 3;
pub const NO_ROOM: c_int = 4;

impl Error {
    pub fn text(&self) -> String {
        if self.message.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(self.message) }.to_string_lossy().into() }
    }
}

/// A step, as `c/written.c` reads it.
#[repr(C)]
#[derive(Clone)]
pub struct Step {
    pub what: c_int,
    pub number: f64,
    pub a: c_int,
    pub b: c_int,
    pub c: c_int,
    pub set: c_int,
    pub next: c_int,
    pub count: c_int,
    pub all: [c_int; 8],
    pub copy: c_int,
    pub numbers: *const c_void,
}

pub type Callback = extern "C" fn(Error, *mut c_void);

unsafe extern "C" {
    pub fn test_write(steps: *const Step, count: c_int, device: *mut Device, x: *mut Let, original: *mut Let);
    pub fn test_write_to(run: *mut Run, x: Let, set: c_int, to: *mut c_void);

    pub fn trognon_begin() -> *mut Program;
    pub fn trognon_end(program: *mut Program) -> Error;
    pub fn trognon_free_program(program: *mut Program);
    pub fn trognon_source_location(file: *const c_char, line: c_int, column: c_int);
    pub fn trognon_number(x: f64) -> Let;
    pub fn trognon_runs() -> Let;
    pub fn trognon_at_most_(most: u32) -> Let;
    pub fn trognon_add_(a: Let, b: Let) -> Let;
    pub fn trognon_divide_(a: Let, b: Let) -> Let;
    pub fn trognon_multiply_(a: Let, b: Let) -> Let;
    pub fn trognon_exp_(a: Let) -> Let;
    pub fn trognon_if_(a: Let, b: Let, c: Let) -> Let;
    pub fn trognon_in_(limit: Let) -> Let;
    pub fn trognon_size_of(index: Let) -> Let;
    pub fn trognon_before_(index: Let, start: Let) -> Let;
    pub fn trognon_next(before: Let, value: Let);
    pub fn trognon_last(before: Let) -> Let;
    pub fn trognon_at_(table: Let, count: c_int, all: *const Let) -> Let;
    pub fn trognon_for_all_(value: Let, count: c_int, all: *const Let) -> Let;
    pub fn trognon_replace_(table: Let, by: Let, count: c_int, all: *const Let) -> Let;
    pub fn trognon_given_(set: c_int, count: c_int, all: *const Let) -> Let;
    pub fn trognon_constant_(set: c_int, numbers: *const c_void, count: c_int, all: *const Let) -> Let;
    pub fn trognon_new_run(program: *mut Program) -> *mut Run;
    pub fn trognon_read_from(run: *mut Run, x: Let, numbers: *const c_void);
    pub fn trognon_write_to_(run: *mut Run, x: Let, set: c_int, to: *mut c_void);
    pub fn trognon_start(run: *mut Run) -> Error;
    pub fn trognon_callback_when_done(run: *mut Run, callback: Callback, data: *mut c_void);
    pub fn trognon_free_run(run: *mut Run);
    pub fn trognon_open_device(number: c_int) -> *mut Device;
    pub fn trognon_free_device(device: *mut Device);
    pub fn trognon_limit_memory(device: *mut Device, bytes: u64);
    pub fn trognon_write_kernels_cache(path: *const c_char);
    pub fn trognon_add_kernel(folder: *const c_char) -> Error;
    pub fn trognon_callback_for_logs(level: c_int, callback: Option<extern "C" fn(c_int, *const c_char, *mut c_void)>, data: *mut c_void);
    pub fn trognon_copy(x: Let, device: *mut Device) -> Let;
    pub fn trognon_with_dependencies(x: Let) -> Let;
}
