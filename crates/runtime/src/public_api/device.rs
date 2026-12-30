//! The graphics cards that the software opens.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};
use crate::kernel_selection::plan::room::Share;

/// What Trognon takes on each graphics card, for all the programs.
static SHARES: LazyLock<Mutex<HashMap<u32, Arc<Share>>>> = LazyLock::new(Mutex::default);

pub fn share(number: u32) -> Arc<Share> {
    // Nothing panics while it holds the lock.
    SHARES.lock().unwrap_or_else(|x| x.into_inner()).entry(number).or_default().clone()
}

pub struct Device {
    pub number: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn trognon_open_device(number: i32) -> *mut Device {
    let Ok(number) = u32::try_from(number) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(Device { number }))
}

/// # Safety
/// `device` comes from `trognon_open_device` and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_free_device(device: *mut Device) {
    if !device.is_null() {
        drop(unsafe { Box::from_raw(device) });
    }
}

/// # Safety
/// `device` comes from `trognon_open_device`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_limit_memory(device: *mut Device, bytes: u64) {
    if let Some(device) = unsafe { device.as_ref() } {
        share(device.number).set_limit(bytes);
    }
}
