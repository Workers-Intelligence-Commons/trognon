//! Turns a schedule into one shader in GLSL, and compiles it to SPIR-V.

use crate::known::{self, Known};
use std::{fmt::Write, io, process::Command};
use trognon_gen::{
    formula::{self, Formula, Function, Sign, Written},
    kernel::Kernel,
    operation::PLACE,
    parts::{self, Part},
    program::Program,
    schedule::{self, Kind, Place, SHARED, Schedule, Step, Value},
    text::Expression,
};

/// Threads of a group, which are also one team of the graphics card.
pub const THREADS: u32 = 64;

/// A loop of at most this many rounds is written out, round by round.
const WRITTEN_OUT: u32 = 16;

/// When a kernel is copied more often than this, the loops that it marks with `$long` are never
/// written out. Some drivers write out long loops by themselves, and with many copies such a
/// driver takes minutes or never ends.
const FEW_COPIES: u32 = 4;

/// What only some cards have, with what a kernel that uses it asks of the compiler.
pub const FEATURES: [(&str, &str); 2] = [
    // Instructions that multiply matrices of 16 by 16 numbers.
    (
        "matrices",
        "#extension GL_KHR_cooperative_matrix : require
#extension GL_KHR_memory_scope_semantics : require
",
    ),
    // Additions between a few threads that follow one another.
    (
        "clusters",
        "#extension GL_KHR_shader_subgroup_clustered : require\n",
    ),
];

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

/// The language has names of its own, so those of the schedule get a prefix.
fn expression(expression: &Expression) -> String {
    expression
        .put(&|name| Some(Expression::Name(format!("i_{name}"))))
        .to_string()
}

fn number_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Single => "float",
        Kind::Whole => "uint",
        Kind::Half => "float16_t",
        Kind::Half4 => "f16vec4",
        // A word holds four codes of 8 bits, or eight of 4 bits.
        Kind::Quarter | Kind::Quarter4 | Kind::Eighth | Kind::Eighth4 | Kind::Power => "uint",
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
                body(steps, code);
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

/// The hyperbolic tangent of the card loses its precision near zero, where a few terms of its
/// series are enough.
const TANH: &str = "float precise_tanh(float x) {
    float s = x * x;
    float near = x * (1.0 + s * (-1.0 / 3.0 + s * (2.0 / 15.0 + s * (-17.0 / 315.0 + s * (62.0 / 2835.0)))));
    return abs(x) < 0.25 ? near : tanh(clamp(x, -20.0, 20.0));
}
vec4 precise_tanh(vec4 x) {
    return vec4(precise_tanh(x.x), precise_tanh(x.y), precise_tanh(x.z), precise_tanh(x.w));
}
";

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
                Function::Exp => "exp",
                Function::Log => "log",
                Function::Sqrt => "sqrt",
                Function::Tanh => "precise_tanh",
            };
            format!("{word}({})", of(a))
        }
    }
}

