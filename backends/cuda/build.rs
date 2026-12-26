//! Compiles the code written for CUDA, so that people who use Trognon need no compiler (ADR 0055).

mod compiler;

use compiler::compile;
use std::{env, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=base");
    println!("cargo::rerun-if-changed=kernels");
    println!("cargo::rerun-if-changed=compiler.rs");
    println!("cargo::rerun-if-env-changed=TROGNON_NVRTC");
    let out = env::var("OUT_DIR").unwrap();
    let text = fs::read_to_string("base/base.cu").unwrap();
    let base = compile("base.cu", &text, &[]);
    // Its own version is only in what it writes, such as "// Cuda compilation tools, release 13.5, V13.5.79".
    compare("nvrtc", base.lines().find_map(|x| x.strip_prefix("// Cuda compilation tools")?.rsplit_once(", V")).map_or("unknown", |x| x.1.trim()));
    fs::write(Path::new(&out).join("base.ptx"), base).unwrap();
    // The same with naturals of 64 bits.
    fs::write(Path::new(&out).join("large.ptx"), compile("base.cu", &text, &[c"--define-macro=LARGE"])).unwrap();
    // A kernel is a folder, and nothing else has to name it (ADR 0059).
    let mut all: Vec<_> = fs::read_dir("kernels").unwrap().map(|x| x.unwrap().path()).filter(|x| x.is_dir()).collect();
    all.sort();
    let list = all.iter().map(|folder| {
        let name = folder.file_name().unwrap().to_str().unwrap();
        let read = |file: &str| fs::read_to_string(folder.join(file)).unwrap_or_else(|x| panic!("{} needs {file}: {x}", folder.display()));
        format!("({name:?}, {:?}, {:?}.as_bytes()),\n", read("description.toml"), compile(&format!("{name}.cu"), &read("code.cu"), &[]))
    });
    fs::write(Path::new(&out).join("kernels.rs"), format!("&[{}]", list.collect::<String>())).unwrap();
}

/// Says when a tool is not the version of `requirements.toml`, because the compiled file can then be another one (ADR 0020).
fn compare(tool: &str, found: &str) {
    const FILE: &str = "../../requirements.toml";
    println!("cargo::rerun-if-changed={FILE}");
    let all = std::fs::read_to_string(FILE).unwrap();
    let wanted = all.lines().find_map(|x| x.strip_prefix(tool)?.strip_prefix(" = \"")?.strip_suffix('"')).unwrap_or_else(|| panic!("{FILE} does not say which {tool}"));
    if found != wanted {
        println!("cargo::warning={tool} is {found} here, and Trognon is made with {wanted}. The result can be different.");
    }
}
