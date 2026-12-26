//! The paths that the software gives.

use std::{ffi::CStr, path::PathBuf};

#[cfg(unix)]
pub fn path_of(path: &CStr) -> PathBuf {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    OsStr::from_bytes(path.to_bytes()).into()
}
#[cfg(not(unix))]
pub fn path_of(path: &CStr) -> PathBuf {
    path.to_string_lossy().into_owned().into()
}
