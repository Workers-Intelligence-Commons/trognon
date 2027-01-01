//! Only the written passages lead from one state of a program to another (ADR 0074). Each state is a type, so the compiler refuses
//! the others. Each of them is tried here in a copy of the project, never in the project itself.

use super::built::copy;
use crate::{Outcome, project::Project};
use std::{fs, process::Command};

const STATES: &str = "crates/runtime/src/kernel_selection/life.rs";

/// A passage that must not exist, its code, and why the compiler refuses it.
const FORBIDDEN: &[(&str, &str, &str)] = &[
    ("Search runs", "fn forbidden(x: Search, found: Found) { let _ = x.run(found); }", NO_PASSAGE),
    ("Search measures", "fn forbidden(x: Search, on: &mut dyn Answers) { let _ = x.measure(on); }", NO_PASSAGE),
    ("Fusion measures what it did not ask for", "fn forbidden(x: Fusion, on: &mut dyn Answers) { let _ = x.measure(on); }", NO_PASSAGE),
    ("Fusion runs", "fn forbidden(x: Fusion, found: Found) { let _ = x.run(found); }", NO_PASSAGE),
    ("Measure goes on without an answer", "fn forbidden(x: Measure) { let _ = x.next(); }", NO_PASSAGE),
    ("Measure runs", "fn forbidden(x: Measure, found: Found) { let _ = x.run(found); }", NO_PASSAGE),
    ("Ready measures", "fn forbidden(x: Ready, on: &mut dyn Answers) { let _ = x.measure(on); }", NO_PASSAGE),
    ("Ready looks for kernels again", "fn forbidden(x: Ready, on: &mut dyn Answers) { let _ = x.with(&[], on); }", NO_PASSAGE),
    ("Running chooses again before its end", "fn forbidden(x: Running, from: Start<'static>) { let _ = x.fuse(from); }", NO_PASSAGE),
    ("Unusable chooses", "fn forbidden(x: Unusable, from: Start<'static>) { let _ = x.fuse(from); }", NO_PASSAGE),
    ("Unusable runs", "fn forbidden(x: Unusable, found: Found) { let _ = x.run(found); }", NO_PASSAGE),
    ("Ready runs twice at once", "fn forbidden(x: Ready, a: Found, b: Found) { let _ = (x.run(a), x.run(b)); }", LEFT),
    ("Fusion goes on twice", "fn forbidden(x: Fusion) { let _ = (x.next(), x.next()); }", LEFT),
    ("Ready runs without a plan", "fn forbidden(x: Ready) { let _ = x.run(); }", "error[E0061]"),
    ("a plan is made without the check", "fn forbidden(x: crate::kernel_selection::fastest_plan::planner::Planned) { let _ = crate::kernel_selection::fastest_plan::planner::Planned { ..x }; }", "error[E0451]"),
];
const NO_PASSAGE: &str = "error[E0599]";
/// The program left this state.
const LEFT: &str = "error[E0382]";

pub fn the_others_do_not_compile(project: &Project) -> Outcome {
    let to = project.root.join("target/passages");
    copy(project, &to);
    let right = project.text(STATES).unwrap_or_default();
    // The errors of the compiler, without its warnings.
    let errors = |more: &str| -> Vec<String> {
        fs::write(to.join(STATES), format!("{right}\n{more}\n")).unwrap();
        let done = Command::new("cargo").current_dir(&to).env("CARGO_TARGET_DIR", to.join("target")).args(["check", "--quiet", "-p", "trognon"]).output().expect("cargo has to be installed");
        String::from_utf8_lossy(&done.stderr).lines().filter(|x| x.starts_with("error") && !x.starts_with("error: could not compile")).map(str::to_owned).collect()
    };
    let without = errors("");
    if !without.is_empty() {
        return Outcome::Fails(vec![format!("the library does not build: {}", without.join("; "))]);
    }
    let mut faults = vec![];
    for (name, code, why) in FORBIDDEN {
        let found = errors(code);
        if found.is_empty() {
            faults.push(format!("this passage compiles: {name}"));
        } else if !found.iter().all(|x| x.starts_with(why)) {
            faults.push(format!("write this passage again in crates/checks/src/rules/passages.rs, because it is refused for another reason: {name}: {}", found.join("; ")));
        }
    }
    fs::write(to.join(STATES), &*right).unwrap();
    Outcome::of(faults)
}
