//! What the project tells an agent about a change that no program can judge. It stops nothing.

use crate::project::Project;

/// What decides whether a mistake is seen: the tests, what is right, the errors that are allowed, and what runs the checks.
fn judges(file: &str) -> bool {
    let is_error_of_hardware = file.starts_with("crates/runtime/src/hardware/") && file.ends_with("/errors.rs");
    ["tests/", "crates/checks/", "crates/reference/", "scripts/verify", "scripts/test"].iter().any(|x| file.starts_with(x)) || is_error_of_hardware
}
fn is_code_of_a_kernel(file: &str) -> bool {
    let parts: Vec<_> = file.split('/').collect();
    parts.len() > 3 && parts[0] == "kernels" && !file.ends_with("/description.lisp")
}

/// The files with lines that were removed or changed since the last commit, and how many. New lines alone do not count.
fn changed(project: &Project) -> Vec<(u64, String)> {
    let all = project.git(&["diff", "--numstat", "--no-renames", "HEAD"]).unwrap_or_default();
    let read = |x: &str| {
        let mut parts = x.splitn(3, '\t');
        let (_, removed, file) = (parts.next()?, parts.next()?, parts.next()?);
        // git writes "-" for a file that is not a text.
        let removed = removed.parse().unwrap_or(1);
        (removed > 0).then(|| (removed, file.to_owned()))
    };
    all.lines().filter_map(read).collect()
}

pub fn all(project: &Project) -> Vec<String> {
    let changed = changed(project);
    let mut all = vec![];
    let tests: String = changed.iter().filter(|x| judges(&x.1)).map(|(n, file)| format!("  {file}: {n} line{} removed or changed\n", if *n == 1 { "" } else { "s" })).collect();
    if !tests.is_empty() {
        all.push(format!(
            "These tests may have become weaker since the last commit:

{tests}
If you are an agent, stop here. Tell the user what these tests no longer
catch, and why. Then ask for their agreement before you continue.
See docs/adr/0045-an-agent-tells-its-user-before-it-weakens-a-test.md"
        ));
    }
    let kernels: String = changed.iter().filter(|x| is_code_of_a_kernel(&x.1)).map(|x| format!("  {}\n", x.1)).collect();
    if !kernels.is_empty() {
        all.push(format!(
            "The code of these kernels changed since the last commit:

{kernels}
The code of a kernel changes only to make this kernel faster or right.
If you are an agent and you changed it so that something else works, undo
it, and correct the description, the rest of Trognon or the check instead.
See docs/adr/0076-trognon-changes-the-code-of-a-kernel-only-where-its-author-leaves-a-place.md"
        ));
    }
    all
}
