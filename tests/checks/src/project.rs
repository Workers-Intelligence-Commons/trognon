//! The files of the project, as git sees them.

use std::{fs, path::PathBuf, process::Command};

pub struct Project {
    pub root: PathBuf,
    /// Every file that git follows or could follow, from the root, with `/` between the folders.
    pub files: Vec<String>,
}

impl Project {
    pub fn here() -> Project {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_owned();
        let mut new = Project { root, files: vec![] };
        let all = new.git(&["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).expect("the project is a repository of git");
        new.files = all.split('\0').filter(|x| !x.is_empty() && new.root.join(x).is_file()).map(str::to_owned).collect();
        new.files.sort();
        new.files.dedup();
        new
    }
    /// What git answers, or nothing when it refuses.
    pub fn git(&self, what: &[&str]) -> Option<String> {
        let found = Command::new("git").current_dir(&self.root).args(["-c", "core.quotePath=false"]).args(what).output().expect("git has to be installed");
        found.status.success().then(|| String::from_utf8_lossy(&found.stdout).into_owned())
    }
    /// The text of a file, or nothing when it is not a text.
    pub fn text(&self, file: &str) -> Option<String> {
        fs::read(self.root.join(file)).ok().and_then(|x| String::from_utf8(x).ok())
    }
    pub fn under<'a>(&'a self, folders: &'a [&str]) -> impl Iterator<Item = &'a str> {
        self.files.iter().map(String::as_str).filter(|x| folders.iter().any(|folder| x.starts_with(folder)))
    }
    /// Each kernel: its name and its folder.
    pub fn kernels(&self) -> Vec<(String, String)> {
        let mut all: Vec<_> = self
            .under(&["backends/"])
            .filter_map(|x| {
                let parts: Vec<_> = x.split('/').collect();
                (parts.len() > 4 && parts[2] == "kernels").then(|| (parts[3].to_owned(), parts[..4].join("/") + "/"))
            })
            .collect();
        all.dedup();
        all
    }
}

/// The names in a text: letters, figures and `_`.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|x| !x.is_empty())
}
