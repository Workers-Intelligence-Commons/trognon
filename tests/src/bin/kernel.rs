//! Runs every test of one kernel: `cargo run -p trognon-tests --bin kernel -- <folder>`. The folder holds description.toml and
//! the compiled code. For a kernel of the project, its folder in `kernels` is enough, because the build compiled it.

use std::{path::Path, process::ExitCode};
use trognon_tests::{code_in, kernels::all_tests, kernels_of, machines};

fn main() -> ExitCode {
    let Some(folder) = std::env::args().nth(1) else {
        eprintln!("Give the folder of a kernel.");
        return ExitCode::from(2);
    };
    let whole = match Path::new(&folder).canonicalize() {
        Ok(x) => x,
        Err(why) => {
            eprintln!("{folder}: {why}");
            return ExitCode::from(2);
        }
    };
    let name = whole.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let text = match std::fs::read_to_string(whole.join("description.toml")) {
        Ok(x) => x,
        Err(why) => {
            eprintln!("{folder}: description.toml cannot be read: {why}");
            return ExitCode::from(2);
        }
    };
    let (mut is_right, mut has_run) = (true, false);
    for (mut on, hardware) in machines() {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").expect("every backend says it").1.clone();
        let read = |name: &str| code_in(&kind, &whole, name).ok().flatten();
        let own = kernels_of(&kind).iter().find(|x| x.0 == name && x.1 == text);
        let found = read("code").map(|x| (x, read("joined"))).or_else(|| own.map(|x| (x.2.to_vec(), x.3.map(<[u8]>::to_vec))));
        let Some((code, joined)) = found else {
            println!("{kind}: there is no compiled code for it in this folder");
            continue;
        };
        let said = all_tests(&name, &text, &code, joined.as_deref(), &mut *on, hardware);
        said.faults.iter().for_each(|x| println!("{kind}: {x}"));
        is_right &= said.faults.is_empty();
        match said.missing {
            Some(why) => println!("{kind}: the code was NOT TESTED, because {why}"),
            None => {
                has_run = true;
                println!("{kind}: {} faults in {} cases of the description and {} launches", said.faults.len(), said.cases, said.launches);
            }
        }
    }
    match (is_right, has_run) {
        (false, _) => ExitCode::from(1),
        (true, true) => ExitCode::SUCCESS,
        (true, false) => ExitCode::from(3),
    }
}
