//! Turns a schedule into one shader in GLSL, and compiles it to SPIR-V.

use crate::{
    access,
    known::{self, Known},
};
use std::{fmt::Write, io, process::Command};
use trognon_gen::{
    formula::{self, Formula, Function, Sign, Written},
    kernel::Kernel,
    parts::{self, Part},
    program::Program,
    schedule::{self, Place, Schedule, Step},
};

/// Threads of a group.
pub const THREADS: u32 = 64;

/// A loop of at most this many rounds is written out, round by round.
const WRITTEN_OUT: u32 = 16;

/// When a kernel is copied more often than this, the loops that it marks with `$long` are never
/// written out. Some drivers write out long loops by themselves, and with many copies such a
/// driver takes minutes or never ends.
const FEW_COPIES: u32 = 4;

/// What only some cards have. The kernels name the ones that they need.
pub const FEATURES: [&str; 3] = [
    // Instructions that multiply matrices of 16 by 16 numbers, by a team of all the threads.
    MATRICES,
    // The threads of a group can be one team, which adds with instructions of its own.
    TEAMS, // Calculations on numbers of 16 bits.
    HALVES,
];
pub const MATRICES: &str = "cooperative_matrices";
pub const TEAMS: &str = "teams";
pub const HALVES: &str = "halves";

const WITH_MATRICES: &str = "#extension GL_KHR_cooperative_matrix : require
#extension GL_KHR_memory_scope_semantics : require
";

const WITH_TEAMS: &str = "#extension GL_KHR_shader_subgroup_arithmetic : require
#extension GL_KHR_shader_subgroup_clustered : require
#define trognon_add(x, count) subgroupClusteredAdd(x, count)
#define trognon_add_before(x) subgroupExclusiveAdd(x)
";

/// The same additions through the memory of the group, for every card.
const WITHOUT_TEAMS: &str = "shared vec4 trognon_numbers[gl_WorkGroupSize.x];
shared uint trognon_wholes[gl_WorkGroupSize.x];
vec4 trognon_add(vec4 x, uint count) {
    uint me = gl_LocalInvocationIndex;
    trognon_numbers[me] = x;
    barrier();
    vec4 sum = vec4(0.0);
    for (uint i = 0; i < count; i++) sum += trognon_numbers[me / count * count + i];
    barrier();
    return sum;
}
float trognon_add(float x, uint count) { return trognon_add(vec4(x, 0.0, 0.0, 0.0), count).x; }
uint trognon_add_from(uint x, uint from, uint to) {
    trognon_wholes[gl_LocalInvocationIndex] = x;
    barrier();
    uint sum = 0;
    for (uint i = from; i < to; i++) sum += trognon_wholes[i];
    barrier();
    return sum;
}
uint trognon_add(uint x, uint count) {
    uint from = gl_LocalInvocationIndex / count * count;
    return trognon_add_from(x, from, from + count);
}
uint trognon_add_before(uint x) { return trognon_add_from(x, 0, gl_LocalInvocationIndex); }
";

/// Everything that a card with these features can do in a program, by one kernel or by a few joined.
pub fn parts(known: &Known, program: &Program, features: &[&str]) -> Vec<Part> {
    let able = |k: &&Kernel| k.uses.iter().all(|f| features.contains(&f.as_str()));
    let works = |o| {
        let able = known.kernels.iter().filter(able);
        let written = able.flat_map(|k| k.works(program, o));
        written.chain(formula::work(program, o)).collect()
    };
    let works: Vec<_> = (0..program.operations.len()).map(works).collect();
    parts::parts(program, &works)
}

#[derive(Debug)]
pub enum Refusal {
    /// No kernel has this source.
    UnknownSource(String),
    /// The compiler refused this shader, for the reasons it gives.
    Compiler { source: String, said: String },
    /// The compiler `glslang` could not be run.
    NoCompiler(io::Error),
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

/// Rounds of a loop.
fn rounds(from: u32, to: u32, by: u32) -> u32 {
    to.saturating_sub(from).div_ceil(by)
}

/// How many times the code of a kernel is copied once the loops are written out.
fn copies(steps: &[Step], name: &str) -> u32 {
    let copied = |step: &Step| match step {
        Step::Run { kernel, .. } => (kernel == name) as u32,
        Step::Each {
            from,
            to,
            by,
            steps,
            ..
        } => match rounds(*from, *to, *by) {
            rounds @ ..=WRITTEN_OUT => rounds * copies(steps, name),
            _ => copies(steps, name),
        },
        _ => 0,
    };
    steps.iter().map(copied).sum()
}

fn body(schedule: &Schedule, steps: &[Step], code: &mut String) {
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
                let given = arguments.iter();
                let given: Vec<_> = given.map(|a| access::expression(schedule, a)).collect();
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
                let rounds = rounds(*from, *to, *by);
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
                body(schedule, steps, code);
                code.push_str("}\n");
            }
        }
    }
}

