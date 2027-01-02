//! A mistake in the reference has to be seen, by the proof where there is one and by the tests elsewhere (ADR 0065).
//! Each mistake here is made in a copy of the reference, never in the reference itself.

use super::{built::wanted, proofs::verus};
use crate::{Outcome, project::Project};
use std::{fs, path::Path, process::Command, thread};

/// A file of the reference, what it says, and what a mistake would say.
type Mistake = (&'static str, &'static str, &'static str);

/// Verus judges each function alone, so one proof judges all of these. There is at most one in each function.
const PROVED: &[Mistake] = &[
    ("natural", "let high = (x / 0x1_0000_0000) as u32;", "let high = 0u32;"),
    ("natural", "let all: u64 = self.at(i) as u64 + other.at(i) as u64 + carry;", "let all: u64 = self.at(i) as u64 + other.at(i) as u64;"),
    ("natural", "let all: u64 = x as u64 * by as u64 + carry;", "let all: u64 = x as u64 * by as u64;"),
    ("natural", "if self.at(i) != other.at(i) { return false; }", "if self.at(i) > other.at(i) { return false; }"),
    ("natural", "let digit: u32 = 1u32 << near;", "let digit: u32 = 1u32;"),
    ("natural", "if d.plus(other).is_same(self) {", "if true {"),
    ("exact", "Exact { is_negative: !self.is_negative, m: self.m.copy(), e: self.e }", "Exact { is_negative: self.is_negative, m: self.m.copy(), e: self.e }"),
    ("exact", "let e = self.e + k;", "let e = self.e;"),
    ("exact", "Some(m) => Exact { is_negative: other.is_negative, m, e },", "Some(m) => Exact { is_negative: self.is_negative, m, e },"),
    ("exact", "Exact { is_negative: self.is_negative != other.is_negative, m: self.m.times(&other.m), e }", "Exact { is_negative: self.is_negative, m: self.m.times(&other.m), e }"),
    ("exact", "if self.is_smaller(other) { return !other.is_negative; }", "if self.is_smaller(other) { return true; }"),
    ("exact", "if other.m.is_zero() { return false; }", "if other.m.is_zero() { return true; }"),
    ("exact", "if self.is_negative { (unit.opposite(), zero) } else { (zero, unit) }", "(zero, unit)"),
    ("exact", "if m.minus(&under).is_none() || high.times(power).minus(m).is_none() { broken(); }", ""),
    ("exact", "if top.minus(&under).is_none() || high.times(&by.m).minus(&top).is_none() { broken(); }", ""),
    ("exact", "if self.is_negative && !is_exact {", "if self.is_negative && is_exact {"),
    ("bounds", "if a.is_less(&b) { a } else { b }", "if a.is_less(&b) { b } else { b }"),
    ("bounds", "if a.is_less(&b) { b } else { a }", "if a.is_less(&b) { a } else { a }"),
    ("bounds", "high: self.high.around(bits).1 }", "high: self.high.around(bits).0 }"),
    ("bounds", "let (c, d) = (self.high.no_closer(least).1, other.high.no_closer(least).1);", "let (c, d) = (self.high.no_closer(least).0, other.high.no_closer(least).0);"),
    ("bounds", "let high = largest(largest(a.1, b.1), largest(c.1, d.1));", "let high = largest(a.1, b.1);"),
    ("bounds", "let signed = if i % 4 >= 2 { one.opposite() } else { one.copy() };", "let signed = one.copy();"),
    ("bounds", "let y = x.moved(-(k as i64));", "let y = x.copy();"),
    ("bounds", "if !x.is_less(&under.high) && !over.low.is_less(x) {", "if !x.is_less(&under.high) {"),
    ("value", "if is_positive { Around::Infinity } else { Around::MinusInfinity }", "Around::Infinity"),
    ("value", "Around::whole(if x { 1 } else { 0 })", "Around::whole(if x { 0 } else { 1 })"),
    ("value", "if x == 0 { Around::Zero(false) } else", "if x == 0 { Around::Zero(true) } else"),
    ("value", "Around::Zero(minus) => Around::Zero(!*minus),", "Around::Zero(minus) => Around::Zero(*minus),"),
    ("value", "(Some(a), Some(b)) => Some(a != b)", "(Some(a), Some(b)) => Some(a && b)"),
    ("value", "(One::Exp, Around::MinusInfinity) => Around::whole(0),", "(One::Exp, Around::MinusInfinity) => Around::whole(1),"),
    ("value", "return Around::Zero(*p && *q);", "return Around::Zero(*p || *q);"),
    ("value", "(Some(true), _) => Some(Around::Nan),", "(Some(true), _) => Some(Around::whole(0)),"),
    ("value", "(None, None) => Some(Around::Nan),", "(None, None) => Some(Around::whole(1)),"),
    ("value", "(Around::MinusInfinity, Around::MinusInfinity) => false,", "(Around::MinusInfinity, Around::MinusInfinity) => true,"),
    ("program", "if self.all[k].0 == index { return Some(self.all[k].1); }", "return Some(self.all[k].1);"),
    ("program", "if self.all.len() != other.all.len() { return false; }", "if self.all.len() > other.all.len() { return false; }"),
    ("program", "if one.id == id && one.env.is_same(env) {", "if one.id == id {"),
    ("program", "let to = if is_zero { *no } else { *yes };", "let to = if is_zero { *yes } else { *no };"),
    ("program", "if at[k] >= n { return Err(Stop::Outside(id)); }", "if at[k] > n { return Err(Stop::Outside(id)); }"),
    ("program", "let (to, f) = self.target(env, places, rows - 1, depth)?;", "let (to, f) = self.target(env, places, 0, depth)?;"),
    ("program", "if at[k] >= sizes[k] {", "if at[k] > sizes[k] {"),
];

/// What no proof covers: the largest error allowed, and what goes in and out of the proved part. The copy makes one of
/// these at a time, as its environment says, so it is built once.
const TESTED: &[Mistake] = &[
    ("limit", "One::Exp => result * error.exp_m1(),", "One::Exp => 0.0,"),
    ("limit", "One::Sin | One::Cos => error.min(2.0),", "One::Sin | One::Cos => 0.0,"),
    ("limit", "Two::Add | Two::Subtract => ex + ey,", "Two::Add | Two::Subtract => ex,"),
    ("limit", "Two::Multiply => product(x.abs(), ey) + product(y.abs(), ex) + product(ex, ey),", "Two::Multiply => product(x.abs(), ey),"),
    ("limit", "Two::Divide if ey < y.abs() => (product(x.abs(), ey) / y.abs() + ex) / (y.abs() - ey),", "Two::Divide if ey < y.abs() => ex / y.abs(),"),
    ("limit", "error.relative * result.abs() + error.absolute", "1000.0 * error.relative * result.abs() + error.absolute"),
    ("limit", "error == 0.0 || x.abs() > error", "true"),
    ("limit", "ex + ey == 0.0 || (x - y).abs() > ex + ey || !x.is_finite() || !y.is_finite()", "true"),
    ("limit", "(n as f64 * error.relative.ln_1p()).exp_m1()", "error.relative"),
    ("limit", "(above + error > largest, under + error > largest)", "(false, false)"),
    ("limit", "result + error > largest", "false"),
    ("limit", "(x + error).floor() - (x - error).floor()", "0.0"),
    ("run", "!found.is_less(&around.low) && !around.high.is_less(&found)", "true"),
    ("run", "Around::Nan => found.is_nan(),", "Around::Nan => true,"),
    ("run", "Around::Real(_) => false,", "Around::Real(_) => true,"),
    ("run", "Around::Infinity => found == f64::INFINITY,", "Around::Infinity => found.is_infinite(),"),
    ("run", "literal(around(self.runs as f64))", "literal(around(0.0))"),
    ("run", "x <= *most as f64", "true"),
    ("run", "0.0 => Around::Zero(x.is_sign_negative()),", "0.0 => Around::Zero(false),"),
    ("run", "kept.sizes.clone()", "kept.sizes.iter().map(|_| 1).collect()"),
    ("run", "table.sizes.clone()", "table.sizes.iter().map(|_| 1).collect()"),
    ("run", "start_of(p, id).map(|x| x.at())", "None"),
    ("limit", "self.passed(c, places, id, start)", "Ok(Allowed::only(ANYTHING))"),
    ("exact", "x < 0.0", "false"),
    ("exact", "if self.is_negative { -x } else { x }", "x"),
];

const ASKED: &str = "TROGNON_MISTAKE";

/// A copy of what the proof and the tests of the reference need, with these texts in place of those of the project. Says whether
/// every mistake was already seen in the same copy.
fn copy(project: &Project, to: &Path, changed: &[(String, String)]) -> bool {
    let mut is_same = to.join(SEEN).exists();
    for file in project.under(&["crates/reference/", "crates/user_program/", "Cargo.lock", "requirements.toml", "crates/checks/src/rules/mistakes.rs"]) {
        let new = changed.iter().find(|x| x.0 == file).map_or_else(|| fs::read(project.root.join(file)).unwrap(), |x| x.1.clone().into_bytes());
        let place = to.join(file);
        // What stays the same is not built again.
        if fs::read(&place).is_ok_and(|old| old == new) {
            continue;
        }
        is_same = false;
        let _ = fs::remove_file(to.join(SEEN));
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, new).unwrap();
    }
    let whole = project.text("Cargo.toml").unwrap();
    let (before, after) = whole.split_once("members = [").expect("the project has members");
    let new = format!("{before}members = [\"crates/reference\", \"crates/user_program\"]{}", after.split_once(']').unwrap().1);
    if fs::read(to.join("Cargo.toml")).ok().as_deref() != Some(new.as_bytes()) {
        is_same = false;
        let _ = fs::remove_file(to.join(SEEN));
        fs::write(to.join("Cargo.toml"), new).unwrap();
    }
    is_same
}