/// The code of a kernel that no file holds. `piece` does 256 numbers of a row, four for each
/// thread. `each` does one for each thread, counted from the first of the value.
fn code_of(
    schedule: &Schedule,
    kernel: &schedule::Kernel,
    ports: &[String],
    formula: &Written,
) -> String {
    let link = |port: &str| {
        let mut links = schedule.links.iter();
        links.find(|l| l.kernel == kernel.name && l.port == port)
    };
    let find = |port: &str| {
        let link = link(port).expect("each value of a formula has its place");
        let value = schedule.values.iter().find(|v| v.name == link.value);
        // The same number of the row serves for all the threads.
        let one = match link.at_column {
            Expression::Number(column) => Some(column),
            _ => None,
        };
        (value.unwrap(), one)
    };
    let mut code = String::new();
    let mut each = String::new();
    for (i, port) in ports.iter().enumerate() {
        let (value, one) = find(port);
        let array = format!("${port}_array");
        let place = format!("{port}{PLACE}");
        if link(&place).is_some() {
            let at = |at: &str| format!("float({array}[${port}_at(row, ${place}_array[{at}])])");
            let start = format!("${place}_at(row, column)");
            writeln!(each, "    float in_{i} = {};", at(&start)).unwrap();
            let four = match find(&place).1 {
                Some(_) => format!("vec4({})", at(&start)),
                None => {
                    let of = |e| at(&format!("{start} + 4 * gl_LocalInvocationIndex + {e}"));
                    format!("vec4({})", [0, 1, 2, 3].map(of).join(", "))
                }
            };
            writeln!(code, "    vec4 in_{i} = {four};").unwrap();
            continue;
        }
        writeln!(
            each,
            "    float in_{i} = float({array}[${port}_at(row, column)]);"
        )
        .unwrap();
        let four = match (value.kind.read_as(), one) {
            (Kind::Half4, Some(column)) => {
                format!(
                    "vec4(float({array}[${port}_at(row, column)][{}]))",
                    column % 4
                )
            }
            (Kind::Half4, None) => {
                format!("vec4({array}[${port}_after(row, column, gl_LocalInvocationIndex)])")
            }
            (_, Some(_)) => format!("vec4(float({array}[${port}_at(row, column)]))"),
            _ => {
                let at = first_of_four(value, port);
                format!(
                    "vec4({array}[{at}], {array}[{at} + 1], {array}[{at} + 2], {array}[{at} + 3])"
                )
            }
        };
        writeln!(code, "    vec4 in_{i} = {four};").unwrap();
    }
    let (result, _) = find("result");
    let kind = number_type(result.kind);
    if kernel.settings.contains_key("added") {
        let made = formula_code(formula, "float");
        return format!(
            "void $total(uint row) {{
    float sum = 0.0;
    for (uint column = gl_LocalInvocationIndex; column < $added; column += {THREADS}) {{
{each}    sum += {made};
    }}
    sum = subgroupAdd(sum);
    if (gl_LocalInvocationIndex == 0) $result_array[$result_at(row, 0)] = sum;
}}
"
        );
    }
    if kernel.settings.contains_key("count") {
        let made = formula_code(formula, "float");
        return format!(
            "void $each(uint part) {{
    uint number = part * {THREADS} + gl_LocalInvocationIndex;
    if (number >= $count) return;
    uint row = number / $width, column = number % $width;
{each}    $result_array[$result_at(row, column)] = {kind}({made});
}}
"
        );
    }
    let made = formula_code(formula, "vec4");
    let store = if result.kind == Kind::Half4 {
        "$result_array[$result_after(row, column, gl_LocalInvocationIndex)] = f16vec4(made);"
            .to_string()
    } else {
        let at = first_of_four(result, "result");
        format!(
            "[[unroll]] for (uint e = 0; e < 4; e++) $result_array[{at} + e] = {kind}(made[e]);"
        )
    };
    format!(
        "void $piece(uint row, uint column) {{\n{code}    vec4 made = {made};\n    {store}\n}}\n"
    )
}

/// Where a thread finds its four numbers, in a value whose numbers are read one by one.
fn first_of_four(value: &Value, port: &str) -> String {
    if value.place == Place::Own {
        "0".to_string()
    } else {
        format!("(${port}_at(row, column) + 4 * gl_LocalInvocationIndex)")
    }
}

/// The functions that turn codes into the numbers they stand for, one code at a time or four side
/// by side. The smallest quarters, whose exponent is 0, follow another formula, so they are
/// calculated apart.
const CODES: &str = "vec4 of_quarters(uint codes) {
    uvec4 code = uvec4(codes, codes >> 8, codes >> 16, codes >> 24) & 255u;
    vec4 size = uintBitsToFloat(((code & 127u) << 20) + 0x3c000000u);
    size = mix(size, vec4(code & 7u) / 512.0, lessThan(code & 127u, uvec4(8)));
    return mix(size, -size, greaterThan(code, uvec4(127)));
}
vec4 of_eighths(uint codes) {
    uvec4 code = uvec4(codes, codes >> 4, codes >> 8, codes >> 12) & 15u;
    vec4 size = vec4((uvec4(0xc8643210u) >> (4u * (code & 7u))) & 15u) * 0.5;
    return mix(size, -size, greaterThan(code, uvec4(7)));
}
float of_quarter(uint code) {
    uint size = code & 127u;
    float number = size < 8u ? float(size) / 512.0 : uintBitsToFloat((size << 20) + 0x3c000000u);
    return uintBitsToFloat(floatBitsToUint(number) | (code & 128u) << 24);
}
float of_eighth(uint code) {
    float number = float(0xc8643210u >> 4u * (code & 7u) & 15u) * 0.5;
    return uintBitsToFloat(floatBitsToUint(number) | (code & 8u) << 28);
}
vec4 of_powers(uint codes) {
    return uintBitsToFloat((uvec4(codes, codes >> 8, codes >> 16, codes >> 24) & 255u) << 23);
}
";

