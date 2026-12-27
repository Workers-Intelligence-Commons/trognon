//! What Trognon says, only where the software asks for it (ADR 0055).

use std::{
    ffi::{CString, c_char, c_void},
    ptr::null_mut,
    sync::Mutex,
};

pub const WARNING: u32 = 1;
pub const INFORMATION: u32 = 2;

type Callback = extern "C" fn(u32, *const c_char, *mut c_void);
struct To(u32, Option<Callback>, *mut c_void);
// The software gives them for any thread of Trognon.
unsafe impl Send for To {}
static TO: Mutex<To> = Mutex::new(To(0, None, null_mut()));

/// Says it when the software wants this level.
pub fn say(level: u32, message: impl FnOnce() -> String) {
    let (callback, data) = {
        let to = TO.lock().unwrap_or_else(|x| x.into_inner());
        let Some(callback) = to.1.filter(|_| level <= to.0) else { return };
        (callback, to.2)
    };
    let message = CString::new(message().replace('\0', " ")).expect("no zero is left");
    callback(level, message.as_ptr(), data);
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_callback_for_logs(level: u32, callback: Option<Callback>, data: *mut c_void) {
    *TO.lock().unwrap_or_else(|x| x.into_inner()) = To(level, callback, data);
}