/// The files of the reference once `with` has put each mistake in its place, and the lines where they are.
fn changed(project: &Project, all: &[Mistake], with: impl Fn(usize, &Mistake) -> String) -> Result<Vec<(String, String)>, Vec<String>> {
    let mut files: Vec<(String, String)> = vec![];
    let mut faults = vec![];
    for (k, mistake) in all.iter().enumerate() {
        let name = format!("crates/reference/src/{}.rs", mistake.0);
        let text = match files.iter_mut().find(|x| x.0 == name) {
            Some(x) => &mut x.1,
            None => {
                files.push((name.clone(), project.text(&name).unwrap_or_default()));
                &mut files.last_mut().unwrap().1
            }
        };
        if text.matches(mistake.1).count() == 1 {
            *text = text.replace(mistake.1, &with(k, mistake));
        } else {
            faults.push(format!("{name} does not say this exactly once any more, so write this mistake again in crates/checks/src/rules/mistakes.rs: {}", mistake.1));
        }
    }
    if faults.is_empty() { Ok(files) } else { Err(faults) }
}

/// Follows a mistake in the copy, because the same text can be right in another function.
fn mark(k: usize) -> String {
    format!(" /* mistake {k} */")
}

/// Written beside a copy whose mistakes were all seen. It leaves when something changes in the copy.
const SEEN: &str = "every-mistake-is-seen";
fn remembered(to: &Path, found: Outcome) -> Outcome {
    if found == Outcome::Holds {
        fs::write(to.join(SEEN), "").unwrap();
    }
    found
}

