//! Compiles the code written for Vulkan, so that people who use Trognon need no compiler (ADR 0055).

use std::{env, fs, path::Path, process::Command};

const MISSING: &str = "glslang has to be installed to build the Vulkan backend";

fn main() {
    println!("cargo::rerun-if-changed=base");
    println!("cargo::rerun-if-changed=kernels");
    let out = env::var("OUT_DIR").unwrap();
    let said = Command::new("glslang").arg("--version").output().expect(MISSING).stdout;
    let said = String::from_utf8_lossy(&said);
    // Such as "Glslang Version: 11:16.7.0".
    compare("glslang", said.lines().find_map(|x| x.strip_prefix("Glslang Version: ")?.split(':').nth(1)).unwrap_or("unknown").trim());
    // With naturals of 64 bits or not, and for cards that can drop the numbers under 2^-126 or not.
    for (name, more) in [("base", &[][..]), ("large", &["-DLARGE"]), ("base_drops", &["-DDROPS_SMALL"]), ("large_drops", &["-DLARGE", "-DDROPS_SMALL"])] {
        compile(Path::new("base/base.comp"), &Path::new(&out).join(name).with_extension("spv"), more);
    }
    // A kernel is a folder, and nothing else has to name it (ADR 0059).
    let mut all: Vec<_> = fs::read_dir("kernels").unwrap().map(|x| x.unwrap().path()).filter(|x| x.is_dir()).collect();
    all.sort();
    let list = all.iter().map(|folder| {
        let name = folder.file_name().unwrap().to_str().unwrap();
        let code = Path::new(&out).join(format!("kernel_{name}.spv"));
        compile(&folder.join("code.comp"), &code, &[]);
        let text = fs::read_to_string(folder.join("description.toml")).unwrap_or_else(|x| panic!("{} needs description.toml: {x}", folder.display()));
        format!("({name:?}, {text:?}, include_bytes!({code:?})),\n")
    });
    fs::write(Path::new(&out).join("kernels.rs"), format!("&[{}]", list.collect::<String>())).unwrap();
}

fn compile(from: &Path, to: &Path, more: &[&str]) {
    let done = Command::new("glslang")
        .args(["--quiet", "--target-env", "vulkan1.3", "--keep-uncalled", "-Ibase"])
        .args(more)
        .arg("-o")
        .arg(to)
        .arg(from)
        .output()
        .expect(MISSING);
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success(), "{} does not compile:\n{said}", from.display());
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
