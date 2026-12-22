//! Keeps what was made on a machine, so that it is not made twice (ADR 0027).

use crate::hash::{Hash, sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A folder with two others inside. `artifacts` holds each thing under its own
/// hash. `made` says, under the hash of what a thing was made from, which
/// artifact it gave and with which tool.
#[derive(Clone)]
pub struct Store {
    folder: PathBuf,
}

pub struct Kept {
    pub bytes: Vec<u8>,
    pub tool: String,
}

impl Store {
    pub fn open(folder: &Path) -> io::Result<Store> {
        for inside in ["artifacts", "made"] {
            fs::create_dir_all(folder.join(inside))?;
        }
        Ok(Store {
            folder: folder.to_path_buf(),
        })
    }

    /// Nothing when it was never kept, or when its bytes no longer match their hash.
    pub fn find(&self, from: &[u8]) -> Option<Kept> {
        let made = fs::read_to_string(self.made(from)).ok()?;
        let (hash, tool) = made.split_once('\n')?;
        // Only a hash may name a file, whatever the folder holds.
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let bytes = fs::read(self.folder.join("artifacts").join(hash)).ok()?;
        (sha256(&bytes).to_string() == hash).then(|| Kept {
            bytes,
            tool: tool.to_string(),
        })
    }

    pub fn keep(&self, from: &[u8], bytes: &[u8], tool: &str) -> io::Result<Hash> {
        let hash = sha256(bytes);
        // The artifact first: `made` never names one that is not there.
        self.write(&self.folder.join("artifacts").join(hash.to_string()), bytes)?;
        self.write(&self.made(from), format!("{hash}\n{tool}").as_bytes())?;
        Ok(hash)
    }

    fn made(&self, from: &[u8]) -> PathBuf {
        self.folder.join("made").join(sha256(from).to_string())
    }

    /// A reader sees the whole file or none of it, even with several programs at once.
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let whole = self
            .folder
            .join(format!("{}-{number}.part", std::process::id()));
        let done = fs::write(&whole, bytes).and_then(|()| fs::rename(&whole, path));
        if done.is_err() {
            let _ = fs::remove_file(&whole);
        }
        done
    }
}
