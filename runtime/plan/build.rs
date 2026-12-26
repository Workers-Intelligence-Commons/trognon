//! Gives a short name to everything that is in the library, because two builds with the same version can be different.

use std::{env, fs, path::Path, process::Command};

#[path = "src/fingerprint.rs"]
mod fingerprint;

fn read(path: &Path, all: &mut Vec<Vec<u8>>) {
    if path.is_dir() {
        let mut inside: Vec<_> = fs::read_dir(path).unwrap().map(|x| x.unwrap().path()).collect();
        inside.sort();
        inside.iter().for_each(|x| read(x, all));
    } else if let Ok(bytes) = fs::read(path) {
        // A path is written in the same way on every system.
        all.push(path.to_string_lossy().replace('\\', "/").into_bytes());
        all.push(bytes);
    }
}

fn main() {
    let mut all = vec![];
    for path in ["../../api", "../../backends", "../../runtime", "../../Cargo.toml", "../../Cargo.lock"] {
        println!("cargo::rerun-if-changed={path}");
        read(Path::new(path), &mut all);
    }
    let version = Command::new(env::var("RUSTC").unwrap()).arg("--version").output().unwrap();
    all.push(version.stdout);
    println!("cargo::rustc-env=TROGNON_CONTENT={}", fingerprint::fingerprint(all.iter().map(Vec::as_slice)));
}
