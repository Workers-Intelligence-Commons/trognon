//! What the tests that use the programs of the repository share.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use trognon_gen::program::Program;
use trognon_tests::operations;

/// Held by a test that measures, so that another one does not disturb it.
pub static ON_THE_HARDWARE: Mutex<()> = Mutex::new(());

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// All the programs of the repository. A new one is found by itself.
pub fn programs_of_models() -> Vec<(PathBuf, Program)> {
    let operations = operations();
    let mut found = vec![];
    let mut open = vec![root()];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    open.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "program") {
                let text = std::fs::read_to_string(&path).unwrap();
                let program = Program::parse(&text, &operations);
                let program = program.unwrap_or_else(|m| panic!("{path:?}: {m:?}"));
                found.push((path, program));
            }
        }
    }
    assert!(!found.is_empty(), "no program in the repository");
    found
}
