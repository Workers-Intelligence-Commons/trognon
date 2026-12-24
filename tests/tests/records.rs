//! What the records of `docs/adr` ask of the kernels of every backend.

mod common;
use common::{ON_THE_HARDWARE, programs_of_models, root};
use std::collections::BTreeSet;
use trognon_gen::{kernel::Kernel, operation::Role, schedule::Step};
use trognon_tests::{
    Random, backends,
    draw::{draw, suited},
    on_every_machine_that_says_times, operations, refuse,
};

/// A backend that is not in the list would pass none of these tests.
#[test]
fn every_backend_is_in_the_list() {
    let listed: BTreeSet<String> = backends().iter().map(|b| b.folder().to_string()).collect();
    let folders = std::fs::read_dir(root().join("backends")).unwrap();
    let folders = folders.map(|f| f.unwrap().path());
    // The folder of a backend that nobody has written holds no code.
    let written = folders.filter(|f| f.is_dir() && f.join("Cargo.toml").exists());
    let written: BTreeSet<String> = written
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        written, listed,
        "each folder of `backends` with code has to be in `backends`, in `tests/src/lib.rs`"
    );
}

/// ADR 0049: software applies each operation with a function of its own.
#[test]
fn every_operation_has_a_function() {
    let header = std::fs::read_to_string(root().join("include/trognon.h")).unwrap();
    let mut found = vec![];
    for (name, operation) in operations() {
        let ports = operation.ports.iter().filter(|p| p.role != Role::Gives);
        let numbers = operation.numbers.iter().map(|n| &n.0);
        let takes: Vec<&String> = ports.map(|p| &p.name).chain(numbers).collect();
        // The names that come before a comma or the end. The examples also call the function.
        let last = |p: &str| p.split_whitespace().last().unwrap_or_default().to_string();
        let call = format!(" trognon_{name}(");
        let mut calls = header.split(&call).skip(1);
        let is_declared = calls.any(|after| {
            let inside = after.split(')').next().unwrap();
            inside
                .split(',')
                .map(last)
                .eq(takes.iter().copied().cloned())
        });
        if !is_declared {
            found.push(format!(
                "`include/trognon.h` needs a function `trognon_{name}` that takes {takes:?}"
            ));
        }
    }
    refuse("ADR 0049, operations without their function:", found);
}

/// ADR 0048: another way to calculate is a setting, unless it uses what some hardware does not
/// have.
#[test]
fn an_operation_has_one_kernel_for_the_same_hardware() {
    let needs = |k: &Kernel| k.uses.iter().cloned().collect::<BTreeSet<_>>();
    let mut found = vec![];
    for backend in backends() {
        let kernels = backend.kernels();
        for (i, kernel) in kernels.iter().enumerate() {
            let name = &kernel.operation().name;
            for other in &kernels[..i] {
                if other.operation().name == *name && needs(other) == needs(kernel) {
                    found.push(format!(
                        "in `{}`, `{}` and `{}` both do `{name}` on the same hardware. Make one of \
                         them a setting of the other",
                        backend.folder(),
                        other.name,
                        kernel.name
                    ));
                }
            }
        }
    }
    refuse("ADR 0048, operations with two kernels:", found);
}

/// ADR 0004: a kernel that is not the fastest in any program must be removed.
#[test]
fn every_kernel_is_chosen_for_a_model() {
    let _alone = ON_THE_HARDWARE.lock();
    let mut found = vec![];
    on_every_machine_that_says_times(|backend, machine| {
        let kernels = machine.kernels().into_iter();
        let mut useless: BTreeSet<_> = kernels.map(|k| k.name).collect();
        for (_, program) in programs_of_models() {
            if useless.is_empty() {
                break;
            }
            for (part, _) in machine.chosen(&program) {
                for kernel in &part.schedule.kernels {
                    useless.remove(&kernel.source);
                }
            }
        }
        let useless = useless.iter();
        found.extend(useless.map(|name| format!("`{name}` in `{}`", backend.folder())));
    });
    assert!(
        found.is_empty(),
        "ADR 0004: no program of the repository uses these kernels on this machine: {found:?}. \
         Remove them, or add the program of a model that needs them"
    );
}

/// Trognon ignores a new file that nobody added to the list, and nothing else would say so.
#[test]
fn every_kernel_in_the_folders_is_known() {
    let operations = operations();
    for backend in backends() {
        let folder = root()
            .join("backends")
            .join(backend.folder())
            .join("kernels");
        let kernels = backend.kernels();
        let known: BTreeSet<String> = kernels.iter().map(|k| format!("{k:?}")).collect();
        let files = std::fs::read_dir(folder).unwrap();
        let paths: Vec<_> = files.map(|f| f.unwrap().path()).collect();
        assert_eq!(paths.len(), known.len(), "in `{}`", backend.folder());
        for path in paths {
            let text = std::fs::read_to_string(&path).unwrap();
            let kernel = Kernel::parse(&text, &operations).unwrap();
            assert!(known.contains(&format!("{kernel:?}")), "{path:?}");
        }
    }
}

fn steps<'a>(all: &'a [Step], see: &mut impl FnMut(&'a Step)) {
    for step in all {
        see(step);
        if let Step::Each { steps: inside, .. } = step {
            steps(inside, see);
        }
    }
}

/// ADR 0031: each kernel says which piece of its inputs it needs and which piece it gives.
#[test]
fn every_kernel_describes_every_value() {
    let mut random = Random(34);
    let (operations, mut found) = (operations(), vec![]);
    for backend in backends() {
        let kernels = backend.kernels();
        let of = backend.folder();
        for operation in operations.values() {
            let mut left: BTreeSet<&str> = kernels
                .iter()
                .filter(|k| k.operation().name == operation.name)
                .map(|k| k.name.as_str())
                .collect();
            for program in suited(operation, &mut random) {
                for kernel in &kernels {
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
                                "in `{of}`, `{}` does not say what it needs of `{name}`",
                                kernel.name
                            ));
                        }
                        if port.role != Role::Takes && !gives.contains(name) {
                            found.push(format!(
                                "in `{of}`, `{}` does not say what it gives of `{name}`",
                                kernel.name
                            ));
                        }
                    }
                }
            }
            let never = left
                .iter()
                .map(|n| format!("in `{of}`, `{n}` suits none of the sizes that were drawn"));
            found.extend(never);
        }
    }
    refuse("ADR 0031, values that a kernel does not describe:", found);
}

/// ADR 0003: an operation is part of Trognon only once it runs, whatever sizes it accepts.
#[test]
fn a_kernel_exists_for_every_size_that_an_operation_accepts() {
    let mut random = Random(35);
    let (operations, mut found) = (operations(), vec![]);
    for backend in backends() {
        let kernels = backend.kernels();
        for operation in operations.values() {
            let sizes = [1, 2, 3, 5, 7, 16, 31, 64, 100, 128, 256, 300, 512];
            let mut refused = vec![];
            for _ in 0..200 {
                let (text, program) = draw(operation, &mut random, &sizes);
                if kernels.iter().all(|k| k.works(&program, 0).is_empty()) {
                    refused.push(text);
                }
            }
            refused.sort_by_key(String::len);
            if let Some(text) = refused.first() {
                let given = text.lines().filter_map(|l| l.strip_prefix("give "));
                let given: Vec<_> = given.collect();
                found.push(format!(
                    "in `{}`, `{}`: {} of 200, for example {}",
                    backend.folder(),
                    operation.name,
                    refused.len(),
                    given.join(", ")
                ));
            }
        }
    }
    refuse("ADR 0003, sizes without a kernel:", found);
}
