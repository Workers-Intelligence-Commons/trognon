//! What the records of `docs/adr` ask of the kernels of every backend.

mod common;
use common::{Folder, ON_THE_HARDWARE, programs_of_models, root};
use std::collections::BTreeSet;
use trognon_gen::kernel::Kernel;
use trognon_tests::backends;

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
    assert!(found.is_empty(), "ADR 0048:\n  {}", found.join("\n  "));
}

/// ADR 0004: a kernel that is not the fastest in any program must be removed.
#[test]
fn every_kernel_is_chosen_for_a_model() {
    let _alone = ON_THE_HARDWARE.lock();
    let mut found = vec![];
    for backend in backends() {
        let folder = Folder::new(backend.folder());
        let Some(machine) = backend.open(&folder.0) else {
            continue;
        };
        let kernels = backend.kernels();
        let able = kernels.iter().filter(|k| machine.has_what_it_uses(k));
        let mut useless: BTreeSet<_> = able.map(|k| k.name.clone()).collect();
        for (_, program) in programs_of_models() {
            if useless.is_empty() {
                break;
            }
            for schedule in machine.chosen(&program) {
                for kernel in &schedule.kernels {
                    useless.remove(&kernel.source);
                }
            }
        }
        let useless = useless.iter();
        found.extend(useless.map(|name| format!("`{name}` in `{}`", backend.folder())));
    }
    assert!(
        found.is_empty(),
        "ADR 0004: no program of the repository uses these kernels on this machine: {found:?}. \
         Remove them, or add the program of a model that needs them"
    );
}
