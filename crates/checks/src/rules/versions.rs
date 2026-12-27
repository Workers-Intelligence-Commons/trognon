//! A version breaks nothing, except where its number says so (ADR 0051).

use super::{STOP, names::HEADER};
use crate::{Outcome, project::Project};

/// Programs that software could have written. One that changed or left is something that Trognon broke.
const PROGRAMS: &str = "tests/programs/";

type Version = [u64; 3];

fn read(text: &str) -> Option<Version> {
    let all: Vec<u64> = text.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    all.try_into().ok()
}
/// Whether going from one version to the next one can break something.
fn can_break(old: Version, new: Version) -> bool {
    new[0] > old[0] || old[0] == 0 && new[0] == 0 && new[1] > old[1]
}

/// The version in `Cargo.toml` and the one in the header.
fn written(project: &Project) -> [Option<Version>; 2] {
    let (cargo, header) = (project.text("Cargo.toml").unwrap_or_default(), project.text(HEADER).unwrap_or_default());
    let of_cargo = cargo.lines().find_map(|x| x.strip_prefix("version = \"")).and_then(|x| read(x.trim_end_matches('"')));
    let number = |name: &str| header.lines().find_map(|x| x.strip_prefix(&format!("#define TROGNON_VERSION_{name} "))).and_then(|x| x.trim().parse().ok());
    let of_header = [number("MAJOR"), number("MINOR"), number("PATCH")];
    let text = header.lines().find_map(|x| x.strip_prefix("#define TROGNON_VERSION \"")).and_then(|x| read(x.trim_end().trim_end_matches('"')));
    let of_header = if let [Some(a), Some(b), Some(c)] = of_header { Some([a, b, c]).filter(|x| Some(*x) == text) } else { None };
    [of_cargo, of_header]
}

pub fn nothing_breaks_without_its_version(project: &Project) -> Outcome {
    let now = match written(project) {
        [Some(a), Some(b)] if a == b => a,
        [a, b] => return Outcome::Fails(vec![format!("the version is {a:?} in Cargo.toml and {b:?} in the header")]),
    };
    let tags = project.git(&["tag", "--merged", "HEAD"]).unwrap_or_default();
    // The last version that was given out. Before the first one, nobody relies on anything.
    let Some((last, tag)) = tags.lines().filter_map(|x| Some((read(x.strip_prefix('v')?)?, x))).max() else { return Outcome::Holds };
    if can_break(last, now) {
        return Outcome::Holds;
    }
    let changed = project.git(&["diff", "--name-only", "--no-renames", "--diff-filter=MD", tag, "--", PROGRAMS]).unwrap_or_default();
    if changed.is_empty() {
        return Outcome::Holds;
    }
    let [major, minor, _] = last;
    let next = if major == 0 { format!("0.{}.0", minor + 1) } else { format!("{}.0.0", major + 1) };
    Outcome::Fails(vec![format!(
        "These programs worked with {tag}, and they were changed or removed:

{}
{STOP}
Software that relies on them would break. This needs the version {next}, and
only the user can decide it. Otherwise, put them back and correct Trognon.
See docs/adr/0051-only-a-major-version-can-break-something.md",
        changed.lines().map(|x| format!("  {x}\n")).collect::<String>()
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_some_versions_can_break() {
        let can = |a, b| can_break(read(a).unwrap(), read(b).unwrap());
        assert!(!can("0.1.0", "0.1.1"));
        assert!(can("0.1.0", "0.2.0"));
        assert!(!can("1.0.0", "1.1.0"));
        assert!(can("1.4.0", "2.0.0"));
        assert!(can("0.9.3", "1.0.0"));
        assert!(!can("1.4.0", "1.4.0"));
    }
}
