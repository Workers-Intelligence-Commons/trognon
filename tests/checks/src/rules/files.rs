//! What each file can hold, and what it can know of the others.

use crate::{Outcome, project::{Project, words}};

const TROGNON: &[&str] = &["api/", "runtime/", "reference/", "backends/"];

/// The folder of the kernels, or that of the basic operations, in a backend. A kernel that serves only the tests has its own
/// folder in `tests/kernels/<kind of hardware>`.
fn is_written_for_hardware(file: &str) -> bool {
    match file.split('/').collect::<Vec<_>>()[..] {
        ["backends", _, "base" | "kernels", _, ..] => true,
        ["tests", "kernels", _, _, _] => true,
        _ => false,
    }
}

/// Everything that is not the code of a kernel is in Rust (ADR 0067).
pub fn each_language_is_in_its_place(project: &Project) -> Outcome {
    let is_in = |file: &str, all: &[&str]| all.iter().any(|x| file.starts_with(x));
    let faults = project.files.iter().filter_map(|file| {
        let name = file.rsplit('/').next().unwrap();
        let right = match name.rsplit_once('.') {
            _ if is_written_for_hardware(file) || file.starts_with("scripts/") => true,
            Some(("", "gitignore" | "gitkeep")) => true,
            Some((_, "md" | "toml" | "lock" | "txt" | "given" | "wanted" | "safetensors")) => true,
            Some((_, "rs")) => is_in(file, TROGNON) || is_in(file, &["tests/", "release/"]),
            // What GitHub does with the project.
            Some((_, "yml")) => is_in(file, &[".github/workflows/"]),
            Some((_, "c")) => is_in(file, &["tests/", "examples/"]),
            Some((_, "h")) => file == super::names::HEADER || is_in(file, &["tests/", "examples/"]),
            // The official code of a model, and what it gives.
            Some((_, "py" | "names")) => is_in(file, &["tests/tests/models/"]),
            _ => name == "LICENSE",
        };
        (!right).then(|| format!("{file}: this language, or this kind of file, has no place there"))
    });
    Outcome::of(faults.collect())
}

/// Nothing outside the folder of a kernel can name it (ADR 0059).
pub fn no_kernel_is_named_outside_its_folder(project: &Project) -> Outcome {
    let mut faults = vec![];
    for (name, folder) in project.kernels() {
        let mut inside: Vec<_> = project.files.iter().filter(|x| x.starts_with(&folder)).map(|x| &x[folder.len()..]).collect();
        inside.retain(|x| *x != "description.toml");
        if project.text(&format!("{folder}description.toml")).is_none() || inside.is_empty() {
            faults.push(format!("{folder} has to hold its code and description.toml"));
        }
        let mut places = vec![];
        for file in &project.files {
            // A kernel of another kind of hardware can have the same name, and the records can speak of anything.
            let is_its_own = file.split('/').nth(2) == Some("kernels") && file.split('/').nth(3) == Some(&name);
            if is_its_own || file.starts_with("docs/") || file.starts_with("examples/") {
                continue;
            }
            let Some(text) = project.text(file) else { continue };
            places.extend(text.lines().enumerate().filter(|x| words(x.1).any(|x| x == name)).map(|x| format!("  {file}:{}\n", x.0 + 1)));
        }
        if !places.is_empty() {
            faults.push(format!(
                "The name of the kernel \"{name}\" is outside its folder:

{}
The rest of Trognon knows a kernel only by its description. If you are an
agent, do not add an exception for this kernel: correct the description or
the part that reads it.
See docs/adr/0059-a-kernel-is-a-folder-with-its-code-and-its-description.md",
                places.concat()
            ));
        }
    }
    Outcome::of(faults)
}

/// Only the code that compiles a kernel, and the code that puts its pieces together, can open what is not its
/// description (ADR 0061).
pub fn only_two_places_open_the_code_of_a_kernel(project: &Project) -> Outcome {
    let can_open = |file: &str| {
        let parts: Vec<_> = file.split('/').collect();
        parts[0] == "backends" && (parts[2..] == ["build.rs"] || parts[2..] == ["src", "join.rs"])
    };
    let mut faults = vec![];
    for file in project.under(TROGNON).filter(|x| x.ends_with(".rs") && !can_open(x) && !is_written_for_hardware(x)) {
        for (k, line) in project.text(file).unwrap_or_default().lines().enumerate() {
            // The parts between quotes. The files of the basic operations are not those of a kernel.
            let is_wrong = line.split("//").next().unwrap().split('"').skip(1).step_by(2).any(|x| {
                x.contains("kernels/") && !x.ends_with("description.toml") || x.starts_with("code.") || [".spv", ".ptx", ".cu", ".comp", ".glsl"].iter().any(|end| x.ends_with(end)) && !x.starts_with("/base") && !x.starts_with("/large")
            });
            if is_wrong {
                faults.push(format!("{file}:{} opens code written for the hardware, and only build.rs and join.rs of a backend can", k + 1));
            }
        }
    }
    Outcome::of(faults)
}

/// The reference says what is right, so it cannot use what it judges (ADR 0065).
pub fn the_reference_uses_only_the_program(project: &Project) -> Outcome {
    let text = project.text("reference/Cargo.toml").unwrap_or_default();
    let mut is_inside = false;
    let mut faults = vec![];
    for line in text.lines() {
        if line.starts_with('[') {
            is_inside = line.contains("dependencies");
        } else if let Some(name) = line.split(['=', '.', ' ']).next().filter(|x| is_inside && !x.is_empty() && !x.starts_with('#'))
            && !["vstd", "trognon-program"].contains(&name)
        {
            faults.push(format!("reference/Cargo.toml uses {name}, and only runtime/program can be used there"));
        }
    }
    Outcome::of(faults)
}

/// How far a number of the hardware can be from the right one comes from the reference (ADR 0056).
pub fn no_test_has_a_limit_of_its_own(project: &Project) -> Outcome {
    let mut faults = vec![];
    for file in project.under(&["tests/tests/", "tests/src/", "tests/programs/"]).filter(|x| x.ends_with(".rs") || x.ends_with(".c")) {
        for (k, line) in project.text(file).unwrap_or_default().lines().enumerate() {
            let code = line.split("//").next().unwrap();
            if code.contains("EPSILON") || ["abs() <", "abs() >", "fabs("].iter().any(|x| code.contains(x)) {
                faults.push(format!("{file}:{} decides how large an error can be, and only the reference can", k + 1));
            }
        }
    }
    Outcome::of(faults)
}
