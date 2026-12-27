//! Runs the checks of `scripts/verify` and `scripts/test`, and says for each record whether it holds (ADR 0070).

mod list;
mod project;
mod rules;
mod tests;

use list::{How, LIST, Script};
use project::Project;
use std::{collections::BTreeMap, process::ExitCode, thread};
use tests::Tests;

/// What a check found.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Holds,
    /// Each line is one fault.
    Fails(Vec<String>),
    /// It could not run here, so it has not passed.
    NotTested(String),
    /// It waits for a part of Trognon that nobody has written yet.
    NotWritten(String),
}

impl Outcome {
    pub fn of(faults: Vec<String>) -> Outcome {
        if faults.is_empty() { Outcome::Holds } else { Outcome::Fails(faults) }
    }
}

/// A check that waits for a part has to fail until this part is there. When it passes, nothing has to wait any more.
fn waiting(found: Outcome) -> Outcome {
    match found {
        Outcome::Holds => Outcome::Fails(vec!["it passes now, so take it off the checks that wait in crates/checks/src/list.rs".into()]),
        Outcome::Fails(faults) => Outcome::NotWritten(faults[0].lines().next().unwrap_or_default().into()),
        other => other,
    }
}

fn main() -> ExitCode {
    let script = match std::env::args().nth(1).as_deref() {
        Some("verify") => Script::Verify,
        Some("test") => Script::Test,
        _ => {
            eprintln!("Run scripts/verify or scripts/test.");
            return ExitCode::from(2);
        }
    };
    let project = Project::here();
    let mine: Vec<_> = LIST.iter().filter(|x| x.script == script).collect();
    // The rules and the tests run at the same time. The tests of a GPU wait for each other.
    let (tests, rules) = thread::scope(|scope| {
        let project = &project;
        let rules: Vec<_> = mine.iter().map(|x| if let How::Rule(rule) = x.how { Some(scope.spawn(move || rule(project))) } else { None }).collect();
        (Tests::run(project, script), rules.into_iter().map(|x| x.map(|x| x.join().unwrap())).collect::<Vec<_>>())
    });
    let mut lines: Vec<(&str, &str, Outcome)> = vec![];
    for (check, rule) in mine.into_iter().zip(rules) {
        let found = match check.how {
            How::Rule(_) => rule.unwrap(),
            How::Tests(names) => tests.outcome(names),
            How::Waits(names) => waiting(tests.outcome(names)),
        };
        lines.push((check.record, check.holds, found));
    }
    // A test that no record names still has to pass.
    lines.push(("    ", "every other test passes", tests.others()));

    println!();
    let mut count = BTreeMap::new();
    for (record, holds, found) in &lines {
        let (name, more) = match found {
            Outcome::Holds => ("OK", vec![]),
            Outcome::Fails(faults) => ("FAILED", faults.clone()),
            Outcome::NotTested(why) => ("NOT TESTED", vec![why.clone()]),
            Outcome::NotWritten(what) => ("NOT WRITTEN", vec![what.clone()]),
        };
        *count.entry(name).or_insert(0) += 1;
        println!("{record}  {name:<11}  {holds}");
        more.iter().flat_map(|x| x.lines()).for_each(|x| println!("                     {x}"));
    }
    for reminder in rules::reminders::all(&project) {
        println!("\n{reminder}");
    }
    let of = |name| count.get(name).copied().unwrap_or(0);
    println!("\n{} hold, {} failed, {} not tested here, {} wait for a part of Trognon.", of("OK"), of("FAILED"), of("NOT TESTED"), of("NOT WRITTEN"));
    if of("FAILED") > 0 {
        println!("A change is not accepted before every check passes (ADR 0070).");
        ExitCode::from(1)
    } else if of("NOT TESTED") > 0 {
        println!("What did not run here has not passed. Run this script on a machine that has what is missing (ADR 0070).");
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    }
}
