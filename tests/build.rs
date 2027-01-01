//! Compiles the part of the tests that is in C, because only C can use the macros of the header.

#[cfg(feature = "cuda")]
#[path = "../crates/runtime/build/nvrtc.rs"]
mod nvrtc;

use std::{env, fs, path::Path, process::Command};

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let run = |command: &mut Command| {
        let status = command.status().unwrap_or_else(|x| panic!("{command:?} does not start: {x}"));
        assert!(status.success(), "{command:?} failed");
    };
    // The compiler of Microsoft has its own names for everything, and is found only from its own command prompt.
    let is_microsoft = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let cc = env::var("CC").unwrap_or(if is_microsoft { "cl" } else { "cc" }.into());
    let library = Path::new(&out).join(if is_microsoft { "written.lib" } else { "libwritten.a" });
    let _ = std::fs::remove_file(&library);
    // The first one only compiles while the header keeps what it promised.
    let mut all: Vec<(String, String)> = ["interface", "written", "wrong", "deepseek_v41", "smollm2"].map(|x| (x.to_owned(), format!("c/{x}.c"))).into();
    let mut names: Vec<String> = fs::read_dir("programs").unwrap().filter_map(|x| Some(x.unwrap().file_name().to_str()?.strip_suffix(".c")?.to_owned())).collect();
    names.sort();
    all.extend(names.iter().map(|x| (format!("program_{x}"), format!("programs/{x}.c"))));
    // The model of the example, as it is.
    all.extend(["model", "blocks"].map(|x| (format!("qwen4_{x}"), format!("../examples/qwen4/{x}.c"))));
    println!("cargo:rerun-if-changed=../examples/qwen4");
    // One test for each program, with its name.
    fs::write(Path::new(&out).join("programs.rs"), format!("programs! {{ {} }}\n", names.iter().map(|x| format!("{x} program_{x}")).collect::<Vec<_>>().join(" "))).unwrap();
    let mut objects = vec![];
    for (name, file) in &all {
        let object = Path::new(&out).join(name).with_extension("o");
        let mut compile = Command::new(&cc);
        // They all have the same name, so that a file holds only what people write.
        compile.arg(format!("{}program={name}", if is_microsoft { "/D" } else { "-D" }));
        if is_microsoft {
            // It says of the variables that it makes by itself for the lists of the header that nobody uses them (C4189).
            compile.args(["/nologo", "/std:c11", "/W4", "/WX", "/wd4189", "/Z7", "/MD", "/I../include", "/c"]).arg(file).arg(format!("/Fo{}", object.display()));
        } else {
            compile.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-g", "-fPIC", "-I../include", "-c"]).arg(file).arg("-o").arg(&object);
        }
        run(&mut compile);
        objects.push(object);
    }
    if is_microsoft {
        run(Command::new("lib").arg("/nologo").arg(format!("/OUT:{}", library.display())).args(&objects));
    } else {
        run(Command::new("ar").arg("rcs").arg(&library).args(&objects));
    }
    // The kernels that serve only for the tests, whose code is compiled as their author would do it.
    println!("cargo:rerun-if-changed=kernels");
    #[cfg(feature = "vulkan")]
    kernels("vulkan", "code.comp", &|from, to, _, is_joined| {
        let more: &[&str] = if is_joined { &["-DJOINED"] } else { &[] };
        let status = Command::new("glslang").args(["--quiet", "--target-env", "vulkan1.3"]).args(more).arg("-o").arg(to.with_extension("spv")).arg(from).status();
        assert!(status.expect("glslang has to be installed").success(), "{} does not compile", from.display());
    });
    #[cfg(feature = "cuda")]
    {
        println!("cargo:rerun-if-changed=../crates/runtime/build/nvrtc.rs");
        println!("cargo:rerun-if-env-changed=TROGNON_NVRTC");
        kernels("cuda", "code.cu", &|from, to, text, is_joined| {
            let more: &[&std::ffi::CStr] = if is_joined { &[c"--define-macro=JOINED"] } else { &[] };
            fs::write(to.with_extension("ptx"), nvrtc::compile(from.to_str().unwrap(), text, more)).unwrap();
        });
    }
    println!("cargo:rerun-if-changed=programs");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=written");
    println!("cargo:rerun-if-changed=c");
    println!("cargo:rerun-if-changed=../include");
    println!("cargo:rerun-if-env-changed=CC");
}

/// Compiles the kernels of the tests for one kind of hardware, and the same code with one mistake each time. Each one is compiled
/// twice: to run alone, and to be joined with what comes next.
#[cfg(any(feature = "vulkan", feature = "cuda"))]
fn kernels(kind: &str, code: &str, compile: &dyn Fn(&Path, &Path, &str, bool)) {
    for folder in fs::read_dir(format!("kernels/{kind}")).unwrap() {
        let folder = folder.unwrap().path();
        let to = Path::new(&env::var("OUT_DIR").unwrap()).join("kernels").join(kind).join(folder.file_name().unwrap());
        fs::create_dir_all(&to).unwrap();
        for file in ["description.lisp", "mistakes.txt"] {
            fs::copy(folder.join(file), to.join(file)).unwrap();
        }
        let text = fs::read_to_string(folder.join(code)).unwrap();
        let compile = |name: &str, text: &str| {
            let from = to.join(name).with_extension(Path::new(code).extension().unwrap());
            fs::write(&from, text).unwrap();
            compile(&from, &from, text, false);
            compile(&from, &to.join(format!("{name}_joined")), text, true);
        };
        compile("code", &text);
        // The name that a kernel gives to it in its folder.
        for end in ["spv", "ptx"] {
            let _ = fs::rename(to.join("code_joined").with_extension(end), to.join("joined").with_extension(end));
        }
        // What the mistake is, the right words, and those that take their place. The hardware may be shared with a screen, so
        // a mistake reads and writes at most one number outside a table, where it harms nothing.
        for (k, line) in fs::read_to_string(folder.join("mistakes.txt")).unwrap().lines().enumerate() {
            let [_, right, wrong] = line.split(" | ").collect::<Vec<_>>()[..] else { panic!("{}: {line}", folder.display()) };
            assert_eq!(text.matches(right).count(), 1, "{}: {right}", folder.display());
            compile(&format!("mistake_{k}"), &text.replace(right, wrong));
        }
    }
}
