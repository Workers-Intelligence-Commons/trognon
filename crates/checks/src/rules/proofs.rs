//! The proofs, and what they take for true (ADR 0063, ADR 0065).

use super::{STOP, built::wanted};
use crate::{Outcome, project::Project};
use std::process::Command;

/// What the proofs take for true without a proof: facts of maths, and functions that Verus does not look inside. The name
/// of a function that begins with `guessed_` says that the proof does not trust what it gives.
const ASSUMED: &[&str] = &[
    "crates/reference/src/bounds.rs largest_top",
    "crates/reference/src/bounds.rs guessed_halvings",
    "crates/reference/src/bounds.rs guessed_counts",
    "crates/reference/src/bounds.rs guessed_log",
    "crates/reference/src/exact.rs from_f64",
    "crates/reference/src/exact.rs to_f64",
    "crates/reference/src/exact.rs guessed_top",
    "crates/reference/src/maths.rs exp_is_positive",
    "crates/reference/src/maths.rs exp_grows",
    "crates/reference/src/maths.rs exp_doubles",
    "crates/reference/src/maths.rs log_undoes_exp",
    "crates/reference/src/maths.rs sin_doubles",
    "crates/reference/src/maths.rs cos_doubles",
    "crates/reference/src/maths.rs exp_is_near_its_sum",
    "crates/reference/src/maths.rs sin_is_near_its_sum",
    "crates/reference/src/maths.rs cos_is_near_its_sum",
    "crates/reference/src/natural.rs broken",
    "crates/reference/src/natural.rs guessed_minus",
    "crates/reference/src/natural.rs guessed_quotient",
    "crates/reference/src/natural.rs guessed_halved",
    "crates/reference/src/natural.rs guessed_bits",
    "crates/reference/src/program.rs guessed_bucket",
    "crates/reference/src/value.rs guessed_whole",
];
/// The words of Verus that take something for true.
const WORDS: &[&str] = &["assume", "admit", "axiom", "external_body", "external", "external_fn_specification", "external_type_specification", "assume_specification", "exec_allows_no_decreases_clause", "rlimit"];

/// Each thing that a file takes for true, with the name of the next function.
fn assumed(file: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().map(|x| x.split("//").next().unwrap()).collect();
    let mut all = vec![];
    for (k, line) in lines.iter().enumerate() {
        if crate::project::words(line).any(|x| WORDS.contains(&x)) {
            let name = lines[k..].iter().find_map(|x| crate::project::words(&x[x.find("fn ")? + 3..]).next()).unwrap_or("something");
            all.push(format!("{file} {name}"));
        }
    }
    all
}

pub fn nothing_more_is_assumed(project: &Project) -> Outcome {
    let found: Vec<_> = project.under(&["crates/reference/src/", "crates/user_program/", "crates/runtime/"]).filter(|x| x.ends_with(".rs")).flat_map(|x| assumed(x, &project.text(x).unwrap_or_default())).collect();
    let new: Vec<_> = found.iter().filter(|x| !ASSUMED.contains(&x.as_str())).map(|x| format!("  {x}\n")).collect();
    let gone: Vec<_> = ASSUMED.iter().filter(|x| !found.iter().any(|y| y == *x)).map(|x| format!("{x} is proved or gone, so take it off the list in crates/checks/src/rules/proofs.rs")).collect();
    if new.is_empty() {
        return Outcome::of(gone);
    }
    Outcome::Fails(vec![format!(
        "The proofs take something new for true:

{}
{STOP}
What is taken for true without a proof can hide a mistake in everything that
relies on it. Prove it instead. When the user agrees that it cannot be
proved, add it to the list in crates/checks/src/rules/proofs.rs.
See docs/adr/0065-the-reference-is-the-base-itself-calculated-on-the-processor.md",
        new.concat()
    )])
}

/// Why this version of Verus cannot run here, when it cannot.
pub fn verus(wanted: &str) -> Option<String> {
    let found = Command::new("verus").arg("--version").output().ok().map(|x| String::from_utf8_lossy(&x.stdout).into_owned()).unwrap_or_default();
    let found = found.lines().find_map(|x| x.trim().strip_prefix("Version: ")).unwrap_or("not there");
    (found != wanted).then(|| format!("Verus {wanted} is needed and it is {found}. Get it from https://github.com/verus-lang/verus/releases/tag/release/{wanted}"))
}

pub fn the_proofs_hold(project: &Project) -> Outcome {
    if let Some(why) = verus(&wanted(project, "verus")) {
        return Outcome::NotTested(why);
    }
    let done = Command::new("cargo")
        .current_dir(&project.root)
        .env("CARGO_TARGET_DIR", project.root.join("target/verus"))
        .args(["verus", "verify", "-p", "trognon-reference", "-p", "trognon", "--no-default-features"])
        .output()
        .expect("cargo has to be installed");
    if done.status.success() {
        return Outcome::Holds;
    }
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    Outcome::Fails(vec![said.lines().skip_while(|x| !x.starts_with("error")).take(20).collect::<Vec<_>>().join("\n")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_taken_for_true_is_seen() {
        let text = "proof fn a() { assume(false); }\n// assume nothing\n#[verifier::external_body]\npub fn b() {}\npub axiom fn c();\nfn assumed_name() {}\n";
        assert_eq!(assumed("x.rs", text), ["x.rs something", "x.rs b", "x.rs c"].map(|x| x.replace("something", "a")));
    }
}
