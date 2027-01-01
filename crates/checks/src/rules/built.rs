//! The library that people get: what it asks from the system, what it gives, and whether it comes out the same twice.

use super::names::{HEADER, code, given};
use crate::{Outcome, project::Project};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    thread,
};

/// The version of a tool in `requirements.toml`.
pub fn wanted(project: &Project, tool: &str) -> String {
    let all = project.text("requirements.toml").unwrap_or_default();
    all.lines().find_map(|x| Some(x.strip_prefix(tool)?.strip_prefix(" = \"")?.strip_suffix('"')?.to_owned())).unwrap_or_else(|| panic!("requirements.toml does not say which {tool}"))
}

const LIBRARIES: [&str; 2] = if cfg!(windows) { ["trognon.dll", "trognon.lib"] } else { ["libtrognon.so", "libtrognon.a"] };
/// What is needed to build the library.
const SOURCES: &[&str] = &["Cargo.", "rust-toolchain.toml", "requirements.toml", "include/", "kernels/", "crates/", "tests/"];

/// Copies the project there, writing only what changed so that cargo builds only what changed.
pub fn copy(project: &Project, to: &Path) {
    for file in project.under(SOURCES) {
        let (new, place) = (fs::read(project.root.join(file)).unwrap(), to.join(file));
        if fs::read(&place).is_ok_and(|old| old == new) {
            continue;
        }
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, new).unwrap();
    }
    remove_others(project, to, to);
}
/// Removes what left the project since the last copy.
fn remove_others(project: &Project, top: &Path, folder: &Path) {
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let path = entry.path();
        let name = path.strip_prefix(top).unwrap().to_str().unwrap().replace('\\', "/");
        if name == "target" {
            continue;
        }
        if path.is_dir() {
            remove_others(project, top, &path);
            // A folder that still holds something stays.
            let _ = fs::remove_dir(&path);
        } else if project.files.binary_search(&name).is_err() {
            fs::remove_file(path).unwrap();
        }
    }
}

struct Built {
    folder: PathBuf,
    /// What the build said when it failed, or when a tool has another version.
    fault: Option<String>,
}

/// Two builds of the same project, in two folders with different names.
fn builds(project: &Project) -> &'static [Built; 2] {
    static BUILDS: OnceLock<[Built; 2]> = OnceLock::new();
    BUILDS.get_or_init(|| {
        let features = if env::var_os("TROGNON_NVRTC").is_some() { "vulkan,cuda" } else { "vulkan" };
        thread::scope(|scope| {
            ["one", "a longer name"].map(|name| {
                scope.spawn(move || {
                    let folder = project.root.join("target/twice").join(name);
                    copy(project, &folder);
                    let done = Command::new("cargo")
                        .current_dir(&folder)
                        .env_remove("CARGO_TARGET_DIR")
                        .args(["build", "--release", "-p", "trognon", "--no-default-features", "--features", features, "-j", "4"])
                        .output()
                        .expect("cargo has to be installed");
                    let said = String::from_utf8_lossy(&done.stderr).into_owned();
                    let wrong: Vec<_> = said.lines().filter(|x| x.contains("and Trognon is made with")).collect();
                    let fault = if !done.status.success() { Some(format!("the library does not build\n{said}")) } else { (!wrong.is_empty()).then(|| wrong.join("\n")) };
                    Built { folder: folder.join("target/release"), fault }
                })
            })
            .map(|x| x.join().unwrap())
        })
    })
}

/// Two people who build the same source with the same tools get the same files (ADR 0020).
pub fn two_builds_give_the_same_files(project: &Project) -> Outcome {
    let [one, other] = builds(project);
    if let Some(fault) = one.fault.as_ref().or(other.fault.as_ref()) {
        return Outcome::Fails(vec![fault.clone()]);
    }
    let faults = LIBRARIES.iter().filter_map(|name| {
        let [a, b] = [one, other].map(|x| fs::read(x.folder.join(name)).unwrap_or_default());
        if a.is_empty() {
            return Some(format!("there is no {name}"));
        }
        let first = a.iter().zip(&b).position(|(a, b)| a != b).or((a.len() != b.len()).then(|| a.len().min(b.len())));
        first.map(|k| format!("{name} is another file when it is built in another folder, from the byte {k} on"))
    });
    Outcome::of(faults.collect())
}

/// The version of the archives that the checks make. Nobody gives them out.
const VERSION: &str = "1.2.3";

