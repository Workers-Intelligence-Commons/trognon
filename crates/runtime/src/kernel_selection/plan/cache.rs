//! The file that remembers which ways are the fastest, so that the next start does not measure them again (ADR 0062).
//!
//! It has one part for each machine and each program, with one name and one value on each line. A person can read it, and
//! what is wrong in it can make a run slower but never false, because every way gives the right result.

use crate::kernel_selection::plan::{chosen::{Choice, Chosen}, facts::Facts, fingerprint::fingerprint};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use trognon_user_program::Id;

const TITLE: &str = "[kernels]";

pub struct Cache {
    path: Mutex<Option<PathBuf>>,
    /// Says why the file does not serve.
    warn: fn(String),
}

/// One part of the file, without its title and its last line.
struct Entry {
    lines: Vec<String>,
}

impl Entry {
    fn new(facts: &Facts, chosen: &Chosen) -> Entry {
        let mut lines: Vec<String> = facts.iter().map(|(name, x)| format!("{name} = {x}")).collect();
        let bytes = |x: u64| if x == u64::MAX { "any".into() } else { format!("{x} bytes") };
        lines.push(format!("plan.memory.from = {}", bytes(chosen.memory.0)));
        lines.push(format!("plan.memory.to = {}", bytes(chosen.memory.1)));
        for (choice, all) in &chosen.ways {
            let way = |x: u32| match (choice, x) {
                (Choice::Table(_), 0) => "again".into(),
                (Choice::Table(_), _) => "table".into(),
                (Choice::Joined(_), 0) => "apart".into(),
                (Choice::Joined(_), _) => "together".into(),
                (Choice::Kernel(_), 0) => "none".into(),
                (Choice::Kernel(_), x) => format!("settings {x}"),
            };
            let all: Vec<String> = all.iter().map(|&(from, x)| if from == 0 { way(x) } else { format!("{} from {from}", way(x)) }).collect();
            let name = match choice {
                Choice::Table(id) => format!("value.{}", id.0),
                Choice::Kernel(rank) => format!("kernel.{rank}"),
                Choice::Joined(rank) => format!("joined.{rank}"),
            };
            lines.push(format!("plan.{name} = {}", all.join(", ")));
        }
        Entry { lines }
    }
    fn check(&self) -> String {
        format!("check = {}", fingerprint(self.lines.iter().map(String::as_bytes)))
    }
    fn text(&self) -> String {
        format!("{TITLE}\n{}\n{}\n", self.lines.join("\n"), self.check())
    }

    /// The parts of a file that are whole.
    fn all(text: &str) -> Vec<Entry> {
        let mut all: Vec<Entry> = vec![];
        for line in text.lines().map(str::trim).filter(|x| !x.is_empty()) {
            if line == TITLE {
                all.push(Entry { lines: vec![] });
            } else if let Some(entry) = all.last_mut() {
                entry.lines.push(line.into());
            }
        }
        all.into_iter().filter_map(|mut x| x.lines.pop().filter(|last| *last == x.check()).map(|_| x)).collect()
    }

    /// What was chosen, when everything that it depends on is the same.
    fn chosen(&self, facts: &Facts) -> Option<Chosen> {
        let (plan, others): (Vec<_>, Vec<_>) = self.lines.iter().map(|x| x.split_once(" = ").unwrap_or((x, ""))).partition(|x| x.0.starts_with("plan."));
        if others.len() != facts.len() || !facts.iter().all(|(name, x)| others.contains(&(name, x))) {
            return None;
        }
        let way = |x: &str| match x {
            "table" | "together" => Some(1),
            "again" | "none" | "apart" => Some(0),
            _ => x.strip_prefix("settings ")?.parse().ok(),
        };
        let bytes = |x: &str| if x == "any" { Some(u64::MAX) } else { x.strip_suffix(" bytes")?.parse().ok() };
        let mut chosen = Chosen::default();
        for (name, x) in plan {
            match name {
                "plan.memory.from" => chosen.memory.0 = bytes(x)?,
                "plan.memory.to" => chosen.memory.1 = bytes(x)?,
                _ => {
                    let from = |x: &str| match x.split_once(" from ") {
                        Some((x, from)) => Some((from.parse().ok()?, way(x)?)),
                        None => Some((0, way(x)?)),
                    };
                    let (kind, rank) = name.strip_prefix("plan.")?.split_once('.')?;
                    let choice = match kind {
                        "kernel" => Choice::Kernel(rank.parse().ok()?),
                        "joined" => Choice::Joined(rank.parse().ok()?),
                        "value" => Choice::Table(Id(rank.parse().ok()?)),
                        _ => return None,
                    };
                    chosen.ways.push((choice, x.split(", ").map(from).collect::<Option<_>>()?));
                }
            }
        }
        Some(chosen)
    }
}

impl Cache {
    /// Remembers nothing before a file is given.
    pub const fn new(warn: fn(String)) -> Cache {
        Cache { path: Mutex::new(None), warn }
    }
    fn path(&self) -> MutexGuard<'_, Option<PathBuf>> {
        // Nothing panics while it holds the lock.
        self.path.lock().unwrap_or_else(|x| x.into_inner())
    }
    pub fn set(&self, path: Option<PathBuf>) {
        *self.path() = path;
    }
    pub fn is_wanted(&self) -> bool {
        self.path().is_some()
    }

    /// What was chosen for these facts and with this memory.
    pub fn find(&self, facts: &Facts, available: u64) -> Option<Chosen> {
        let path = self.path();
        let text = self.read(path.as_ref()?)?;
        Entry::all(&text).iter().filter_map(|x| x.chosen(facts)).find(|x| x.memory.0 <= available && (available < x.memory.1 || x.memory.1 == u64::MAX))
    }

    /// The text of the file, empty when there is none yet. None when the file is not one of these.
    fn read(&self, path: &Path) -> Option<String> {
        let text = match fs::read(path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(String::new()),
            Err(error) => {
                (self.warn)(format!("the kernels cache {} cannot be read: {error}", path.display()));
                return None;
            }
        };
        if text.trim().is_empty() || text.trim_start().starts_with(TITLE) {
            return Some(text);
        }
        (self.warn)(format!("{} is not a kernels cache, so it stays as it is", path.display()));
        None
    }

    /// Remembers this choice, in place of the one for the same facts and the same memory.
    pub fn add(&self, facts: &Facts, chosen: &Chosen) {
        let path = self.path();
        let Some(path) = path.as_ref() else { return };
        let Some(text) = self.read(path) else { return };
        let is_same = |x: &Entry| x.chosen(facts).is_some_and(|x| x.memory.0 < chosen.memory.1 && chosen.memory.0 < x.memory.1);
        let all: Vec<String> = Entry::all(&text).iter().filter(|x| !is_same(x)).chain([&Entry::new(facts, chosen)]).map(Entry::text).collect();
        // Another process can read or write at the same time, so the file changes at once and is always whole.
        let mut beside = path.clone().into_os_string();
        beside.push(format!(".{}", std::process::id()));
        let written = fs::write(&beside, all.join("\n")).and_then(|_| fs::rename(&beside, path));
        if let Err(error) = written {
            let _ = fs::remove_file(&beside);
            (self.warn)(format!("the kernels cache {} cannot be written: {error}", path.display()));
        }
    }
}