/// The code that gives a kernel the numbers of a scaled value, in place of an array.
fn reading(port: &str, value: &Value, powers: &str) -> String {
    let (name, step) = (&value.name, value.row / value.kind.together());
    let (words, codes) = match value.kind {
        Kind::Quarter | Kind::Quarter4 => ("of_quarter", 8),
        _ => ("of_eighth", 4),
    };
    let four = value.kind.together() == 4;
    // A word holds 32 bits, so the numbers of one place start at some bit of it.
    let word = |of: &str, at: &str, bits: u32| {
        let wide = if four { 4 * bits } else { bits };
        let many = 32 / wide;
        format!("v_{of}[{at} / {many}] >> ({at} % {many} * {wide})")
    };
    let of = format!("uint of = at / {step} / {SHARED} * {step} + at % {step};");
    let (code, power) = (word(name, "at", codes), word(powers, "of", 8));
    if !four {
        return format!(
            "float16_t {port}_read(uint at) {{
    {of}
    return float16_t({words}({code}) * uintBitsToFloat(({power} & 255u) << 23));
}}
"
        );
    }
    // A kernel can take a single one of the four. The second function then calculates only that.
    format!(
        "f16vec4 {port}_read(uint at) {{
    {of}
    return f16vec4({words}s({code}) * of_powers({power}));
}}
float16_t {port}_read(uint at, uint one) {{
    {of}
    float power = uintBitsToFloat((({power}) >> 8 * one & 255u) << 23);
    return float16_t({words}(({code}) >> {codes} * one) * power);
}}
"
    )
}

/// The code of a kernel where what was an array is a function: `a[b]` becomes `a_read(b)`, and
/// `a[b][c]` becomes `a_read(b, c)`.
fn with_reading(code: &str, port: &str) -> String {
    let array = format!("${port}_array[");
    let mut parts = code.split(array.as_str());
    let mut made = parts.next().unwrap_or_default().to_string();
    // What is inside the brackets can itself read this port, so several reads can be open at once.
    // Each one has the number of brackets open inside it, and whether its second place has begun.
    let mut open: Vec<(usize, bool)> = vec![];
    for part in parts {
        write!(made, "${port}_read(").unwrap();
        open.push((0, false));
        let mut letters = part.chars().peekable();
        while let Some(letter) = letters.next() {
            match (letter, open.last_mut()) {
                ('[', Some((inside, _))) => *inside += 1,
                (']', Some((0, second))) => {
                    if !*second && letters.next_if_eq(&'[').is_some() {
                        *second = true;
                        made.push_str(", ");
                    } else {
                        open.pop();
                        made.push(')');
                    }
                    continue;
                }
                (']', Some((inside, _))) => *inside -= 1,
                _ => {}
            }
            made.push(letter);
        }
    }
    made
}

pub fn write(known: &Known, schedule: &Schedule) -> Result<String, Refusal> {
    let schedule = &schedule.alone();
    let mut code = String::from(
        "#version 450
#extension GL_EXT_shader_explicit_arithmetic_types_float16 : require
#extension GL_EXT_shader_16bit_storage : require
#extension GL_EXT_control_flow_attributes : require
#extension GL_KHR_shader_subgroup_arithmetic : require
",
    );
    let uses = |feature: &str| {
        let mut sources = schedule.kernels.iter().map(|k| &k.source);
        sources.any(|s| {
            known
                .kernel(s)
                .is_some_and(|k| k.uses.iter().any(|u| u == feature))
        })
    };
    let used = FEATURES.iter().filter(|f| uses(f.0));
    code.extend(used.map(|f| f.1));
    writeln!(code, "layout(local_size_x = {THREADS}) in;").unwrap();
    let mut binding = 0;
    for Value {
        name,
        place,
        kind,
        row,
        ..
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
    if schedule.values.iter().any(|v| v.kind.is_scaled()) {
        code.push_str(CODES);
    }
    for link in &schedule.links {
        let value = schedule.values.iter().find(|v| v.name == link.value);
        if let Some((value, powers)) = value.and_then(|v| Some((v, v.scaled.as_ref()?))) {
            let port = format!("{}_{}", link.kernel, link.port);
            code.push_str(&reading(&port, value, powers));
        }
    }
    if schedule.kernels.iter().any(|k| k.formula.is_some()) {
        code.push_str(TANH);
    }
    for (number, kernel) in schedule.kernels.iter().enumerate() {
        let source = known.kernel(&kernel.source);
        let mut code_of_kernel = match &kernel.formula {
            Some((ports, formula)) => code_of(schedule, kernel, ports, formula),
            None => source
                .ok_or_else(|| Refusal::UnknownSource(kernel.source.clone()))?
                .code
                .clone(),
        };
        for link in schedule.links.iter().filter(|l| l.kernel == kernel.name) {
            let mut values = schedule.values.iter();
            if values.any(|v| v.name == link.value && v.kind.is_scaled()) {
                code_of_kernel = with_reading(&code_of_kernel, &link.port);
            }
        }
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
    body(&schedule.steps, &mut code);
    code.push_str("}\n");
    Ok(code)
}

/// The bytes each group keeps for itself.
pub fn group_memory(schedule: &Schedule) -> u32 {
    let here = schedule.values.iter().filter_map(|v| match v.place {
        Place::Here { rows } => Some(rows * v.row * v.kind.bits() / 8),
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
