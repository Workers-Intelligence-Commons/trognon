//! What the records of `docs/adr` ask of the operations and of the kernels. These tests need no
//! graphics card.
//!
//! They look at what an operation does, by running its reference on sizes and numbers drawn at
//! random, and never at what its name or its text says of it. There is no list of exceptions.

mod common;
use common::{
    Random,
    draw::{draw, numbers},
    reference::reference,
};
use std::collections::BTreeSet;
use trognon_gen::{
    kernel::Kernel,
    operation::{Operation, Role},
    program::Program,
    schedule::{Kind, Schedule, Step},
};
use trognon_vulkan::{glsl, known::Known};

/// The numbers of each result.
fn results(program: &Program, given: &[Vec<f32>]) -> Vec<Vec<f64>> {
    let all = reference(program, given, |_, x| x);
    program.results.iter().map(|r| all[*r].clone()).collect()
}

fn operations() -> impl Iterator<Item = &'static Operation> {
    let known: &'static Known = Box::leak(Box::new((*Known::own()).clone()));
    known.operations.values().map(|o| &**o)
}

const SMALL: [u32; 9] = [1, 2, 3, 4, 5, 6, 8, 16, 32];

fn is_small(program: &Program) -> bool {
    let of = |id: &usize| program.values[*id].row * program.values[*id].rows;
    program.given.iter().map(of).sum::<u32>() < 400
}

/// Small programs of one operation, each with its text.
fn small(operation: &Operation, random: &mut Random, count: usize) -> Vec<(String, Program)> {
    let drawn = std::iter::repeat_with(|| draw(operation, random, &SMALL));
    drawn.filter(|(_, p)| is_small(p)).take(count).collect()
}

fn refuse(record: &str, mut found: Vec<String>) {
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "{record}\n  {}\n", found.join("\n  "));
}

/// ADR 0029: reading or writing at another place is a view, which every operation can have.
///
/// The numbers that count for the result are found by changing each one. When a whole number is a
/// limit, a larger limit only adds some. When it is a place, another place makes other numbers
/// count.
#[test]
fn no_operation_is_told_where_to_read_or_write() {
    let mut random = Random(31);
    let mut found = vec![];
    for operation in operations() {
        for (_, program) in small(operation, &mut random, 12) {
            let given = numbers(&program, &mut random);
            for (port, id) in program.given.iter().enumerate() {
                let Some(below) = program.values[*id].below else {
                    continue;
                };
                let mut sets: Vec<BTreeSet<(usize, usize)>> = vec![];
                for limit in 0..below.min(6) {
                    let mut given = given.clone();
                    given[port].fill(limit as f32);
                    let before = results(&program, &given);
                    // Nothing can be said of a case that the operation does not accept.
                    if before.iter().flatten().any(|x| x.is_nan()) {
                        continue;
                    }
                    let mut set = BTreeSet::new();
                    for value in 0..given.len() {
                        if program.values[program.given[value]].below.is_some() {
                            continue;
                        }
                        for at in 0..given[value].len() {
                            let kept = given[value][at];
                            let counts = [100.0, -100.0].iter().any(|other| {
                                given[value][at] = *other;
                                results(&program, &given) != before
                            });
                            given[value][at] = kept;
                            if counts {
                                set.insert((value, at));
                            }
                        }
                    }
                    sets.push(set);
                }
                let nested = |a: &BTreeSet<_>, b: &BTreeSet<_>| a.is_subset(b) || b.is_subset(a);
                if sets.iter().any(|a| sets.iter().any(|b| !nested(a, b))) {
                    let name = &program.values[*id].name;
                    found.push(format!("`{}`: `{name}` says a place", operation.name));
                }
            }
        }
    }
    refuse("ADR 0029, places that are not views:", found);
}

/// ADR 0029 and ADR 0040: moving numbers is a view, and needs neither an operation nor a kernel.
#[test]
fn every_operation_calculates_something() {
    let mut random = Random(32);
    let mut found = vec![];
    for operation in operations() {
        let only_moves = small(operation, &mut random, 6).iter().all(|(_, program)| {
            let given = numbers(program, &mut random);
            let known: BTreeSet<u64> = given
                .iter()
                .flatten()
                .map(|x| (*x as f64).to_bits())
                .collect();
            let is_whole = |r: &usize| program.values[*r].kind == Kind::Whole;
            !program.results.iter().any(is_whole)
                && results(program, &given)
                    .iter()
                    .flatten()
                    .all(|x| known.contains(&x.to_bits()))
        });
        if only_moves {
            found.push(format!("`{}` only moves numbers", operation.name));
        }
    }
    refuse(
        "ADR 0029 and 0040, operations that calculate nothing:",
        found,
    );
}