/// The archives of a version, made in this folder from one of the two builds. The files of the other system hold only their
/// names, because this machine cannot build them.
fn packed(project: &Project, build: &Built, to: &str) -> Result<(PathBuf, PathBuf), Outcome> {
    if !cfg!(target_os = "linux") {
        return Err(Outcome::NotTested("the files of a version are only prepared on Linux".into()));
    }
    if let Some(fault) = &build.fault {
        return Err(Outcome::Fails(vec![fault.clone()]));
    }
    let to = project.root.join("target/given").join(to);
    let _ = fs::remove_dir_all(&to);
    let (from, given) = (to.join("from"), to.join("given"));
    fs::create_dir_all(&given).unwrap();
    for system in trognon_packaging::SYSTEMS {
        fs::create_dir_all(from.join(system.folder)).unwrap();
        for file in system.files {
            let new = from.join(system.folder).join(file);
            if LIBRARIES.contains(file) { fs::copy(build.folder.join(file), new).map(|_| ()) } else { fs::write(new, file) }.unwrap();
        }
        // From the folder where the script runs, as the workflow names them.
        let here = std::env::current_dir().unwrap();
        let [from, given] = [&from, &given].map(|x| x.strip_prefix(&here).unwrap_or(x));
        trognon_packaging::pack(system, VERSION, &project.root, from, given).map_err(|x| Outcome::Fails(vec![x]))?;
    }
    Ok((from, given))
}

/// There is one archive for each system. Its name says the version and the system, and what it holds keeps its usual name
/// (ADR 0071). Who packs the same files again gets the same archive (ADR 0020).
pub fn an_archive_for_each_system(project: &Project) -> Outcome {
    let [one, other] = builds(project);
    let ((from, given), (_, again)) = match (packed(project, one, "archives"), packed(project, other, "archives_again")) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(outcome), _) | (_, Err(outcome)) => return outcome,
    };
    let list = |folder: &Path| -> BTreeSet<String> { fs::read_dir(folder).unwrap().map(|x| x.unwrap().file_name().into_string().unwrap()).collect() };
    let wanted = [("libtrognon-1.2.3-x86_64-unknown-linux-gnu", ".tar.gz", "linux"), ("libtrognon-1.2.3-x86_64-pc-windows-msvc", ".zip", "windows")];
    let mut faults = vec![];
    let names: BTreeSet<String> = wanted.iter().map(|x| format!("{}{}", x.0, x.1)).collect();
    if list(&given) != names {
        return Outcome::Fails(vec![format!("the files to give out are {:?} instead of {names:?}", list(&given))]);
    }
    for (stem, end, system) in wanted {
        let archive = given.join(format!("{stem}{end}"));
        if fs::read(&archive).unwrap() != fs::read(again.join(format!("{stem}{end}"))).unwrap() {
            faults.push(format!("{stem}{end} is another file when it is packed again"));
        }
        let open = from.join("open");
        fs::create_dir_all(&open).unwrap();
        let mut tool = if end == ".zip" { Command::new("unzip") } else { Command::new("tar") };
        if end == ".zip" { tool.arg("-q") } else { tool.arg("-xf") };
        let done = tool.arg(&archive).current_dir(&open).status();
        assert!(done.expect("tar and unzip have to be installed").success());
        let mut files: BTreeSet<String> = list(&from.join(system));
        let libraries = files.clone();
        files.extend(["trognon.h", "LICENSE"].map(str::to_owned));
        if list(&open.join(stem)) != files {
            faults.push(format!("{stem}{end} holds {:?} instead of {files:?}", list(&open.join(stem))));
            continue;
        }
        let is_kept = |x: &&String| fs::read(open.join(stem).join(x)).unwrap() == fs::read(from.join(system).join(x)).unwrap();
        faults.extend(libraries.iter().filter(|x| !is_kept(x)).map(|x| format!("{x} changed when it was packed")));
    }
    Outcome::of(faults)
}

