//! Compiles the code written for CUDA.

use crate::{compare, folder_for, nvrtc::compile};
use std::fs;

const BASE: &str = "src/hardware/cuda/base";
const KERNELS: &str = "../../kernels/cuda";

pub fn compile_all() {
    println!("cargo::rerun-if-env-changed=TROGNON_NVRTC");
    let out = folder_for("cuda");
    let text = fs::read_to_string(format!("{BASE}/base.cu")).unwrap();
    let base = compile("base.cu", &text, &[]);
    // Its own version is only in what it writes, such as "// Cuda compilation tools, release 13.5, V13.5.79".
    compare("nvrtc", base.lines().find_map(|x| x.strip_prefix("// Cuda compilation tools")?.rsplit_once(", V")).map_or("unknown", |x| x.1.trim()));
    fs::write(out.join("base.ptx"), base).unwrap();
    // The same with naturals of 64 bits.
    fs::write(out.join("large.ptx"), compile("base.cu", &text, &[c"--define-macro=LARGE"])).unwrap();
    // A kernel is a folder, and nothing else has to name it (ADR 0072).
    let mut all: Vec<_> = fs::read_dir(KERNELS).unwrap().map(|x| x.unwrap().path()).filter(|x| x.is_dir()).collect();
    all.sort();
    let list = all.iter().map(|folder| {
        let name = folder.file_name().unwrap().to_str().unwrap();
        let read = |file: &str| fs::read_to_string(folder.join(file)).unwrap_or_else(|x| panic!("{} needs {file}: {x}", folder.display()));
        let (file, code) = (format!("{name}.cu"), read("code.cu"));
        // Its author says with this word where something can be joined.
        let joined = code.contains("JOINED").then(|| format!("Some({:?}.as_bytes())", compile(&file, &code, &[c"--define-macro=JOINED"])));
        format!("({name:?}, {:?}, {:?}.as_bytes(), {}),\n", read("description.toml"), compile(&file, &code, &[]), joined.as_deref().unwrap_or("None"))
    });
    fs::write(out.join("kernels.rs"), format!("&[{}]", list.collect::<String>())).unwrap();
}
