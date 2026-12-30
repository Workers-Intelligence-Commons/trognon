//! A kernel gives the results that its description says, on the hardware (ADR 0073).

use trognon::kernel_selection::assembler::description::Description;
use trognon_tests::{
    compiled,
    kernels::{Agreed, Case, Judged, Reaching, Said, agree, all_tests, judge},
    kernels_of, machines, say,
};

/// Where the kernels of the tests are, once compiled.
const FOLDER: &str = concat!(env!("OUT_DIR"), "/kernels");

/// This kernel of the tests for this hardware, with the cases where both parts of its description agree.
fn kernel(kind: &str, name: &str) -> Option<(String, Description, Vec<Case>)> {
    let folder = format!("{FOLDER}/{kind}/{name}");
    let Ok(text) = std::fs::read_to_string(format!("{folder}/description.toml")) else {
        say(&format!("NOT TESTED: {name} of the tests on {kind}, because nobody wrote it for this hardware"));
        return None;
    };
    let read = Description::read(&text, name).unwrap_or_else(|x| panic!("{x}"));
    let Agreed { faults, cases } = agree(&read, 0, Reaching::Usual);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    Some((folder, read, cases))
}

/// The right code is accepted, and the same code with one mistake is refused, each time.
#[test]
fn only_a_right_kernel_is_accepted() {
    for (kernel_name, (mut on, hardware)) in ["matrix_product", "sum_of_shared_rows"].into_iter().flat_map(|x| machines().into_iter().map(move |y| (x, y))) {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
        let Some((folder, read, cases)) = kernel(&kind, kernel_name) else { continue };
        let mut judged = |name: &str, is_joined: bool| judge(&read, &std::fs::read(format!("{folder}/{name}.{}", compiled(&kind))).unwrap(), is_joined, &cases, &mut *on, hardware);
        let mut is_lacking = false;
        for (name, is_joined) in [("code", false), ("joined", true)] {
            match judged(name, is_joined) {
                Judged::Lacks(what) => {
                    say(&format!("NOT TESTED: {kernel_name} on {kind}, because this hardware lacks {what}"));
                    is_lacking = true;
                    break;
                }
                Judged::Done(faults, compared) => {
                    assert!(faults.is_empty() && compared > cases.len(), "{name}:\n{}", faults.join("\n"));
                    println!("{compared} launches of the right kernel are right, joined: {is_joined}");
                }
            }
        }
        if is_lacking {
            continue;
        }
        for (k, line) in std::fs::read_to_string(format!("{folder}/mistakes.txt")).unwrap().lines().enumerate() {
            let mistake = line.split(" | ").next().unwrap();
            for (end, is_joined) in [("", false), ("_joined", true)] {
                let Judged::Done(faults, _) = judged(&format!("mistake_{k}{end}"), is_joined) else { unreachable!("the right one ran") };
                println!("{mistake}, joined: {is_joined}:\n  {}", faults.join("\n  "));
                assert!(!faults.is_empty(), "not seen, joined: {is_joined}: {mistake}");
            }
        }
    }
}

/// Every kernel of the project passes every test before it is given out.
#[test]
fn every_kernel_of_the_project_is_right() {
    let mut faults = vec![];
    for (mut on, hardware) in machines() {
        let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
        for (name, text, code, joined) in kernels_of(&kind) {
            let said: Said = all_tests(name, text, code, *joined, &mut *on, hardware);
            if let Some(why) = said.missing {
                say(&format!("NOT TESTED: the code of a kernel, {kind}/{name}, because {why}"));
            }
            faults.extend(said.faults.into_iter().map(|x| format!("{kind}/{name}: {x}")));
        }
    }
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}