/// A version goes out only when each of its files has the signature of the project (ADR 0014). The key is made for this check.
pub fn every_file_is_signed(project: &Project) -> Outcome {
    let (_, folder) = match packed(project, &builds(project)[0], "signed") {
        Ok(found) => found,
        Err(outcome) => return outcome,
    };
    let names: Vec<String> = trognon_packaging::SYSTEMS.iter().map(|x| x.archive(VERSION)).collect();
    let keys = project.root.join("target/given/keys");
    let _ = fs::remove_dir_all(&keys);
    fs::create_dir_all(&keys).unwrap();
    let signers = |name: &str| -> PathBuf {
        let done = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f"]).arg(keys.join(name)).status();
        assert!(done.expect("ssh-keygen has to be installed").success());
        let signers = keys.join(format!("{name}.txt"));
        fs::write(&signers, format!("trognon namespaces=\"trognon\" {}", fs::read_to_string(keys.join(format!("{name}.pub"))).unwrap())).unwrap();
        signers
    };
    let (right, wrong) = (signers("right"), signers("wrong"));
    if let Err(why) = trognon_packaging::sign(&folder, &keys.join("right")) {
        return Outcome::Fails(vec![why]);
    }
    let refused = |signers: &Path| trognon_packaging::faults(&folder, VERSION, signers).map_or_else(|x| vec![x], |x| x);
    let mut faults = refused(&right);
    if refused(&wrong).len() < names.len() {
        faults.push("the signature of someone else is accepted".into());
    }
    // One change at a time, and each one has to be seen.
    let file = folder.join(&names[0]);
    let (sums, signature) = (folder.join(trognon_packaging::SUMS), folder.join(format!("{}.sig", names[0])));
    for (place, what) in [(&file, "an archive that changed"), (&sums, "sums that changed"), (&signature, "an archive without its signature")] {
        let kept = fs::read(place).unwrap();
        if *place == signature { fs::remove_file(place).unwrap() } else { fs::write(place, [&kept[..], b"\n"].concat()).unwrap() }
        if refused(&right).is_empty() {
            faults.push(format!("{what} is accepted"));
        }
        fs::write(place, kept).unwrap();
    }
    if trognon_packaging::faults(&folder, "1.2.4", &right).is_ok_and(|x| x.is_empty()) {
        faults.push("the archives of another version are accepted".into());
    }
    // Nothing reaches people by another way.
    let workflow = project.text(".github/workflows/release.yml").unwrap_or_default();
    let line = |what: &str| workflow.lines().position(|x| x.contains(what));
    match (line("scripts/release"), line("gh release create")) {
        (Some(signs), Some(gives)) if signs < gives && workflow.matches("gh release").count() == 1 => (),
        _ => faults.push("the workflow of the release has to give out what scripts/release prepared, once".into()),
    }
    Outcome::of(faults)
}

/// What a tool says of the dynamic library.
fn told(project: &Project, tool: &str, options: &[&str]) -> Result<String, Outcome> {
    let [one, _] = builds(project);
    let library = one.folder.join(LIBRARIES[0]);
    if !library.is_file() {
        return Err(Outcome::Fails(vec!["the library does not build".into()]));
    }
    if !cfg!(target_os = "linux") {
        return Err(Outcome::NotTested("only the library of Linux can be read for now".into()));
    }
    match Command::new(tool).args(options).arg(library).output() {
        Ok(found) if found.status.success() => Ok(String::from_utf8_lossy(&found.stdout).into_owned()),
        _ => Err(Outcome::NotTested(format!("{tool} is not there"))),
    }
}
fn symbols(text: &str) -> BTreeSet<&str> {
    text.lines().filter_map(|x| x.split_whitespace().last()).map(|x| x.split('@').next().unwrap()).collect()
}

/// The library gives the functions of the header and nothing else (ADR 0001, ADR 0052).
pub fn the_library_gives_the_header(project: &Project) -> Outcome {
    let text = match told(project, "nm", &["-D", "--defined-only"]) {
        Ok(text) => text,
        Err(outcome) => return outcome,
    };
    let (found, header) = (symbols(&text), code(&project.text(HEADER).unwrap_or_default()));
    let names = given(&header);
    let functions: BTreeSet<&str> = names.iter().map(String::as_str).filter(|x| header.lines().any(|line| !line.starts_with('#') && line.contains(&format!("{x}(")))).collect();
    let more = found.iter().filter(|x| !names.contains(**x)).map(|x| format!("the library gives {x}, and the header does not"));
    let less = functions.iter().filter(|x| !found.contains(*x)).map(|x| format!("the header gives {x}, and the library does not"));
    Outcome::of(more.chain(less).collect())
}

