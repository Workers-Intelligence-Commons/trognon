//! What the records of `docs/adr` ask of the operations.
//!
//! These tests look at what an operation does, by running its reference on sizes and numbers drawn
//! at random, and never at what its name or its text says of it. There is no list of exceptions.

use std::{collections::BTreeSet, sync::LazyLock};
use trognon_gen::{
    operation::{Operation, Operations, Role},
    program::Program,
    schedule::Kind,
};
use trognon_tests::{
    Random,
    draw::{draw, numbers},
    read,
    reference::reference,
    refuse,
};

/// The numbers of each result.
fn results(program: &Program, given: &[Vec<f32>]) -> Vec<Vec<f64>> {
    let all = reference(program, given, |_, x| x);
    program.results.iter().map(|r| all[*r].clone()).collect()
}

fn operations() -> impl Iterator<Item = &'static Operation> {
    static ALL: LazyLock<Operations> = LazyLock::new(trognon_tests::operations);
    ALL.values().map(|o| &**o)
}

/// Trognon ignores a new file that nobody added to the list, and nothing else would say so.
#[test]
fn every_operation_in_the_folder_is_known() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../spec/operations");
    for file in std::fs::read_dir(folder).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(trognon_spec::OPERATIONS.contains(&&text[..]), "{text}");
    }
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
            let Ok(same) = read(&text) else {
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
