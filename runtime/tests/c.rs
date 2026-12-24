//! Compiles programs in C with the header, and runs them on the library as anyone would.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::OnceLock,
};

fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The library, built once for all the tests.
fn library() -> &'static Path {
    static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
    LIBRARY.get_or_init(|| {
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
        assert!(build.current_dir(here()).status().unwrap().success());
        let test = env::current_exe().unwrap();
        let mut folders = test.ancestors().map(|f| f.join(&name));
        folders.find(|f| f.exists()).expect("the library")
    })
}

/// Compiles a program and runs it, with a folder of its own for what Trognon learns.
fn run(name: &str, source: &Path) -> Output {
    let folder = env::temp_dir().join(format!("trognon-{name}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let program = folder.join("program");
    let library = library();
    let compiled = Command::new("cc")
        .args(["-std=c99", "-Wall", "-Wextra", "-Wpedantic", "-Werror"])
        .arg("-I")
        .arg(here().join("../include"))
        .arg(source)
        .arg(library)
        .arg("-lm")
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
        run.arg(here().join("tests"))
            .env("TROGNON_CACHE", folder.join("cache"))
            .output()
            .unwrap()
    });
    fs::remove_dir_all(&folder).unwrap();
    let ran = ran.expect("the program in C does not compile");
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{said}");
    ran
}

#[test]
fn a_program_in_c_uses_the_library() {
    run("c", &here().join("tests/program.c"));
}

/// The examples in the comments of the header, without the stars that start their lines.
fn examples() -> Vec<String> {
    let header = fs::read_to_string(here().join("../include/trognon.h")).unwrap();
    let blocks = header.split("@code{.c}").skip(1);
    let blocks = blocks.map(|b| b.split("@endcode").next().unwrap());
    let line = |line: &str| {
        let line = line.trim_start().trim_start_matches('*');
        line.strip_prefix(' ').unwrap_or(line).to_string() + "\n"
    };
    blocks.map(|b| b.lines().map(line).collect()).collect()
}

/// What someone copies from the documentation works.
#[test]
fn the_examples_of_the_header_run() {
    let file = env::temp_dir().join(format!("trognon-example-{}.c", std::process::id()));
    let (whole, parts): (Vec<_>, Vec<_>) =
        examples().into_iter().partition(|e| e.contains("int main"));
    assert!(whole.len() == 1 && parts.len() >= 5);
    fs::write(&file, &whole[0]).unwrap();
    let ran = run("example", &file);
    let said = String::from_utf8(ran.stdout).unwrap();
    let numbers: Vec<f64> = said
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    // Each row is its first number less its last one, which is -2.
    let right = (-2.0f64).exp();
    assert!(numbers.len() == 2, "{said}");
    assert!(numbers.iter().all(|n| (n - right).abs() < 1e-3), "{said}");

    // The others are written in the middle of a program that already has a value `x`.
    let mut all = "#include \"trognon.h\"\n#include <stdio.h>\nint main(void) {\n".to_string();
    for part in &parts {
        all += &format!(
            "{{
    trognon_program *program = trognon_begin_program();
    trognon_numbers x = trognon_give(TROGNON_HALF, 64, 4);
    trognon_want(x.value);
    {{\n{part}\n}}
    const trognon_error *error = trognon_end_program(program);
    if (error) return fprintf(stderr, \"%s\\n\", error->message), 1;
    trognon_free(program);
}}\n"
        );
    }
    // An example can name a result that it does not use.
    let all = format!("#pragma GCC diagnostic ignored \"-Wunused-variable\"\n{all}}}\n");
    fs::write(&file, all).unwrap();
    run("parts", &file);
    fs::remove_file(&file).unwrap();
}
