//! Builds the tests with cargo and runs them. A GPU does one piece of work at a time.

use crate::{Outcome, list, list::Script, project::Project};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    env,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

/// The programs of tests that calculate on a GPU.
const ON_HARDWARE: &[&str] = &["tests/base", "tests/fastest", "tests/following", "tests/given_kernels", "tests/header", "tests/kernels", "tests/long", "tests/memory", "tests/official", "tests/placed", "tests/programs", "tests/random_programs", "tests/together", "tests/written_programs"];
/// Those that send work without waiting for the others, because they use Trognon as software does or measure how long a
/// piece takes. Nothing else runs at the same time.
const ALONE: &[&str] = &["tests/fastest", "tests/following", "tests/given_kernels", "tests/header", "tests/long"];

/// A program of tests: its name, such as `reference/numbers`, its file, and the folder where it runs.
struct Program {
    name: String,
    file: String,
    folder: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
enum End {
    Passed,
    Failed(String),
}

pub struct Tests {
    /// By `program::test`.
    ends: BTreeMap<String, End>,
    /// What could not run, by the start of the names it concerns.
    missing: Vec<String>,
    asked: RefCell<BTreeSet<String>>,
}

impl Tests {
    pub fn run(project: &Project, script: Script) -> Tests {
        let mut new = Tests { ends: BTreeMap::new(), missing: vec![], asked: RefCell::default() };
        let mut features = vec!["vulkan"];
        match env::var_os("TROGNON_NVRTC") {
            Some(_) => features.push("cuda"),
            None if script == Script::Test => new.missing.push("cuda: TROGNON_NVRTC does not say where NVRTC is, so its code cannot be built".into()),
            None => (),
        }
        let mut build = Command::new("cargo");
        build.current_dir(&project.root).args(["test", "--quiet", "--no-run", "--message-format=json", "--workspace", "--exclude", "trognon-checks"]);
        if !features.contains(&"cuda") {
            build.args(["--exclude", "trognon-cuda"]);
        }
        build.args(["--no-default-features", "--features", &features.iter().map(|x| format!("trognon-tests/{x}")).collect::<Vec<_>>().join(",")]);
        let built = build.stderr(Stdio::inherit()).output().expect("cargo has to be installed");
        if !built.status.success() {
            let said = String::from_utf8_lossy(&built.stdout);
            let errors: Vec<_> = said.lines().filter(|x| x.contains(r#""level":"error""#)).filter_map(|x| field(x, "rendered")).collect();
            new.ends.insert("build".into(), End::Failed(format!("the tests do not build\n{}", errors.join("\n"))));
            return new;
        }
        let said = String::from_utf8_lossy(&built.stdout).into_owned();
        let programs = said.lines().filter_map(|x| Program::read(x, &project.root));
        let (hardware, others): (Vec<_>, Vec<_>) = programs.partition(|x| ON_HARDWARE.contains(&x.name.as_str()));
        if script == Script::Test {
            let (alone, others): (Vec<_>, Vec<_>) = hardware.into_iter().partition(|x| ALONE.contains(&x.name.as_str()));
            new.run_together(&others);
            alone.iter().for_each(|x| new.run_together(std::slice::from_ref(x)));
        } else {
            new.run_together(&others);
        }
        new
    }

    fn run_together(&mut self, all: &[Program]) {
        let found: Vec<_> = thread::scope(|scope| {
            let started: Vec<_> = all.iter().map(|x| (&x.name, scope.spawn(|| run(x)))).collect();
            started.into_iter().map(|(name, x)| (name, x.join().unwrap())).collect()
        });
        found.into_iter().for_each(|(name, found)| self.add(name, found));
    }

    fn add(&mut self, program: &str, (ends, missing): (Vec<(String, End)>, Vec<String>)) {
        if ends.is_empty() {
            return;
        }
        self.ends.extend(ends.into_iter().map(|(name, end)| (format!("{program}::{name}"), end)));
        self.missing.extend(missing);
        self.missing.sort();
        self.missing.dedup();
    }

    /// What the tests whose names start with these gave.
    pub fn outcome(&self, names: &[&str]) -> Outcome {
        if let Some(End::Failed(why)) = self.ends.get("build") {
            return Outcome::NotTested(why.lines().next().unwrap().into());
        }
        let mut faults = vec![];
        let mut is_on_hardware = false;
        for name in names {
            is_on_hardware |= ON_HARDWARE.iter().any(|x| name.starts_with(&format!("{x}::")));
            let mine: Vec<_> = self.ends.iter().filter(|x| x.0.starts_with(name)).collect();
            if mine.is_empty() {
                faults.push(format!("there is no test {name}"));
            }
            for (name, end) in mine {
                self.asked.borrow_mut().insert(name.clone());
                if let End::Failed(why) = end {
                    faults.push(format!("{name}: {why}"));
                }
            }
        }
        match &self.missing[..] {
            [] => Outcome::of(faults),
            missing if faults.is_empty() && is_on_hardware => Outcome::NotTested(missing.join("\n")),
            _ => Outcome::of(faults),
        }
    }

    /// The tests that no record names.
    pub fn others(&self) -> Outcome {
        if let Some(End::Failed(why)) = self.ends.get("build") {
            return Outcome::Fails(vec![why.clone()]);
        }
        let waits: Vec<_> = list::LIST.iter().filter_map(|x| if let list::How::Waits(names) = x.how { Some(names) } else { None }).flatten().collect();
        let is_other = |name: &&String| !self.asked.borrow().contains(*name) && !waits.iter().any(|x| name.starts_with(*x));
        Outcome::of(self.ends.iter().filter(|x| is_other(&x.0)).filter_map(|(name, end)| if let End::Failed(why) = end { Some(format!("{name}: {why}")) } else { None }).collect())
    }
}

/// Runs one program of tests, and shows its lines while they come. Gives the end of each test and what it could not try.
fn run(program: &Program) -> (Vec<(String, End)>, Vec<String>) {
    let mut start = Command::new(&program.file);
    start.current_dir(&program.folder);
    // Half of the processor stays free for the person who uses the machine.
    let half = thread::available_parallelism().map_or(1, |x| x.get().div_ceil(2));
    let threads = if ALONE.contains(&program.name.as_str()) { 1 } else { half };
    start.arg(format!("--test-threads={threads}"));
    let mut child = start.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap_or_else(|x| panic!("{} does not start: {x}", program.file));
    let errors = child.stderr.take().unwrap();
    let said = thread::spawn(move || BufReader::new(errors).lines().map_while(Result::ok).collect::<Vec<_>>());
    let lines: Vec<String> = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok).collect();
    let status = child.wait().unwrap();
    let said = said.join().unwrap();
    let missing: Vec<String> = said.iter().chain(&lines).filter_map(|x| Some(x[x.find("NOT TESTED: ")? + 12..].to_owned())).collect();
    let mut ends = vec![];
    for line in &lines {
        let Some(rest) = line.strip_prefix("test ") else { continue };
        if let Some((name, end)) = rest.split_once(" ... ").filter(|x| !x.0.starts_with("result")) {
            let end = if end.ends_with("ok") {
                End::Passed
            } else if end.ends_with("ignored") {
                continue;
            } else {
                End::Failed(why(&lines, name))
            };
            ends.push((name.to_owned(), end));
        }
    }
    if !status.success() && ends.iter().all(|x| x.1 == End::Passed) {
        let last = said.iter().rev().take(5).rev().cloned().collect::<Vec<_>>().join("\n");
        ends.push(("the whole program".into(), End::Failed(format!("it stopped with {status}\n{last}"))));
    }
    (ends, missing)
}

/// The first lines of what a test said when it failed.
fn why(lines: &[String], name: &str) -> String {
    let title = format!("---- {name} stdout ----");
    let from = lines.iter().position(|x| *x == title).map_or(lines.len(), |x| x + 1);
    let all: Vec<_> = lines[from..].iter().take_while(|x| !x.starts_with("---- ") && *x != "failures:").filter(|x| !x.is_empty() && !x.starts_with("note: ")).take(12).cloned().collect();
    if all.is_empty() { "it failed without saying why".into() } else { all.join("\n") }
}

/// The value of a field of text in a line of JSON that cargo wrote.
fn field(line: &str, name: &str) -> Option<String> {
    let from = line.find(&format!("\"{name}\":\""))? + name.len() + 4;
    let mut out = String::new();
    let mut all = line[from..].chars();
    loop {
        match all.next()? {
            '"' => return Some(out),
            '\\' => match all.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let code: String = all.by_ref().take(4).collect();
                    // Only colours, which nobody reads here.
                    out.push(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32).unwrap_or(' '));
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
}

impl Program {
    /// What cargo says of a program that it built, or nothing when the line says something else.
    fn read(line: &str, root: &Path) -> Option<Program> {
        // Cargo also builds the commands of a package, which are not tests.
        let profile = &line[line.find("\"profile\":{")?..];
        profile[..profile.find('}')?].contains(r#""test":true"#).then_some(())?;
        let (file, manifest) = (field(line, "executable")?, PathBuf::from(field(line, "manifest_path")?));
        let folder = manifest.parent()?.to_owned();
        let mut name = folder.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
        let of = &line[line.find("\"target\":{")?..];
        if of.contains(r#""kind":["test"]"#) {
            name = format!("{name}/{}", field(of, "name")?);
        }
        Some(Program { name, file, folder })
    }
}