/// Every way to give the values of one operation to another one.
fn matches(from: &[Kind], to: &[Kind]) -> Vec<Vec<Option<usize>>> {
    let Some((kind, rest)) = to.split_first() else {
        return vec![vec![]];
    };
    let mut all = vec![];
    for others in matches(from, rest) {
        let free = (0..from.len()).filter(|i| from[*i] == *kind && !others.contains(&Some(*i)));
        for choice in free.map(Some).chain([None]) {
            all.push([&[choice], &others[..]].concat());
        }
    }
    all.retain(|m| {
        m.iter().filter(|x| x.is_none()).count() <= to.len().saturating_sub(from.len()) + 1
    });
    all
}

/// Whether `other` gives the results of this program when what it takes besides is as simple as
/// possible: all zeros, all ones, or the largest whole number.
fn does_the_same(program: &Program, given: &[Vec<f32>], other: &Operation) -> bool {
    let kinds: Vec<Kind> = program
        .given
        .iter()
        .map(|id| program.values[*id].kind)
        .collect();
    let takes: Vec<_> = other
        .ports
        .iter()
        .filter(|p| p.role != Role::Gives)
        .collect();
    let to: Vec<Kind> = takes.iter().map(|p| p.kind).collect();
    let sorted = |program: &Program, given: &[Vec<f32>]| -> Vec<Vec<Vec<u64>>> {
        let rows = |(id, all): (&usize, Vec<f64>)| {
            let rows = all.chunks(program.values[*id].row as usize);
            let bits = rows.map(|row| {
                let mut row: Vec<u64> = row.iter().map(|x| (x + 0.0).to_bits()).collect();
                row.sort();
                row
            });
            bits.collect()
        };
        program
            .results
            .iter()
            .zip(results(program, given))
            .map(rows)
            .collect()
    };
    let wanted = sorted(program, given);
    let mut dims: BTreeSet<u32> = [1].into();
    for value in &program.values {
        dims.extend([value.row, value.rows]);
    }
    dims.extend(
        program.operations[0]
            .sizes
            .values()
            .filter_map(|s| s.parse::<u32>().ok()),
    );
    let dims: Vec<u32> = dims.into_iter().filter(|d| *d > 0).collect();
    for matched in matches(&kinds, &to) {
        // Everything that the first one takes has to go somewhere.
        if matched.iter().flatten().count() != given.len() {
            continue;
        }
        let extra: Vec<usize> = (0..to.len()).filter(|i| matched[*i].is_none()).collect();
        if extra.len() > 1 {
            continue;
        }
        let shapes: Vec<[u32; 3]> = match extra[..] {
            [] => vec![[0; 3]],
            _ => {
                let pairs = dims.iter().flat_map(|a| dims.iter().map(move |b| (*a, *b)));
                pairs
                    .flat_map(|(a, b)| dims.iter().flat_map(move |c| [[a, b, *c], [a, b, c + 1]]))
                    .collect()
            }
        };
        let mut settings: Vec<String> = vec![String::new()];
        for (name, _) in &other.numbers {
            let with = |s: &String| -> Vec<String> {
                dims.iter().map(|d| format!("{s}, {name} = {d}")).collect()
            };
            settings = settings.iter().flat_map(with).collect();
        }
        for (shape, setting) in shapes
            .iter()
            .flat_map(|s| settings.iter().map(move |t| (s, t)))
        {
            let mut text = "trognon program 1\n".to_string();
            for (port, from) in takes.iter().zip(&matched) {
                let (row, rows, below) = match from {
                    Some(i) => {
                        let value = &program.values[program.given[*i]];
                        (value.row, value.rows, value.below)
                    }
                    None => (shape[0], shape[1], port.below.as_ref().map(|_| shape[2])),
                };
                text += &format!("give {} {} {row} x {rows}", port.name, port.kind.name());
                text += &below.map_or(String::new(), |b| format!(" below {b}"));
                text += "\n";
            }
            let named = |role| other.with(role).map(|p| p.1.name.clone());
            let made: Vec<_> = named(Role::Gives).chain(named(Role::Changes)).collect();
            let taken: Vec<_> = takes.iter().map(|p| p.name.clone()).collect();
            text += &format!(
                "want {} = {}({}{setting})",
                made.join(", "),
                other.name,
                taken.join(", ")
            );
            let Ok(same) = Known::own().read(&text) else {
                continue;
            };
            let sizes = |p: &Program| -> Vec<_> {
                let of = |r: &usize| (p.values[*r].kind, p.values[*r].row, p.values[*r].rows);
                p.results.iter().map(of).collect()
            };
            if sizes(&same) != sizes(program) {
                continue;
            }
            for fill in [0, 1, u32::MAX] {
                let numbers: Vec<Vec<f32>> = matched
                    .iter()
                    .enumerate()
                    .map(|(port, from)| match from {
                        Some(i) => given[*i].clone(),
                        None => {
                            let largest = to[port] == Kind::Whole;
                            let fill = if largest {
                                fill.min(shape[2] - 1)
                            } else {
                                fill.min(1)
                            };
                            vec![fill as f32; (shape[0] * shape[1]) as usize]
                        }
                    })
                    .collect();
                if sorted(&same, &numbers) == wanted {
                    return true;
                }
            }
        }
    }
    false
}

