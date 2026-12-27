//! Prepares the files of a version:
//!
//!     scripts/release TAG FROM TO KEY
//!
//! FROM holds the folders `linux` and `windows`, with what was built there. The archives to give out go in TO, which is a
//! new folder. It prints the notes of the version, and fails when a file is missing or its signature is not that of the project.

use std::{env, fs, path::Path, process::ExitCode};
use trognon_packaging::{SYSTEMS, faults, pack, sign};

fn prepare(tag: &str, from: &Path, to: &Path, key: &Path) -> Result<String, String> {
    let version = env!("CARGO_PKG_VERSION");
    if tag != format!("v{version}") {
        return Err(format!("the tag is {tag}, and the version in Cargo.toml is {version}"));
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    fs::create_dir(to).map_err(|x| format!("{}: {x}", to.display()))?;
    for system in SYSTEMS {
        pack(system, version, root, from, to)?;
    }
    sign(to, key)?;
    let faults = faults(to, version, &root.join("crates/packaging/signers.txt"))?;
    if !faults.is_empty() {
        return Err(faults.join("\n"));
    }
    Ok(include_str!("notes.md").replace("VERSION", version))
}

fn main() -> ExitCode {
    let all: Vec<String> = env::args().skip(1).collect();
    let [tag, from, to, key] = &all[..] else {
        eprintln!("scripts/release TAG FROM TO KEY");
        return ExitCode::from(2);
    };
    match prepare(tag, from.as_ref(), to.as_ref(), key.as_ref()) {
        Ok(notes) => {
            println!("{notes}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
