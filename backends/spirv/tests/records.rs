//! What the records of `docs/adr` ask of the compiled kernels. These tests need no graphics card.

mod common;
use common::{Random, draw::suited};
use std::collections::BTreeSet;
use trognon_gen::{kernel::Kernel, program::Program, schedule::Schedule};
use trognon_tests::refuse;
use trognon_vulkan::{glsl, known::Known};

/// What a compiled kernel asks of the card, and the mathematical functions that it takes from it.
struct Asked {
    capabilities: BTreeSet<u32>,
    functions: BTreeSet<u32>,
}

fn uses(kernel: &Kernel) -> Vec<&str> {
    kernel.uses.iter().map(String::as_str).collect()
}

/// Reads the compiled kernel itself, so nothing that its text says or hides changes the answer.
fn asked(schedule: &Schedule, features: &[&str]) -> Asked {
    let code = glsl::write(&Known::own(), schedule, features).unwrap();
    let code = glsl::words(&glsl::compile(&code).unwrap_or_else(|r| match r {
        glsl::Refusal::Compiler { said, .. } => panic!("{said}\n{code}"),
        other => panic!("{other:?}"),
    }));
    let mut asked = Asked {
        capabilities: BTreeSet::new(),
        functions: BTreeSet::new(),
    };
    let mut at = 5;
    while at < code.len() {
        let (length, instruction) = ((code[at] >> 16) as usize, code[at] & 0xffff);
        match instruction {
            CAPABILITY => drop(asked.capabilities.insert(code[at + 1])),
            CALL_OF_A_SET => drop(asked.functions.insert(code[at + 4])),
            _ => {}
        }
        at += length;
    }
    asked
}

// Numbers of the SPIR-V standard.
const CAPABILITY: u32 = 17;
const CALL_OF_A_SET: u32 = 12;
/// Compute shaders, and numbers of 16 bits in memory: every card that Trognon accepts has them.
const EVERYWHERE: [u32; 3] = [0, 1, 4433];
/// Rounding, absolute values, signs, smallest and largest numbers, `mix`, `fma`, and the changes
/// between a number and its bits. All the others calculate a mathematical function.
const NOT_MATHEMATICAL: [std::ops::RangeInclusive<u32>; 6] =
    [1..=10, 37..=46, 50..=50, 51..=65, 73..=75, 79..=81];

/// ADR 0003: every card can do every size, with what all the cards have.
#[test]
fn every_size_runs_on_every_card() {
    let mut random = Random(36);
    let (known, mut found) = (Known::own(), vec![]);
    for operation in known.operations.values() {
        let programs = suited(operation, &mut random);
        let does = |k: &&Kernel| k.operation().name == operation.name;
        let mut everywhere = vec![];
        for kernel in known.kernels.iter().filter(does) {
            let mut works = programs.iter().flat_map(|p| kernel.works(p, 0));
            let Some(work) = works.next() else { continue };
            let more = asked(&work, &uses(kernel)).capabilities;
            let more: Vec<_> = more.iter().filter(|c| !EVERYWHERE.contains(c)).collect();
            if more.is_empty() {
                everywhere.push(kernel);
            } else {
                found.push(format!("`{}` asks for {more:?}", kernel.name));
            }
        }
        let runs = |p: &&Program| everywhere.iter().any(|k| !k.works(p, 0).is_empty());
        let runs = programs.iter().filter(runs).count();
        if runs == programs.len() {
            // Others can ask for more, because this operation runs without them.
            found.retain(|f| {
                !known
                    .kernels
                    .iter()
                    .filter(does)
                    .any(|k| f.starts_with(&format!("`{}`", k.name)))
            });
        } else {
            let all = programs.len();
            found.push(format!(
                "`{}`: {runs} sizes of {all} run everywhere",
                operation.name
            ));
        }
    }
    refuse("ADR 0003, sizes that some cards cannot do:", found);
}

/// ADR 0004: a kernel must not ask for an instruction that it does not use.
#[test]
fn a_kernel_needs_each_instruction_that_it_asks_for() {
    let mut random = Random(37);
    let (known, mut found) = (Known::own(), vec![]);
    for kernel in known.kernels.iter().filter(|k| !k.uses.is_empty()) {
        let programs = suited(kernel.operation(), &mut random);
        let mut works = programs.iter().flat_map(|p| kernel.works(p, 0));
        let work = works.next().expect("sizes that suit the kernel");
        let compiles = |features: &[&str]| {
            glsl::compile(&glsl::write(&known, &work, features).unwrap()).is_ok()
        };
        let all = uses(kernel);
        assert!(compiles(&all), "{}", kernel.name);
        for feature in &all {
            let others: Vec<&str> = all.iter().copied().filter(|f| f != feature).collect();
            if compiles(&others) {
                found.push(format!("`{}` does not use `{feature}`", kernel.name));
            }
        }
    }
    refuse("ADR 0004, instructions asked for nothing:", found);
}

/// ADR 0002: the mathematical functions that a kernel calls belong to Trognon.
#[test]
fn no_kernel_calls_a_mathematical_function_of_the_compiler() {
    let mut random = Random(38);
    let (known, mut found) = (Known::own(), vec![]);
    let mut look = |what: String, schedule: &Schedule, features: &[&str]| {
        for function in asked(schedule, features).functions {
            if !NOT_MATHEMATICAL.iter().any(|some| some.contains(&function)) {
                found.push(format!(
                    "{what} calls the function {function} of GLSL.std.450"
                ));
            }
        }
    };
    for kernel in &known.kernels {
        let programs = suited(kernel.operation(), &mut random);
        let mut works = programs.iter().flat_map(|p| kernel.works(p, 0));
        let work = works.next().expect("sizes that suit the kernel");
        look(format!("`{}`", kernel.name), &work, &uses(kernel));
    }
    // The three ways to write a formula: by four, one by one, and added.
    for function in ["exp", "log", "sqrt", "tanh"] {
        for (row, of) in [(256, "x"), (3, "x"), (256, "sum(x)")] {
            let made = of.replace('x', &format!("{function}(x)"));
            let text = format!("trognon program 1\ngive x half {row} x 4\nwant y = {made}");
            let program = known.read(&text).unwrap();
            for part in glsl::parts(&known, &program, &[]) {
                look(format!("the formula `{made}`"), &part.schedule, &[]);
            }
        }
    }
    refuse("ADR 0002, functions that are not those of Trognon:", found);
}