/// The values in memory, in the order of the buffers the shader takes.
pub fn buffers(schedule: &Schedule) -> Vec<&str> {
    let memory = schedule
        .values
        .iter()
        .filter(|v| matches!(v.place, Place::Memory { .. }));
    memory.map(|v| v.name.as_str()).collect()
}

/// The mathematical functions that kernels and formulas call.
const MATH: &str = include_str!("math.glsl");

/// The formula in the language of the card, where `kind` is one number or four.
fn formula_code(formula: &Written, kind: &str) -> String {
    let of = |f: &Written| formula_code(f, kind);
    match formula {
        // Every number of the language of formulas is also one of this language, with a point.
        Formula::Number(n) if n.contains('.') => format!("{kind}({n})"),
        Formula::Number(n) => format!("{kind}({n}.0)"),
        Formula::Value(i) => format!("in_{i}"),
        Formula::Pair(a, sign, b) => {
            let (a, b) = (of(a), of(b));
            match sign {
                Sign::Plus => format!("({a} + {b})"),
                Sign::Minus => format!("({a} - {b})"),
                Sign::Times => format!("({a} * {b})"),
                Sign::Over => format!("({a} / {b})"),
                Sign::Largest => format!("max({a}, {b})"),
            }
        }
        Formula::Of(function, a) => {
            let word = match function {
                Function::Exp => "trognon_exp",
                Function::Log => "trognon_log",
                Function::Sqrt => "trognon_sqrt",
                Function::Tanh => "trognon_tanh",
            };
            format!("{word}({})", of(a))
        }
    }
}

/// The code of a kernel that no file holds. `piece` does 256 numbers of a row, four for each
/// thread. `rows` does several short rows, one number for each thread. `total` adds the numbers of
/// one row.
fn code_of(kernel: &schedule::Kernel, ports: &[String], formula: &Written) -> String {
    let read = |kind: &str, call: &dyn Fn(&str) -> String| -> String {
        let ports = ports.iter().enumerate();
        let line =
            |(i, port): (usize, &String)| format!("        {kind} in_{i} = {};\n", call(port));
        ports.map(line).collect()
    };
    let each = read("float", &|port| format!("${port}(row, column)"));
    let made = formula_code(formula, "float");
    if kernel.settings.contains_key("added") {
        return format!(
            "void $total(uint row) {{
    float sum = 0.0;
    for (uint column = gl_LocalInvocationIndex; column < $added; column += {THREADS}) {{
{each}        sum += {made};
    }}
    sum = trognon_add(sum, {THREADS});
    if (gl_LocalInvocationIndex == 0) $result_put(row, 0, sum);
}}
"
        );
    }
    if kernel.settings.contains_key("together") {
        return format!(
            "void $rows(uint first) {{
    uint row = first + gl_LocalInvocationIndex / $width, column = gl_LocalInvocationIndex % $width;
    if (gl_LocalInvocationIndex < $together * $width && row < $rows_of_all) {{
{each}        $result_put(row, column, {made});
    }}
}}
"
        );
    }
    let four = read("vec4", &|port| {
        format!("${port}_mine(row, column, {PIECE})")
    });
    let made = formula_code(formula, "vec4");
    format!(
        "void $piece(uint row, uint column) {{\n{four}        $result_mine_put(row, column, {PIECE}, {made});\n}}\n"
    )
}

/// Numbers that a group does at once, four for each thread.
const PIECE: u32 = 4 * THREADS;

