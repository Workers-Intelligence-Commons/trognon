//! The files that the project gives out: their names, their signatures, and the check that comes before anyone gets them.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What people get for one kind of system.
pub struct System {
    /// Where it was built.
    pub folder: &'static str,
    /// The system and the processor, as compilers name them.
    pub target: &'static str,
    /// How the name of its archive ends.
    pub end: &'static str,
    pub files: &'static [&'static str],
}
pub const SYSTEMS: &[System] = &[
    System { folder: "linux", target: "x86_64-unknown-linux-gnu", end: "tar.gz", files: &["libtrognon.so", "libtrognon.a"] },
    // The second one is what a linker reads to use the first one.
    System { folder: "windows", target: "x86_64-pc-windows-msvc", end: "zip", files: &["trognon.dll", "trognon.dll.lib", "trognon.lib"] },
];
/// What each archive holds beside the library, by its place in the project. The license asks that people get its text.
pub const BESIDE: &[&str] = &["api/include/trognon.h", "LICENSE"];

impl System {
    fn stem(&self, version: &str) -> String {
        format!("libtrognon-{version}-{}", self.target)
    }
    /// The name of its archive (ADR 0071).
    pub fn archive(&self, version: &str) -> String {
        format!("{}.{}", self.stem(version), self.end)
    }
}

/// The SHA-256 of every other file.
pub const SUMS: &str = "SHA256SUMS";
/// Who signs, and for what. A signature made for something else is refused.
const SIGNER: &str = "trognon";

fn said<T>(what: &Path, found: std::io::Result<T>) -> Result<T, String> {
    found.map_err(|x| format!("{}: {x}", what.display()))
}
fn run(command: &mut Command) -> Result<String, String> {
    let done = command.output().map_err(|x| format!("{command:?} does not start: {x}"))?;
    if done.status.success() { Ok(String::from_utf8_lossy(&done.stdout).into_owned()) } else { Err(format!("{command:?}\n{}", String::from_utf8_lossy(&done.stderr))) }
}

/// The SHA-256 of a file, in hexadecimal.
pub fn sum(file: &Path) -> Result<String, String> {
    let said = run(Command::new("sha256sum").arg("--binary").stdin(said(file, File::open(file))?))?;
    said.split_whitespace().next().filter(|x| x.len() == 64).map(str::to_owned).ok_or(format!("sha256sum says {said}"))
}

/// Puts the files of a system in one archive, with their usual names (ADR 0071). The same files give the same archive (ADR 0020).
pub fn pack(system: &System, version: &str, root: &Path, from: &Path, to: &Path) -> Result<(), String> {
    let (stem, archive) = (system.stem(version), to.join(system.archive(version)));
    let folder = to.join(&stem);
    said(&folder, fs::create_dir(&folder))?;
    let mut names = vec![];
    for file in BESIDE.iter().map(|x| root.join(x)).chain(system.files.iter().map(|x| from.join(system.folder).join(x))) {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let new = folder.join(&name);
        said(&file, fs::copy(&file, &new))?;
        names.push(format!("{stem}/{name}"));
    }
    names.sort();
    // Neither the time nor the person who packs changes the archive. 1980 is the first year that a zip can hold.
    run(Command::new("chmod").arg("644").args(&names).current_dir(to))?;
    run(Command::new("touch").args(["-d", "1980-01-01T00:00:00Z"]).args(&names).current_dir(to))?;
    if system.end == "zip" {
        run(Command::new("zip").args(["-q", "-X"]).arg(system.archive(version)).args(&names).env("TZ", "UTC").current_dir(to))?;
    } else {
        let tar = format!("{stem}.tar");
        run(Command::new("tar").args(["--format=ustar", "--owner=0", "--group=0", "--numeric-owner", "-cf"]).arg(&tar).args(&names).current_dir(to))?;
        run(Command::new("gzip").args(["-n", "-9"]).arg(&tar).current_dir(to))?;
    }
    said(&folder, fs::remove_dir_all(&folder))?;
    said(&archive, fs::metadata(&archive))?;
    Ok(())
}

fn files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut all = said(folder, fs::read_dir(folder))?.map(|x| Ok(said(folder, x)?.path())).collect::<Result<Vec<_>, String>>()?;
    all.sort();
    Ok(all)
}
fn is_signature(file: &Path) -> bool {
    file.extension().is_some_and(|x| x == "sig")
}
fn signature(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".sig");
    name.into()
}

/// Writes the sums of the files of this folder, then signs each file and the sums (ADR 0014).
pub fn sign(folder: &Path, key: &Path) -> Result<(), String> {
    let sums = files(folder)?.iter().map(|x| Ok(format!("{}  {}\n", sum(x)?, x.file_name().unwrap().to_string_lossy()))).collect::<Result<String, String>>()?;
    said(folder, fs::write(folder.join(SUMS), sums))?;
    for file in files(folder)? {
        run(Command::new("ssh-keygen").args(["-q", "-Y", "sign", "-n", SIGNER, "-f"]).arg(key).arg(&file))?;
    }
    Ok(())
}

/// Every reason not to give out this folder as this version. `signers` holds the public half of the key.
pub fn faults(folder: &Path, version: &str, signers: &Path) -> Result<Vec<String>, String> {
    let mut faults = vec![];
    let all = files(folder)?;
    let wanted: Vec<String> = SYSTEMS.iter().map(|x| x.archive(version)).collect();
    faults.extend(wanted.iter().filter(|x| !folder.join(x).is_file()).map(|x| format!("{x} is missing")));
    for file in all.iter().filter(|x| is_signature(x)) {
        if !file.with_extension("").is_file() {
            faults.push(format!("{} signs nothing", file.display()));
        }
    }
    let sums = said(folder, fs::read_to_string(folder.join(SUMS)))?;
    for file in all.iter().filter(|x| !is_signature(x)) {
        let name = file.file_name().unwrap().to_string_lossy();
        let checked = Command::new("ssh-keygen")
            .args(["-Y", "verify", "-I", SIGNER, "-n", SIGNER, "-f"])
            .arg(signers)
            .arg("-s")
            .arg(signature(file))
            .stdin(said(file, File::open(file))?)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !checked.map_err(|x| format!("ssh-keygen does not start: {x}"))?.success() {
            faults.push(format!("{name} does not have the signature of the project"));
        }
        if name == SUMS {
            continue;
        }
        let sum = sum(file)?;
        if !sums.lines().any(|x| x == format!("{sum}  {name}")) {
            faults.push(format!("{SUMS} does not hold the right sum of {name}"));
        }
        if !wanted.iter().any(|x| *x == name) {
            faults.push(format!("{name} is not an archive of the version {version}"));
        }
    }
    Ok(faults)
}
