//! Errors as C reads them.

use std::{
    ffi::{CString, c_char},
    ptr::null,
};
use trognon_user_program::{Mistake, Wrong};

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    NoError = 0,
    WrongProgram,
    NotGiven,
    Outside,
    NoRoom,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Error {
    code: Code,
    pub(super) message: *const c_char,
}

impl Error {
    pub const NONE: Error = Error {
        code: Code::NoError,
        message: null(),
    };
}

/// Holds the message for as long as C can read it.
pub struct Held {
    code: Code,
    message: CString,
}

impl Held {
    pub fn new(code: Code, message: String) -> Held {
        let message = CString::new(message.replace('\0', " ")).expect("no zero is left");
        Held { code, message }
    }
    pub fn nothing() -> Held {
        Held { code: Code::NoError, message: CString::default() }
    }
    pub fn is_same(&self, other: &Held) -> bool {
        (self.code, &self.message) == (other.code, &other.message)
    }
    pub fn error(&self) -> Error {
        Error {
            code: self.code,
            message: self.message.as_ptr(),
        }
    }
}

impl From<Mistake> for Held {
    fn from(mistake: Mistake) -> Held {
        let code = match mistake.wrong {
            Wrong::Outside { .. } => Code::Outside,
            _ => Code::WrongProgram,
        };
        Held::new(code, mistake.to_string())
    }
}