/// The shader of a schedule, for a card with these features.
pub fn write(known: &Known, schedule: &Schedule, features: &[&str]) -> Result<String, Refusal> {
    let schedule = &schedule.alone();
    let has = |feature| features.contains(&feature);
    let halves = has(HALVES);
    let mut code = String::from(
        "#version 450
#extension GL_EXT_shader_16bit_storage : require
#extension GL_EXT_control_flow_attributes : require
",
    );
    if halves {
        code.push_str("#extension GL_EXT_shader_explicit_arithmetic_types_float16 : require\n");
    }
    let mut sources = schedule.kernels.iter().map(|k| known.kernel(&k.source));
    if has(MATRICES) && sources.any(|k| k.is_some_and(|k| k.uses.iter().any(|u| u == MATRICES))) {
        code.push_str(WITH_MATRICES);
    }
    writeln!(code, "layout(local_size_x = {THREADS}) in;").unwrap();
    code.push_str(if has(TEAMS) {
        WITH_TEAMS
    } else {
        WITHOUT_TEAMS
    });
    let mut binding = 0;
    for value in &schedule.values {
        let declared = access::declaration(schedule, value, halves);
        match value.place {
            Place::Memory { .. } => {
                // Knowing what never changes, the compiler groups its reads instead of waiting for each.
                let changes = |l: &schedule::Link| l.value == value.name && l.changes;
                let only_read = match schedule.links.iter().any(changes) {
                    true => "",
                    false => "readonly ",
                };
                writeln!(code, "layout(set = 0, binding = {binding}) restrict {only_read}buffer Memory{binding} {{ {declared} }};").unwrap();
                binding += 1;
            }
            Place::Own => writeln!(code, "{declared}").unwrap(),
            Place::Here { .. } => writeln!(code, "shared {declared}").unwrap(),
        }
    }
    let mut names: Vec<&str> = schedule.groups.iter().map(|g| g.0.as_str()).collect();
    indexes(&schedule.steps, &mut names);
    for name in &names {
        writeln!(code, "uint i_{name};").unwrap();
    }
    if schedule.values.iter().any(|v| v.kind.is_scaled()) {
        code.push_str(access::CODES);
    }
    for link in &schedule.links {
        code.push_str(&access::functions(schedule, link, halves));
    }
    code.push_str(MATH);
    for (number, kernel) in schedule.kernels.iter().enumerate() {
        let source = known.kernel(&kernel.source);
        let code_of_kernel = match &kernel.formula {
            Some((ports, formula)) => code_of(kernel, ports, formula),
            None => source
                .ok_or_else(|| Refusal::UnknownSource(kernel.source.clone()))?
                .code
                .clone(),
        };
        for (setting, value) in &kernel.settings {
            writeln!(code, "#define {}_{setting} {value}", kernel.name).unwrap();
        }
        let long = match copies(&schedule.steps, &kernel.name) {
            ..=FEW_COPIES => "",
            _ => "[[dont_unroll]]",
        };
        writeln!(code, "#define {}_long {long}", kernel.name).unwrap();
        let text = code_of_kernel.replace('$', &format!("{}_", kernel.name));
        match source.filter(|k| known::outside(&k.name).is_some()) {
            // The compiler then says which kernel is wrong, by its number, and the line that
            // whoever wrote it sees.
            Some(source) => {
                let line = source.code_line;
                writeln!(code, "#line {line} {}\n{text}\n#line 1 0", number + 1).unwrap();
            }
            None => code.push_str(&text),
        }
    }
    code.push_str("void main() {\n");
    for ((name, _), axis) in schedule.groups.iter().zip(["x", "y", "z"]) {
        writeln!(code, "i_{name} = gl_WorkGroupID.{axis};").unwrap();
    }
    body(schedule, &schedule.steps, &mut code);
    code.push_str("}\n");
    Ok(code)
}

/// The bytes each group keeps for itself, on a card with these features.
pub fn group_memory(schedule: &Schedule, features: &[&str]) -> u32 {
    let halves = features.contains(&HALVES);
    let here = schedule
        .values
        .iter()
        .map(|v| access::bytes(schedule, v, halves));
    let added = if features.contains(&TEAMS) {
        0
    } else {
        THREADS * 20
    };
    here.sum::<u32>() + added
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
        // The reasons come on one or the other.
        let said = [&run.stdout[..], &run.stderr[..]].concat();
        return Err(Refusal::Compiler {
            source: glsl.to_string(),
            said: String::from_utf8_lossy(&said).into_owned(),
        });
    }
    code.map_err(Refusal::NoCompiler)
}

/// What the compiler says of the kernels from outside: which one of the schedule, and the line of
/// its text with the reason.
pub fn reasons(said: &str) -> Vec<(usize, String)> {
    let reason = |line: &str| {
        let (file, reason) = line.strip_prefix("ERROR: ")?.split_once(':')?;
        let kernel = file.parse::<usize>().ok()?.checked_sub(1)?;
        Some((kernel, format!("line {}", reason.trim_end())))
    };
    let all = said.lines().filter_map(reason);
    // Only says that the compiler stops there.
    all.filter(|r| !r.1.ends_with("compilation terminated"))
        .collect()
}

pub fn words(spirv: &[u8]) -> Vec<u32> {
    let words = spirv.chunks_exact(4);
    words
        .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
        .collect()
}
