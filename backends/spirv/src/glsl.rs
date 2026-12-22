//! Turns a schedule into one shader in GLSL, and compiles it to SPIR-V.

use std::{fmt::Write, io, process::Command, sync::OnceLock};
use trognon_gen::{
    join,
    kernel::Kernel,
    operation::{self, Operations},
    program::Program,
    schedule::{Kind, Place, Schedule, Step, Value},
    text::Expression,
};

/// Threads of a group, which are also one team of the graphics card.
pub const THREADS: u32 = 64;

/// A loop of at most this many rounds is written out, round by round.
const WRITTEN_OUT: u32 = 16;

/// The kernels of this backend. Each file says what its kernel does, then holds its code.
const KERNELS: [&str; 5] = [
    include_str!("../kernels/mix.kernel"),
    include_str!("../kernels/rms_norm.kernel"),
    include_str!("../kernels/matrix_product.kernel"),
    include_str!("../kernels/matrix_product_plain.kernel"),
    include_str!("../kernels/linear_attention.kernel"),
];

/// The operations that programs can name.
pub fn operations() -> &'static Operations {
    static READ: OnceLock<Operations> = OnceLock::new();
    READ.get_or_init(|| {
        operation::read(&trognon_spec::OPERATIONS).unwrap_or_else(|m| panic!("an operation: {m:?}"))
    })
}

pub fn kernels() -> &'static [Kernel] {
    static READ: OnceLock<Vec<Kernel>> = OnceLock::new();
    READ.get_or_init(|| {
        let read = |text: &&str| Kernel::parse(text, operations());
        let read = |text| read(text).unwrap_or_else(|m| panic!("{m:?} in the kernel\n{text}"));
        KERNELS.iter().map(read).collect()
    })
}

/// Every way this backend has to calculate a program: each one is schedules that run in order.
pub fn variants(program: &Program) -> Vec<Vec<Schedule>> {
    let works = |o| kernels().iter().flat_map(|k| k.works(program, o)).collect();
    let works: Vec<_> = (0..program.operations.len()).map(works).collect();
    join::variants(program, &works)
}

#[derive(Debug)]
pub enum Refusal {
    /// No kernel has this source.
    UnknownSource(String),
    /// The compiler refused the kernel, for the reasons it gives.
    Compiler(String),
    /// The compiler `glslang` could not be run.
    NoCompiler(io::Error),
}

/// The language has names of its own, so those of the schedule get a prefix.
fn expression(expression: &Expression) -> String {
    expression
        .put(&|name| Some(Expression::Name(format!("i_{name}"))))
        .to_string()
}

fn number_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Single => "float",
        Kind::Half => "float16_t",
        Kind::Half4 => "f16vec4",
    }
}

fn indexes<'a>(steps: &'a [Step], found: &mut Vec<&'a str>) {
    for step in steps {
        if let Step::Each { index, steps, .. } = step {
            if !found.contains(&index.as_str()) {
                found.push(index);
            }
            indexes(steps, found);
        }
    }
}

fn body(steps: &[Step], code: &mut String) {
    for step in steps {
        match step {
            // These only serve to join.
            Step::Needs { .. } | Step::Gives(_) => {}
            Step::Wait => code.push_str("barrier();\n"),
            Step::Run {
                kernel,
                part,
                arguments,
            } => {
                let given: Vec<_> = arguments.iter().map(|a| expression(a)).collect();
                writeln!(code, "{kernel}_{part}({});", given.join(", ")).unwrap();
            }
            Step::Each {
                index,
                from,
                to,
                by,
                steps,
            } => {
                // Written out, each round knows its index, so what a thread keeps can sit in
                // registers. The compiler asks for a counter that belongs to the loop alone.
                let rounds = to.saturating_sub(*from).div_ceil(*by);
                let hint = if rounds <= WRITTEN_OUT {
                    "[[unroll]] "
                } else {
                    ""
                };
                writeln!(
                    code,
                    "{hint}for (uint n_{index} = 0; n_{index} < {rounds}; n_{index}++) {{"
                )
                .unwrap();
                writeln!(code, "i_{index} = {from} + n_{index} * {by};").unwrap();
                body(steps, code);
                code.push_str("}\n");
            }
        }
    }
}

/// The values in memory, in the order of the buffers the kernel takes.
pub fn buffers(schedule: &Schedule) -> Vec<&str> {
    let memory = schedule
        .values
        .iter()
        .filter(|v| matches!(v.place, Place::Memory { .. }));
    memory.map(|v| v.name.as_str()).collect()
}