/// The function around a byte of a file.
fn function(text: &str, at: usize) -> usize {
    let starts = |x: &str| x.trim_start().trim_start_matches("pub ").trim_start_matches("open ").trim_start_matches("proof ").trim_start_matches("spec ").starts_with("fn ");
    let mut from = 0;
    let mut last = 0;
    for line in text.split_inclusive('\n') {
        if from > at {
            break;
        }
        if starts(line) {
            last = from;
        }
        from += line.len();
    }
    last
}

pub fn the_proof_sees_each_mistake(project: &Project) -> Outcome {
    if let Some(why) = verus(&wanted(project, "verus")) {
        return Outcome::NotTested(why);
    }
    let files = match changed(project, PROVED, |k, x| format!("{}{}", x.2, mark(k))) {
        Ok(files) => files,
        Err(faults) => return Outcome::Fails(faults),
    };
    let to = project.root.join("target/mistakes/proved");
    if copy(project, &to, &files) {
        return Outcome::Holds;
    }
    let done = Command::new("cargo").current_dir(&to).env("CARGO_TARGET_DIR", to.join("target")).args(["verus", "verify", "-p", "trognon-reference"]).output().expect("cargo has to be installed");
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    if !String::from_utf8_lossy(&done.stdout).contains("verification results::") && !said.contains("verification results::") {
        return Outcome::Fails(vec![format!("the reference with its mistakes does not build\n{}", said.lines().skip_while(|x| !x.starts_with("error")).take(20).collect::<Vec<_>>().join("\n"))]);
    }
    // The first place that follows each error.
    let mut seen: Vec<(String, usize)> = vec![];
    let mut is_error = false;
    for line in said.lines() {
        is_error |= line.starts_with("error");
        if let Some(place) = line.trim_start().strip_prefix("--> ").filter(|_| is_error) {
            is_error = false;
            let mut parts = place.split(':');
            let (Some(file), Some(row)) = (parts.next(), parts.next().and_then(|x| x.parse::<usize>().ok())) else { continue };
            let Some((name, text)) = files.iter().find(|x| file.replace('\\', "/").ends_with(&x.0)) else { continue };
            let at = text.split_inclusive('\n').take(row - 1).map(str::len).sum();
            seen.push((name.clone(), function(text, at)));
        }
    }
    let is_missed = |k: usize| {
        let (name, text, at) = files.iter().find_map(|(name, text)| Some((name, text, text.find(&mark(k))?))).unwrap();
        !seen.contains(&(name.clone(), function(text, at)))
    };
    let missed = PROVED.iter().enumerate().filter(|x| is_missed(x.0));
    remembered(&to, Outcome::of(missed.map(|(_, x)| format!("the proof accepts this mistake in {}.rs, in place of {}: {}", x.0, x.1, x.2)).collect()))
}