/// A small program in C, with the library and nothing else around it, gives the right result, prints nothing and leaves only
/// the file that it asks for (ADR 0055).
pub fn the_library_works_alone(project: &Project) -> Outcome {
    if !cfg!(target_os = "linux") {
        return Outcome::NotTested("the program is only built on Linux for now".into());
    }
    let [one, _] = builds(project);
    if let Some(fault) = &one.fault {
        return Outcome::Fails(vec![fault.clone()]);
    }
    let mut faults = vec![];
    for library in LIBRARIES {
        let folder = project.root.join("target/alone").join(library);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("home")).unwrap();
        fs::copy(one.folder.join(library), folder.join(library)).unwrap();
        let program = folder.join("alone");
        let built = Command::new("cc")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Iinclude", "tests/c/alone.c", "-o"])
            .current_dir(&project.root)
            .arg(&program)
            .arg(folder.join(library))
            .args(["-lm", "-Wl,-rpath,$ORIGIN"])
            .output()
            .expect("a compiler of C has to be installed");
        if !built.status.success() {
            faults.push(format!("{library}: {}", String::from_utf8_lossy(&built.stderr)));
            continue;
        }
        // The driver keeps files of its own where these variables say, and they are not those of Trognon.
        let drivers = project.root.join("target/alone/driver");
        fs::create_dir_all(&drivers).unwrap();
        let ran = Command::new(&program)
            .current_dir(&folder)
            .env("HOME", folder.join("home"))
            .env("XDG_CACHE_HOME", &drivers)
            .env("CUDA_CACHE_PATH", &drivers)
            .output()
            .unwrap();
        match ran.status.code() {
            Some(0) => (),
            // What the program answers when there is no hardware.
            Some(77) => return Outcome::NotTested("this machine has no hardware that Trognon can use".into()),
            _ => faults.push(format!("{library}: the program ends with {}", ran.status)),
        }
        for said in [&ran.stdout, &ran.stderr] {
            if !said.is_empty() {
                faults.push(format!("{library} prints: {}", String::from_utf8_lossy(said)));
            }
        }
        let mut left: Vec<_> = [folder.clone(), folder.join("home")].iter().flat_map(|x| fs::read_dir(x).unwrap()).map(|x| x.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        let mut wanted = [library, "alone", "home", "kernels"].map(str::to_owned);
        wanted.sort();
        if left != wanted {
            faults.push(format!("{library} leaves {left:?} instead of {wanted:?}"));
        }
    }
    Outcome::of(faults)
}

/// Kernels are added with their folders and nothing else (ADR 0072), for each kind of hardware in `kernels`.
pub fn a_new_folder_is_enough(project: &Project) -> Outcome {
    if !cfg!(target_os = "linux") {
        return Outcome::NotTested("the program is only built on Linux for now".into());
    }
    let to = project.root.join("target/added");
    copy(project, &to);
    let kinds: BTreeSet<&str> = project.under(&["kernels/"]).filter_map(|x| x.split('/').nth(1)).collect();
    let (mut faults, mut missing) = (vec![], vec![]);
    for kind in kinds {
        // The kernels of the project leave the copy, so that only the new folders can serve.
        for old in fs::read_dir(to.join("kernels").join(kind)).unwrap().map(|x| x.unwrap().path()).filter(|x| x.is_dir()) {
            fs::remove_dir_all(old).unwrap();
        }
        match new_folders(project, &to, kind) {
            Outcome::Holds => (),
            Outcome::Fails(found) => faults.extend(found.into_iter().map(|x| format!("{kind}: {x}"))),
            Outcome::NotTested(why) | Outcome::NotWritten(why) => missing.push(format!("{kind}, because {why}")),
        }
    }
    if faults.is_empty() && !missing.is_empty() { Outcome::NotTested(missing.join("; ")) } else { Outcome::of(faults) }
}