pub fn write(schedule: &Schedule) -> Result<String, Refusal> {
    let schedule = &schedule.alone();
    let mut code = String::from(
        "#version 450
#extension GL_KHR_cooperative_matrix : require
#extension GL_KHR_memory_scope_semantics : require
#extension GL_EXT_shader_explicit_arithmetic_types_float16 : require
#extension GL_EXT_shader_16bit_storage : require
#extension GL_EXT_control_flow_attributes : require
#extension GL_KHR_shader_subgroup_arithmetic : require
",
    );
    writeln!(code, "layout(local_size_x = {THREADS}) in;").unwrap();
    let mut binding = 0;
    for Value {
        name,
        place,
        kind,
        row,
    } in &schedule.values
    {
        let kind_name = number_type(*kind);
        match place {
            Place::Memory { .. } => {
                // Knowing what never changes, the compiler groups its reads instead of waiting for each.
                let only_read = if schedule.links.iter().any(|l| l.value == *name && l.changes) {
                    ""
                } else {
                    "readonly "
                };

                writeln!(code, "layout(set = 0, binding = {binding}) restrict {only_read}buffer Memory{binding} {{ {kind_name} v_{name}[]; }};").unwrap();
                binding += 1;
            }
            Place::Own => {
                writeln!(
                    code,
                    "{kind_name} v_{name}[{}];",
                    row / kind.together() / THREADS
                )
                .unwrap();
            }
            Place::Here { rows } => {
                writeln!(
                    code,
                    "shared {kind_name} v_{name}[{}];",
                    rows * row / kind.together()
                )
                .unwrap();
            }
        }
    }
    let mut names: Vec<&str> = schedule.groups.iter().map(|g| g.0.as_str()).collect();
    indexes(&schedule.steps, &mut names);
    for name in &names {
        writeln!(code, "uint i_{name};").unwrap();
    }
    for link in &schedule.links {
        let value = schedule
            .values
            .iter()
            .find(|v| v.name == link.value)
            .unwrap();
        let together = value.kind.together();
        let port = format!("{}_{}", link.kernel, link.port);
        let taken: Vec<_> = link.indexes.iter().map(|i| format!("uint i_{i}")).collect();
        let (row, column) = (expression(&link.at_row), expression(&link.at_column));
        // The threads share the packs of an own value in turn, so each one finds its own
        // part of a row at the same place, whatever its number.
        let own = value.place == Place::Own;
        let (row, together) = if own {
            ("0".to_string(), together * THREADS)
        } else {
            (row, together)
        };
        let step = value.row / together;
        writeln!(code, "#define {port}_array v_{}", value.name).unwrap();
        writeln!(code, "#define {port}_row {step}").unwrap();
        writeln!(
            code,
            "uint {port}_at({}) {{ return ({row}) * {step} + ({column}) / {together}; }}",
            taken.join(", ")
        )
        .unwrap();
        // Four numbers further, `packs` times. The compiler cannot simplify the division of
        // an index that differs between threads, so that part of the index stays out of it.
        let given: Vec<_> = link.indexes.iter().map(|i| format!("i_{i}")).collect();
        writeln!(
            code,
            "uint {port}_after({}, uint packs) {{ return {port}_at({}) + {}; }}",
            taken.join(", "),
            given.join(", "),
            if own { "0" } else { "packs" }
        )
        .unwrap();
    }
    for kernel in &schedule.kernels {
        let known = kernels().iter().find(|k| k.name == kernel.source);
        let code_of_kernel = &known
            .ok_or_else(|| Refusal::UnknownSource(kernel.source.clone()))?
            .code;
        for (setting, value) in &kernel.settings {
            writeln!(code, "#define {}_{setting} {value}", kernel.name).unwrap();
        }
        code.push_str(&code_of_kernel.replace('$', &format!("{}_", kernel.name)));
    }
    code.push_str("void main() {\n");
    for ((name, _), axis) in schedule.groups.iter().zip(["x", "y", "z"]) {
        writeln!(code, "i_{name} = gl_WorkGroupID.{axis};").unwrap();
    }
    body(&schedule.steps, &mut code);
    code.push_str("}\n");
    Ok(code)
}

/// The bytes each group keeps for itself.
pub fn group_memory(schedule: &Schedule) -> u32 {
    let here = schedule.values.iter().filter_map(|v| match v.place {
        Place::Here { rows } => Some(rows * v.row * v.kind.bytes()),
        _ => None,
    });
    here.sum()
}

/// How many groups run along each axis.
pub fn groups(schedule: &Schedule) -> [u32; 3] {
    let mut groups = [1; 3];
    for (count, (_, wanted)) in groups.iter_mut().zip(&schedule.groups) {
        *count = *wanted;
    }
    groups
}

/// The compiler and its version, or nothing when it cannot be run.
pub fn compiler() -> Option<String> {
    let run = Command::new("glslang").arg("--version").output().ok()?;
    let text = String::from_utf8(run.stdout).ok()?;
    text.lines().next().map(str::to_string)
}

/// Gives SPIR-V, as the bytes of a file.
pub fn compile(glsl: &str) -> Result<Vec<u8>, Refusal> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("trognon-{}-{number}", std::process::id()));
    let (source, target) = (base.with_extension("comp"), base.with_extension("spv"));
    std::fs::write(&source, glsl).map_err(Refusal::NoCompiler)?;
    let run = Command::new("glslang")
        .args(["--target-env", "vulkan1.3", "-V", "-o"])
        .args([&target, &source])
        .output();
    let code = std::fs::read(&target);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_file(&target);
    let run = run.map_err(Refusal::NoCompiler)?;
    if !run.status.success() {
        return Err(Refusal::Compiler(
            String::from_utf8_lossy(&run.stdout).into_owned(),
        ));
    }
    code.map_err(Refusal::NoCompiler)
}

pub fn words(spirv: &[u8]) -> Vec<u32> {
    let words = spirv.chunks_exact(4);
    words
        .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
        .collect()
}
