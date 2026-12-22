//! Compiles a program in C with the header, and runs it on the library as anyone would.

use std::{env, path::Path, process::Command};

fn find(folder: &Path, name: &str) -> Option<std::path::PathBuf> {
    folder
        .ancestors()
        .map(|f| f.join(name))
        .find(|f| f.exists())
}

#[test]
fn a_program_in_c_uses_the_library() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let name = format!(
        "{}trognon{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    );
    // Testing the library does not refresh the copy that others link to.
    let mut build = Command::new(env!("CARGO"));
    build.args(["build", "--quiet", "--package", "trognon"]);
    if !cfg!(debug_assertions) {
        build.arg("--release");
    }
    assert!(build.current_dir(here).status().unwrap().success());
    let library = find(&env::current_exe().unwrap(), &name).expect("the library");
    let folder = env::temp_dir().join(format!("trognon-c-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join("program");
    let compiled = Command::new("cc")
        .args([
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Wpedantic",
            "-Werror",
            "-I",
        ])
        .arg(here.join("../include"))
        .arg(here.join("tests/program.c"))
        .arg(&library)
        .arg(format!(
            "-Wl,-rpath,{}",
            library.parent().unwrap().display()
        ))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap();
    let ran = compiled.success().then(|| {
        let mut run = Command::new(&program);
        run.arg(here.join("tests"))
            .env("TROGNON_CACHE", folder.join("cache"))
            .output()
            .unwrap()
    });
    std::fs::remove_dir_all(&folder).unwrap();
    let ran = ran.expect("the program in C does not compile");
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
}