/// Two kernels with the same code and two names join a copy of the project that has no other kernel. Both are found and measured, and the results stay
/// right.
fn new_folders(project: &Project, to: &Path, kind: &str) -> Outcome {
    // One kernel of the tests is enough, because the names are what changes.
    let place = format!("tests/kernels/{kind}/");
    let place = [place.as_str()];
    let Some(from) = project.under(&place).find_map(|x| x.strip_suffix("description.toml")) else {
        return Outcome::NotTested("the tests have no kernel to add".into());
    };
    if kind == "cuda" && env::var_os("TROGNON_NVRTC").is_none() {
        return Outcome::NotTested("TROGNON_NVRTC does not say where NVRTC is, so its code cannot be built".into());
    }
    let name = from.trim_end_matches('/').rsplit('/').next().unwrap();
    let run = |added: &[&str]| -> Result<String, Outcome> {
        for new in added {
            let folder = to.join("kernels").join(kind).join(new);
            fs::create_dir_all(&folder).unwrap();
            for file in project.under(&[from]) {
                // The functions of a kernel for CUDA have its name too. In a description, a table could have this name.
                let (old, new) = if file.ends_with(".toml") { (format!("kernel = \"{name}\""), format!("kernel = \"{new}\"")) } else { (name.to_owned(), new.to_string()) };
                let text = project.text(file).unwrap_or_default().replace(&old, &new);
                fs::write(folder.join(&file[from.len()..]), text).unwrap();
            }
        }
        let built = Command::new("cargo")
            .current_dir(to)
            .env_remove("CARGO_TARGET_DIR")
            .args(["build", "-p", "trognon", "--no-default-features", "--features", kind, "-j", "4"])
            .output()
            .expect("cargo has to be installed");
        if !built.status.success() {
            return Err(Outcome::Fails(vec![format!("the library does not build with the folders {added:?}\n{}", String::from_utf8_lossy(&built.stderr))]));
        }
        let folder = to.join("target/debug");
        let built = Command::new("cc")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Iinclude", "tests/c/product.c", "-o"])
            .current_dir(&project.root)
            .arg(folder.join("product"))
            .arg(folder.join("libtrognon.so"))
            .args(["-lm", "-Wl,-rpath,$ORIGIN"])
            .output()
            .expect("a compiler of C has to be installed");
        if !built.status.success() {
            return Err(Outcome::Fails(vec![String::from_utf8_lossy(&built.stderr).into_owned()]));
        }
        let _ = fs::remove_file(to.join("fastest"));
        match Command::new(folder.join("product")).current_dir(to).status().unwrap().code() {
            Some(0) => Ok(fs::read_to_string(to.join("fastest")).unwrap_or_default()),
            Some(77) => Err(Outcome::NotTested("this machine has no such hardware or no driver for it".into())),
            other => Err(Outcome::Fails(vec![format!("with the folders {added:?}, the program ends with {other:?}")])),
        }
    };
    // The places where a kernel was judged, and whether one serves.
    let places = |text: &str| text.lines().find_map(|x| x.strip_prefix("kernels.places = ")?.parse::<usize>().ok()).expect("the file says it");
    let serves = |text: &str| text.lines().any(|x| x.starts_with("plan.value.") && x.contains("= kernel "));
    let mut found = vec![];
    for added in [&[][..], &["added_one"], &["added_one", "added_two"]] {
        match run(added) {
            Ok(text) => found.push(text),
            Err(outcome) => return outcome,
        }
    }
    let mut faults = vec![];
    if places(&found[0]) != 0 {
        faults.push("a kernel is there before any folder was added".into());
    }
    if places(&found[1]) == 0 || !serves(&found[1]) {
        faults.push(format!("the folder is there and its kernel does not serve:\n{}", found[1]));
    }
    if places(&found[2]) != 2 * places(&found[1]) {
        faults.push(format!("with two folders, the kernels are judged at {} places instead of {}", places(&found[2]), 2 * places(&found[1])));
    }
    Outcome::of(faults)
}

/// What comes with every system.
const SYSTEM: &[&str] = &["libc.so.6", "libm.so.6", "libgcc_s.so.1", "ld-linux-x86-64.so.2", "libdl.so.2", "libpthread.so.0"];
/// The functions of the system that start a program or go on the network.
const REFUSED: &[&str] = &["fork", "vfork", "execv", "execve", "execvp", "execl", "posix_spawn", "posix_spawnp", "system", "popen", "socket", "connect", "bind", "listen", "accept", "getaddrinfo"];

/// The library needs nothing that people have to install, and starts nothing (ADR 0055).
pub fn the_library_needs_only_the_system(project: &Project) -> Outcome {
    let (needs, asks) = match (told(project, "readelf", &["-d"]), told(project, "nm", &["-D", "--undefined-only"])) {
        (Ok(needs), Ok(asks)) => (needs, asks),
        (Err(outcome), _) | (_, Err(outcome)) => return outcome,
    };
    let needs = needs.lines().filter(|x| x.contains("(NEEDED)")).filter_map(|x| x.split(['[', ']']).nth(1));
    let new = needs.filter(|x| !SYSTEM.contains(x)).map(|x| format!("the library needs {x}, which people would have to install"));
    let asks = symbols(&asks);
    let refused = REFUSED.iter().filter(|x| asks.contains(**x)).map(|x| format!("the library can call {x}, and it must not start a program or use the network"));
    Outcome::of(new.chain(refused).collect())
}
