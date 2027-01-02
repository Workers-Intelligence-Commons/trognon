//! Compiles the code written for the hardware, so that people who use Trognon need no compiler (ADR 0055). It also gives a
//! short name to everything that is in the library, because two builds with the same version can be different.

#[cfg(feature = "cuda")]
mod cuda;
#[cfg(feature = "cuda")]
mod nvrtc;
#[cfg(feature = "vulkan")]
mod vulkan;

use std::{env, fs, path::Path, process::Command};

#[path = "../src/kernel_selection/fastest_plan/fingerprint.rs"]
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
    for path in ["../../include", "../../kernels", "../runtime", "../user_program", "../../Cargo.toml", "../../Cargo.lock"] {
        println!("cargo::rerun-if-changed={path}");
        read(Path::new(path), &mut all);
    }
    let version = Command::new(env::var("RUSTC").unwrap()).arg("--version").output().unwrap();
    all.push(version.stdout);
    println!("cargo::rustc-env=TROGNON_CONTENT={}", fingerprint::fingerprint(all.iter().map(Vec::as_slice)));
    #[cfg(feature = "cuda")]
    cuda::compile_all();
    #[cfg(feature = "vulkan")]
    vulkan::compile_all();
}

/// The folder for what is made for this kind of hardware.
#[cfg(any(feature = "cuda", feature = "vulkan"))]
fn folder_for(kind: &str) -> std::path::PathBuf {
    let folder = Path::new(&env::var("OUT_DIR").unwrap()).join(kind);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Says when a tool is not the version of `requirements.toml`, because the compiled file can then be another one (ADR 0020).
#[cfg(any(feature = "cuda", feature = "vulkan"))]
fn compare(tool: &str, found: &str) {
    const FILE: &str = "../../requirements.toml";
    println!("cargo::rerun-if-changed={FILE}");
    let all = fs::read_to_string(FILE).unwrap();
    let wanted = all.lines().find_map(|x| x.strip_prefix(tool)?.strip_prefix(" = \"")?.strip_suffix('"')).unwrap_or_else(|| panic!("{FILE} does not say which {tool}"));
    if found != wanted {
        println!("cargo::warning={tool} is {found} here, and Trognon is made with {wanted}. The result can be different.");
    }
}