/// ADR 0029: an operation enters only when those already there cannot express it.
#[test]
fn no_operation_is_a_case_of_another_one() {
    let mut random = Random(33);
    let mut found = vec![];
    for operation in operations() {
        // Sizes of 1 make many operations look alike.
        let many = |p: &Program| {
            let large = |r: &usize| p.values[*r].row > 1 && p.values[*r].rows > 1;
            p.results.iter().all(large)
        };
        let drawn = small(operation, &mut random, 200);
        let programs: Vec<_> = drawn.into_iter().filter(|p| many(&p.1)).take(4).collect();
        assert_eq!(programs.len(), 4, "`{}` has too few sizes", operation.name);
        let given: Vec<_> = programs
            .iter()
            .map(|p| numbers(&p.1, &mut random))
            .collect();
        for other in super_operations(operation) {
            let mut cases = programs.iter().zip(&given);
            if cases.all(|((_, program), given)| does_the_same(program, given, other)) {
                found.push(format!(
                    "`{}` is a case of `{}`",
                    operation.name, other.name
                ));
            }
        }
    }
    refuse("ADR 0029, operations that another one can do:", found);
}

fn super_operations(operation: &Operation) -> impl Iterator<Item = &'static Operation> {
    let name = operation.name.clone();
    operations().filter(move |o| o.name != name)
}

fn steps<'a>(all: &'a [Step], see: &mut impl FnMut(&'a Step)) {
    for step in all {
        see(step);
        if let Step::Each { steps: inside, .. } = step {
            steps(inside, see);
        }
    }
}

/// Sizes that the kernels of an operation accept.
fn suited(operation: &Operation, random: &mut Random) -> Vec<Program> {
    let sizes = [1, 2, 3, 4, 16, 32, 64, 128, 256, 512];
    let drawn = std::iter::repeat_with(|| draw(operation, random, &sizes).1).take(3000);
    drawn.collect()
}

/// ADR 0031: each kernel says which piece of its inputs it needs and which piece it gives.
#[test]
fn every_kernel_describes_every_value() {
    let mut random = Random(34);
    let (known, mut found) = (Known::own(), vec![]);
    for operation in operations() {
        let mut left: BTreeSet<&str> = known
            .kernels
            .iter()
            .filter(|k| k.operation().name == operation.name)
            .map(|k| k.name.as_str())
            .collect();
        for program in suited(operation, &mut random) {
            for kernel in &known.kernels {
                if !left.contains(kernel.name.as_str()) {
                    continue;
                }
                let works = kernel.works(&program, 0);
                let Some(work) = works.first() else { continue };
                left.remove(kernel.name.as_str());
                let (mut needs, mut gives) = (BTreeSet::new(), BTreeSet::new());
                steps(&work.steps, &mut |step| match step {
                    Step::Needs { piece, .. } => drop(needs.insert(piece.value.clone())),
                    Step::Gives(piece) => drop(gives.insert(piece.value.clone())),
                    _ => {}
                });
                for (id, port) in program.operations[0].values.iter().zip(&operation.ports) {
                    let name = &program.values[*id].name;
                    if port.role != Role::Gives && !needs.contains(name) {
                        found.push(format!(
                            "`{}` does not say what it needs of `{name}`",
                            kernel.name
                        ));
                    }
                    if port.role != Role::Takes && !gives.contains(name) {
                        found.push(format!(
                            "`{}` does not say what it gives of `{name}`",
                            kernel.name
                        ));
                    }
                }
            }
        }
        let never = left
            .iter()
            .map(|n| format!("`{n}` suits none of the sizes that were drawn"));
        found.extend(never);
    }
    refuse("ADR 0031, values that a kernel does not describe:", found);
}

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
    for operation in operations() {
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

/// ADR 0003: an operation is part of Trognon only once it runs, whatever sizes it accepts.
#[test]
fn a_kernel_exists_for_every_size_that_an_operation_accepts() {
    let mut random = Random(35);
    let (known, mut found) = (Known::own(), vec![]);
    for operation in operations() {
        let sizes = [1, 2, 3, 5, 7, 16, 31, 64, 100, 128, 256, 300, 512];
        let mut refused = vec![];
        for _ in 0..200 {
            let (text, program) = draw(operation, &mut random, &sizes);
            if known
                .kernels
                .iter()
                .all(|k| k.works(&program, 0).is_empty())
            {
                refused.push(text);
            }
        }
        refused.sort_by_key(String::len);
        if let Some(text) = refused.first() {
            let given = text.lines().filter_map(|l| l.strip_prefix("give "));
            let given: Vec<_> = given.collect();
            found.push(format!(
                "`{}`: {} of 200, for example {}",
                operation.name,
                refused.len(),
                given.join(", ")
            ));
        }
    }
    refuse("ADR 0003, sizes without a kernel:", found);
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
