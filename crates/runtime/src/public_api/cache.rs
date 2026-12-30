//! Where the software wants the fastest kernels to be remembered.

use crate::public_api::{file::path_of, log};
use std::{
    ffi::{CStr, c_char},
    sync::{Arc, LazyLock},
};
use crate::kernel_selection::plan::cache::Cache;

/// One file for all the programs.
static CACHE: LazyLock<Arc<Cache>> = LazyLock::new(|| Arc::new(Cache::new(|why| log::say(log::WARNING, || why))));

pub fn cache() -> Arc<Cache> {
    CACHE.clone()
}

/// # Safety
/// `path` is null or a text that ends with a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_write_kernels_cache(path: *const c_char) {
    CACHE.set((!path.is_null()).then(|| path_of(unsafe { CStr::from_ptr(path) })));
}
