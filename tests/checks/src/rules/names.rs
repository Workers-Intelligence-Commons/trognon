//! What Trognon gives to software has its name (ADR 0001), and nobody adds to it alone (ADR 0050).

use super::STOP;
use crate::{Outcome, project::{Project, words}};
use std::collections::BTreeSet;

pub const HEADER: &str = "api/include/trognon.h";
/// Where the tests hold what software relies on.
const HELD: &str = "tests/c/interface.c";

/// The code of a header without its comments.
pub fn code(header: &str) -> String {
    header.lines().map(|x| x.split("//").next().unwrap().to_owned() + "\n").collect()
}
/// Every macro, function, type and constant that a header gives.
pub fn given(header: &str) -> BTreeSet<String> {
    let code = code(header);
    let mut all = BTreeSet::new();
    let mut plain = String::new();
    let mut is_macro = false;
    for line in code.lines() {
        let starts = line.trim_start().starts_with('#');
        if let Some(name) = line.strip_prefix("#define ").and_then(|x| words(x).next()) {
            all.insert(name.to_owned());
        }
        if !starts && !is_macro {
            plain += line;
            plain += "\n";
        }
        is_macro = (starts || is_macro) && line.trim_end().ends_with('\\');
    }
    // A function is the name before the first bracket of each declaration, and of those that follow a comma.
    let mut depth = 0;
    let mut before = 0;
    for (k, c) in plain.char_indices() {
        match c {
            '(' | '{' | '[' => {
                if c == '(' && depth == 0 {
                    all.extend(words(&plain[before..k]).last().map(str::to_owned));
                }
                depth += 1;
            }
            ')' | '}' | ']' => depth -= 1,
            ';' => before = k,
            _ => (),
        }
    }
    for declaration in plain.split("typedef ").skip(1) {
        let mut inside = words(declaration);
        let kind = inside.next();
        all.extend(inside.next().map(str::to_owned));
        let end = match declaration.find('{') {
            Some(open) if !declaration[..open].contains(';') => {
                let close = open + declaration[open..].find('}').expect("a type has an end");
                if kind == Some("enum") {
                    all.extend(declaration[open + 1..close].split(',').filter_map(|x| words(x).next()).map(str::to_owned));
                }
                &declaration[close..]
            }
            _ => declaration,
        };
        all.extend(words(end.split(';').next().unwrap()).last().map(str::to_owned));
    }
    all
}

pub fn every_name_begins_with_trognon(project: &Project) -> Outcome {
    let Some(header) = project.text(HEADER) else { return Outcome::Fails(vec![format!("the header is not {HEADER}")]) };
    let names = given(&header);
    let mut faults: Vec<_> = names.iter().filter(|x| !x.starts_with("trognon_") && !x.starts_with("TROGNON_")).map(|x| format!("{x} does not begin with trognon_")).collect();
    // The name that Trognon had before.
    let old = ["wi", "ck"].concat();
    for file in &project.files {
        let Some(text) = project.text(file) else { continue };
        for (k, line) in text.lines().enumerate() {
            if words(line).any(|x| x.to_lowercase().split('_').any(|x| x == old)) {
                faults.push(format!("the old name is at {file}:{}", k + 1));
            }
        }
    }
    Outcome::of(faults)
}

pub fn nothing_joins_the_header_alone(project: &Project) -> Outcome {
    let (Some(header), Some(held)) = (project.text(HEADER), project.text(HELD)) else { return Outcome::Fails(vec![format!("{HEADER} or {HELD} is missing")]) };
    let held: BTreeSet<_> = words(&held).collect();
    let code = code(&header);
    let macros: BTreeSet<_> = code.lines().filter_map(|x| x.strip_prefix("#define ")).filter_map(|x| words(x).next()).collect();
    let new: Vec<_> = given(&header)
        .into_iter()
        // A macro such as trognon_add is only a way to call trognon_add_, which is held.
        .filter(|x| !held.contains(x.as_str()) && !(macros.contains(x.as_str()) && (x.starts_with("TROGNON_") || held.contains(format!("{x}_").as_str()))))
        .collect();
    if new.is_empty() {
        return Outcome::Holds;
    }
    Outcome::Fails(vec![format!(
        "The header has a new name: {}

{STOP}
A new way to calculate can join the header only if all of this is true:

  - it is maths;
  - it cannot be written with what is already there;
  - it has been published and known for long;
  - it has exactly one answer for every input;
  - a real model needs it.

When the user agrees, add the name to {HELD}.
See docs/adr/0050-three-ideas-are-enough-to-write-a-calculation.md",
        new.join(", ")
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_name_is_read() {
        let header = "#pragma once
#define trognon_a(x) (f(x), \\
    g(x))
#define TROGNON_B 1 // Not trognon_no.
typedef struct trognon_c trognon_c;
typedef enum trognon_d { TROGNON_E = 0, F } trognon_d;
typedef struct trognon_g { int (*call)(int); int size; } trognon_g;
trognon_c h(int count, void (*callback)(int)), trognon_i(void);
void trognon_j(trognon_c *);
";
        let wanted = ["trognon_a", "TROGNON_B", "trognon_c", "trognon_d", "TROGNON_E", "F", "trognon_g", "h", "trognon_i", "trognon_j"];
        assert_eq!(given(header), wanted.map(str::to_owned).into());
    }
}
