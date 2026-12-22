//! The operations that programs can name and the kernels that do them. Some are those of Trognon,
//! and the others are added by the software that uses it (ADR 0041).

use crate::glsl::FEATURES;
use std::sync::{Arc, OnceLock};
use trognon_gen::{
    kernel::Kernel,
    mistake::{Mistake, MistakeKind, Place},
    operation::{self, Operation, Operations},
    program::Program,
};

/// The kernels of this backend. Each file says what its kernel does, then holds its code.
const KERNELS: [&str; 14] = [
    include_str!("../kernels/mix.kernel"),
    include_str!("../kernels/rms_norm.kernel"),
    include_str!("../kernels/rms_norm_groups.kernel"),
    include_str!("../kernels/short_convolution.kernel"),
    include_str!("../kernels/matrix_product.kernel"),
    include_str!("../kernels/matrix_product_plain.kernel"),
    include_str!("../kernels/choose.kernel"),
    include_str!("../kernels/choose_among.kernel"),
    include_str!("../kernels/chosen_attention.kernel"),
    include_str!("../kernels/chosen_product.kernel"),
    include_str!("../kernels/chosen_rows.kernel"),
    include_str!("../kernels/store.kernel"),
    include_str!("../kernels/store_packed.kernel"),
    include_str!("../kernels/linear_attention.kernel"),
];

/// Comes before the name of a kernel from outside, which can then be the same as the name of a
/// kernel of Trognon. Nobody outside sees the names of Trognon, so nobody could avoid them. The
/// names in the shader hold this prefix too, and no kernel of Trognon has a name that starts
/// with it.
const OUTSIDE: &str = "outside_";

#[derive(Clone)]
pub struct Known {
    pub operations: Operations,
    pub kernels: Vec<Kernel>,
}

impl Known {
    /// What Trognon has by itself.
    pub fn own() -> Arc<Known> {
        static READ: OnceLock<Arc<Known>> = OnceLock::new();
        let read = || {
            let operations = operation::read(&trognon_spec::OPERATIONS)
                .unwrap_or_else(|m| panic!("an operation: {m:?}"));
            let read = |text: &&str| {
                Kernel::parse(text, &operations)
                    .unwrap_or_else(|m| panic!("{m:?} in the kernel\n{text}"))
            };
            let kernels = KERNELS.iter().map(read).collect();
            Arc::new(Known {
                operations,
                kernels,
            })
        };
        READ.get_or_init(read).clone()
    }

    /// The same with an operation or a kernel from outside, whose text says which one it is.
    pub fn with(&self, text: &str) -> Result<Known, Mistake> {
        let mut known = self.clone();
        let lines = text.lines().map(|l| l.split('#').next().unwrap());
        let first = lines.enumerate().find(|l| !l.1.trim().is_empty());
        let word = first.and_then(|l| l.1.split_whitespace().nth(1));
        let is_operation = word == Some("operation");
        if !is_operation && word != Some("kernel") {
            let place = Place {
                line: first.map_or(1, |l| l.0 + 1),
                column: 1,
                length: first.map_or(0, |l| l.1.trim_end().chars().count()),
            };
            let expected = "`trognon operation 1` or `trognon kernel 1`".to_string();
            return Err(Mistake::new(text, place, MistakeKind::Expected(expected)));
        }
        if is_operation {
            let operation = Operation::parse(text)?;
            let name = operation.name.clone();
            if !name.contains('.') {
                return Err(at(text, "operation", &name, MistakeKind::NoPrefix));
            }
            if known.operations.contains_key(&name) {
                return Err(at(text, "operation", &name, MistakeKind::NameTaken));
            }
            known.operations.insert(name, Arc::new(operation));
            return Ok(known);
        }
        let kernel = Kernel::parse(text, &self.operations)?;
        if kernel.code.trim().is_empty() {
            return Err(at(text, "kernel", &kernel.name, MistakeKind::NoCode));
        }
        let has = |f: &&String| FEATURES.iter().any(|known| known.0 == **f);
        if let Some(name) = kernel.uses.iter().find(|f| !has(f)) {
            return Err(at(text, "uses", name, |name| MistakeKind::UnknownFeature {
                name,
                known: FEATURES.iter().map(|f| format!("`{}`", f.0)).collect(),
            }));
        }
        let name = format!("{OUTSIDE}{}", kernel.name);
        if known.kernel(&name).is_some() {
            return Err(at(text, "kernel", &kernel.name, MistakeKind::NameTaken));
        }
        known.kernels.push(kernel.renamed(name));
        Ok(known)
    }

    /// The same without these kernels from outside.
    pub fn without(&self, names: &[String]) -> Known {
        let mut known = self.clone();
        let refused = |k: &Kernel| outside(&k.name).is_some_and(|n| names.iter().any(|r| r == n));
        known.kernels.retain(|k| !refused(k));
        known
    }

    pub fn kernel(&self, name: &str) -> Option<&Kernel> {
        self.kernels.iter().find(|k| k.name == name)
    }

    /// Reads what someone wants calculated.
    pub fn read(&self, text: &str) -> Result<Program, Mistake> {
        Program::parse(text, &self.operations)
    }
}

/// The name that someone gave to a kernel from outside. Nothing for a kernel of Trognon.
pub fn outside(name: &str) -> Option<&str> {
    name.strip_prefix(OUTSIDE)
}

/// A mistake at a name, on the line that starts with this word.
fn at(text: &str, word: &str, name: &str, kind: impl Fn(String) -> MistakeKind) -> Mistake {
    let mut lines = text.lines().enumerate();
    let found = lines.find_map(|(i, line)| {
        let after = line.trim_start().strip_prefix(word)?;
        after.starts_with(char::is_whitespace).then_some(())?;
        let start = line.len() - after.len();
        let column = start + after.find(name)?;
        Some(Place {
            line: i + 1,
            column: line[..column].chars().count() + 1,
            length: name.chars().count(),
        })
    });
    Mistake::new(
        text,
        found.unwrap_or(operation::start()),
        kind(name.to_string()),
    )
}