pub fn the_tests_see_each_mistake(project: &Project) -> Outcome {
    // Each mistake is chosen while the tests run, so that they are built only once.
    let choose = |k: usize, (_, right, wrong): &Mistake| match right.split_once("=>") {
        // An arm of a match, whose condition comes before.
        Some((when, right)) if !right.trim().is_empty() => {
            let (other, wrong) = wrong.split_once("=>").unwrap();
            assert_eq!(when, other, "only what an arm gives can be chosen while the tests run");
            format!("{when}=> if crate::mistake({k}) {{ {} }} else {{ {} }},", wrong.trim().trim_end_matches(','), right.trim().trim_end_matches(','))
        }
        _ => format!("(if crate::mistake({k}) {{ {wrong} }} else {{ {right} }})"),
    };
    let mut files = match changed(project, TESTED, choose) {
        Ok(files) => files,
        Err(faults) => return Outcome::Fails(faults),
    };
    let lib = "crates/reference/src/lib.rs";
    files.push((lib.into(), format!("{}\n/// Whether the mistake of this rank is made.\npub fn mistake(rank: usize) -> bool {{\n    std::env::var(\"{ASKED}\").is_ok_and(|x| x == rank.to_string())\n}}\n", project.text(lib).unwrap())));
    let to = project.root.join("target/mistakes/tested");
    if copy(project, &to, &files) {
        return Outcome::Holds;
    }
    let run = |more: &[&str], mistake: Option<usize>| {
        let mut run = Command::new("cargo");
        run.current_dir(&to).env("CARGO_TARGET_DIR", to.join("target")).args(["test", "--quiet", "-p", "trognon-reference"]).args(more);
        run.envs(mistake.map(|x| (ASKED, x.to_string())));
        run.output().expect("cargo has to be installed")
    };
    let built = run(&["--no-run"], None);
    if !built.status.success() {
        return Outcome::Fails(vec![format!("the reference with its mistakes does not build\n{}", String::from_utf8_lossy(&built.stderr))]);
    }
    let none = run(&[], None);
    if !none.status.success() {
        return Outcome::Fails(vec!["the tests of the reference fail without any mistake".into()]);
    }
    // A few at a time, because the other checks run too.
    let missed: Vec<String> = thread::scope(|scope| {
        let run = &run;
        let started: Vec<_> = (0..4).map(|first| scope.spawn(move || (first..TESTED.len()).step_by(4).filter(|&k| run(&[], Some(k)).status.success()).collect::<Vec<_>>())).collect();
        started.into_iter().flat_map(|x| x.join().unwrap()).map(|k| format!("the tests accept this mistake in {}.rs: {}", TESTED[k].0, TESTED[k].2)).collect()
    });
    remembered(&to, Outcome::of(missed))
}
