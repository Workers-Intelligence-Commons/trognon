//! Compiles the code written for Vulkan.

use crate::{compare, folder_for};
use std::{fs, path::Path, process::Command};

const MISSING: &str = "glslang has to be installed to build the Vulkan backend";
const BASE: &str = "src/hardware/vulkan/base";
const KERNELS: &str = "../../kernels/vulkan";

pub fn compile_all() {
    let out = folder_for("vulkan");
    let said = Command::new("glslang").arg("--version").output().expect(MISSING).stdout;
    let said = String::from_utf8_lossy(&said);
    // Such as "Glslang Version: 11:16.7.0".
    compare("glslang", said.lines().find_map(|x| x.strip_prefix("Glslang Version: ")?.split(':').nth(1)).unwrap_or("unknown").trim());
    // With naturals of 64 bits or not, and for cards that can drop the numbers under 2^-126 or not.
    for (name, more) in [("base", &[][..]), ("large", &["-DLARGE"]), ("base_drops", &["-DDROPS_SMALL"]), ("large_drops", &["-DLARGE", "-DDROPS_SMALL"])] {
        let base = format!("{BASE}/base.comp");
        compile(Path::new(&base), &out.join(name).with_extension("spv"), more);
        // For what comes after a kernel.
        compile(Path::new(&base), &out.join(format!("{name}_joined.spv")), &[more, &["-DJOINED"]].concat());
    }
    // A kernel is a folder, and nothing else has to name it (ADR 0075).
    let mut all: Vec<_> = fs::read_dir(KERNELS).unwrap().map(|x| x.unwrap().path()).filter(|x| x.is_dir()).collect();
    all.sort();
    let list = all.iter().map(|folder| {
        let name = folder.file_name().unwrap().to_str().unwrap();
        let code = out.join(format!("kernel_{name}.spv"));
        compile(&folder.join("code.comp"), &code, &[]);
        let text = fs::read_to_string(folder.join("description.lisp")).unwrap_or_else(|x| panic!("{} needs description.lisp: {x}", folder.display()));
        // Its author says with this word where something can be joined.
        let joined = fs::read_to_string(folder.join("code.comp")).unwrap().contains("JOINED").then(|| {
            let code = out.join(format!("kernel_{name}_joined.spv"));
            compile(&folder.join("code.comp"), &code, &["-DJOINED"]);
            format!("Some(include_bytes!({code:?}))")
        });
        format!("({name:?}, {text:?}, include_bytes!({code:?}), {}),\n", joined.as_deref().unwrap_or("None"))
    });
    fs::write(out.join("kernels.rs"), format!("&[{}]", list.collect::<String>())).unwrap();
}

fn compile(from: &Path, to: &Path, more: &[&str]) {
    let done = Command::new("glslang")
        .args(["--quiet", "--target-env", "vulkan1.3", "--keep-uncalled"])
        .arg(format!("-I{BASE}"))
        .args(more)
        .arg("-o")
        .arg(to)
        .arg(from)
        .output()
        .expect(MISSING);
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success(), "{} does not compile:\n{said}", from.display());
}
