//! The functions through which kernels read and write their values. They hide the type of the
//! numbers, where they are, and what a program chose of a value.

use crate::glsl::THREADS;
use std::fmt::Write;
use trognon_gen::{
    schedule::{Kind, Link, Place, SHARED, Schedule, Value},
    text::{Expression, Sign},
};

/// The functions that turn codes into the numbers they stand for, one code at a time or four side
/// by side. The smallest quarters, whose exponent is 0, follow another formula, so they are
/// calculated apart.
pub const CODES: &str = "vec4 of_quarters(uint codes) {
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
";

fn find<'a>(schedule: &'a Schedule, name: &str) -> &'a Value {
    let mut values = schedule.values.iter();
    values
        .find(|v| v.name == name)
        .expect("a value of the schedule")
}

/// An expression in the language of the card. Its indexes get a prefix, because the language has
/// names of its own.
pub fn expression(schedule: &Schedule, e: &Expression) -> String {
    let of = |e| expression(schedule, e);
    match e {
        Expression::Number(n) => format!("{n}u"),
        Expression::Name(name) => format!("i_{name}"),
        Expression::Pair(pair) => {
            let sign = match pair.1 {
                Sign::Plus => "+",
                Sign::Minus => "-",
                Sign::Times => "*",
                Sign::Over => "/",
                Sign::Rest => "%",
            };
            format!("({} {sign} {})", of(&pair.0), of(&pair.2))
        }
        Expression::Read(read) => {
            let row = find(schedule, &read.0).row;
            format!("v_{}[{} * {row}u + {}]", read.0, of(&read.1), of(&read.2))
        }
    }
}

/// The type of what a value holds at each place of its array, and how many numbers it is.
fn element(schedule: &Schedule, value: &Value, halves: bool) -> (&'static str, u32) {
    // Without calculations on 16 bits, a card cannot write one of four numbers in memory.
    let changes = |l: &Link| l.value == value.name && l.changes;
    let alone = matches!(value.place, Place::Memory { .. })
        && value.kind == Kind::Half
        && !halves
        && schedule.links.iter().any(changes);
    let four = value.place == Place::Own || value.row.is_multiple_of(4) && !alone;
    // Every card that Trognon accepts can have numbers of 16 bits in memory. Not every card can
    // have them in what threads keep.
    let small = halves || matches!(value.place, Place::Memory { .. });
    match (value.kind, four) {
        (Kind::Half, true) if small && value.place != Place::Own => ("f16vec4", 4),
        (Kind::Half, false) if small => ("float16_t", 1),
        (Kind::Half | Kind::Single, true) => ("vec4", 4),
        (Kind::Half | Kind::Single, false) => ("float", 1),
        // A word holds four codes of 8 bits, or eight of 4 bits.
        (Kind::Whole | Kind::Quarter | Kind::Eighth | Kind::Power, _) => ("uint", 1),
    }
}

/// The line that says what a value is, without its place in memory. In memory, it has no length.
pub fn declaration(schedule: &Schedule, value: &Value, halves: bool) -> String {
    let (kind, together) = element(schedule, value, halves);
    let length = match value.place {
        Place::Memory { .. } => String::new(),
        Place::Own => value.row.div_ceil(4 * THREADS).to_string(),
        Place::Here { rows } => (rows * value.row / together).to_string(),
    };
    format!("{kind} v_{}[{length}];", value.name)
}

/// The bytes that a value takes in the memory of a group.
pub fn bytes(schedule: &Schedule, value: &Value, halves: bool) -> u32 {
    let (kind, together) = element(schedule, value, halves);
    let each = if kind.contains("16") { 2 } else { 4 };
    match value.place {
        Place::Here { rows } => rows * value.row / together * together * each,
        _ => 0,
    }
}

/// Whether an expression gives a multiple of 4 whatever its names are.
fn by_four(e: &Expression) -> bool {
    match e {
        Expression::Number(n) => n.is_multiple_of(4),
        Expression::Name(_) | Expression::Read(_) => false,
        Expression::Pair(pair) => match pair.1 {
            Sign::Times => by_four(&pair.0) || by_four(&pair.2),
            Sign::Plus | Sign::Minus | Sign::Rest => by_four(&pair.0) && by_four(&pair.2),
            Sign::Over => false,
        },
    }
}

fn holds(e: &Expression, name: &str) -> bool {
    let mut names = vec![];
    e.names(&mut names);
    names.contains(&name)
}

/// Whether the expression is this name with something added that does not depend on it.
fn follows(e: &Expression, name: &str) -> bool {
    match e {
        Expression::Name(n) => n == name,
        Expression::Pair(pair) => match pair.1 {
            Sign::Plus if holds(&pair.0, name) => follows(&pair.0, name) && !holds(&pair.2, name),
            Sign::Plus => follows(&pair.2, name),
            Sign::Minus => follows(&pair.0, name) && !holds(&pair.2, name),
            _ => false,
        },
        _ => false,
    }
}

/// The functions of one port.
pub fn functions(schedule: &Schedule, link: &Link, halves: bool) -> String {
    let value = find(schedule, &link.value);
    let (kind, together) = element(schedule, value, halves);
    let own = value.place == Place::Own;
    let port = format!("{}_{}", link.kernel, link.port);
    let array = format!("v_{}", value.name);
    let of = |e: &Expression| expression(schedule, e);
    let last = link.indexes.last().map_or("", String::as_str);
    let row = if own {
        "0u".to_string()
    } else {
        of(&link.at_row)
    };
    let column = of(&link.at_column);
    // A thread keeps four numbers of each piece of an own value.
    let kept = match value.row <= 4 * THREADS {
        true => "0u".to_string(),
        false => format!("{} / {}u", of(&link.at_column), 4 * THREADS),
    };
    let limit = match &link.below {
        Some(Expression::Number(limit)) => Some(*limit),
        Some(other) => panic!("the limit {other} is not a number"),
        None => None,
    };
    let taken: Vec<_> = link.indexes.iter().map(|i| format!("uint i_{i}")).collect();
    let taken = taken.join(", ");
    let before = |last: &str| -> String {
        let (_, first) = link.indexes.split_last().expect("an index");
        let given = first.iter().map(|i| format!("i_{i}"));
        given
            .chain([last.to_string()])
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut code = String::new();
    let mut line = |text: String| writeln!(code, "{text}").unwrap();

    let step = value.row / together;
    if together == 4 && !own {
        line(format!("#define {port}_array {array}"));
        line(format!("#define {port}_row {step}"));
        line(format!(
            "uint {port}_at({taken}) {{ return {row} * {step}u + {column} / 4u; }}"
        ));
    }
    // The power of two of a group of numbers.
    let power = |group: &str| {
        let powers = value.scaled.as_deref().expect("a value with powers");
        format!("uintBitsToFloat((v_{powers}[{group} / 4u] >> ({group} % 4u * 8u) & 255u) << 23)")
    };
    let inside = limit.map_or(String::new(), |l| format!("if (i_{last} >= {l}u) return"));
    if !own {
        let number = if value.kind == Kind::Whole {
            "uint"
        } else {
            "float"
        };
        let place = format!("{row} * {}u + {column}", value.row);
        let bits = value.kind.bits();
        let one = match value.kind {
            Kind::Quarter | Kind::Eighth => {
                let word = if bits == 8 { "of_quarter" } else { "of_eighth" };
                let many = 32 / bits;
                format!(
                    "uint at = {place}; return {word}({array}[at / {many}u] >> (at % {many}u * {bits}u) & {}u) * {};",
                    (1 << bits) - 1,
                    power(&format!("(at / {SHARED}u)"))
                )
            }
            Kind::Power => panic!("no kernel reads powers of two"),
            _ if together == 4 => {
                format!("return vec4({array}[{row} * {step}u + {column} / 4u])[{column} % 4u];")
            }
            _ => format!("return {number}({array}[{place}]);"),
        };
        let zero = if inside.is_empty() {
            String::new()
        } else {
            format!("{inside} {number}(0);")
        };
        line(format!("{number} {port}({taken}) {{ {zero} {one} }}"));
        if link.changes {
            let to = kind
                .replace("f16vec4", "float16_t")
                .replace("vec4", "float");
            let at = match together {
                4 => format!("[{row} * {step}u + {column} / 4u][{column} % 4u]"),
                _ => format!("[{place}]"),
            };
            let inside = if inside.is_empty() {
                String::new()
            } else {
                format!("{inside};")
            };
            line(format!(
                "void {port}_put({taken}, {number} x) {{ {inside} {array}{at} = {to}(x); }}"
            ));
        }
    }
    if value.kind == Kind::Whole || link.indexes.is_empty() {
        return code;
    }

    // The same number serves for all the threads.
    if !own && !holds(&link.at_column, last) {
        let given = before(&format!("i_{last}"));
        line(format!(
            "vec4 {port}4({taken}) {{ return vec4({port}({given})); }}"
        ));
        line(format!(
            "vec4 {port}_mine({taken}, uint count) {{ return vec4({port}({given})); }}"
        ));
        return code;
    }
    // Four numbers that are one place of the array, or one word of codes.
    let zero = |name: &str| (name == last).then_some(Expression::Number(0));
    let start = link.at_column.put(&zero);
    let packs = own
        || (together == 4 || value.kind.is_scaled() && value.row.is_multiple_of(4))
            && follows(&link.at_column, last)
            && by_four(&start)
            && !holds(&link.at_row, last);
    // `t` counts from the start of the port. An index that differs between threads stays out of
    // the divisions, which the compiler cannot simplify.
    let place = |t: &str| match own {
        true => kept.clone(),
        false => format!("{row} * {}u + {} / 4u + {t}", value.row / 4, of(&start)),
    };
    let four = |t: &str| match value.kind {
        Kind::Quarter => format!(
            "uint at = {}; x = of_quarters({array}[at]) * {};",
            place(t),
            power("(at / 8u)")
        ),
        Kind::Eighth => format!(
            "uint at = {}; x = of_eighths({array}[at / 2u] >> (at % 2u * 16u)) * {};",
            place(t),
            power("(at / 8u)")
        ),
        _ => format!("x = vec4({array}[{}]);", place(t)),
    };
    let singles = |first: &str| {
        let one = |e| format!("{port}({})", before(&format!("{first} + {e}u")));
        format!("x = vec4({});", [0, 1, 2, 3].map(one).join(", "))
    };
    let cut = |first: &str, limit: &str| {
        format!("x = mix(vec4(0.0), x, lessThan({first} + uvec4(0, 1, 2, 3), uvec4({limit})));")
    };
    // The last place of the array that is read can also hold numbers after the limit. They must be
    // read as zeros.
    let uneven = limit
        .filter(|l| !l.is_multiple_of(4))
        .map(|l| format!("{l}u"));
    // In a value that a group keeps, the four numbers are written together, even those after the
    // limit, which nobody reads. Some drivers crash when only one of them is written.
    let here = matches!(value.place, Place::Here { .. });
    let others = &taken[..taken.rfind("uint").unwrap()];
    if !own {
        let past = match limit.filter(|_| packs) {
            Some(limit) => format!("if (4u * t >= {limit}u) return"),
            None => String::new(),
        };
        let zero = match past.is_empty() {
            true => String::new(),
            false => format!("{past} vec4(0.0);"),
        };
        let past = match past.is_empty() {
            true => past,
            false => format!("{past};"),
        };
        let read = match (packs, &uneven) {
            (true, Some(limit)) => format!("{} {}", four("t"), cut("4u * t", limit)),
            (true, None) => four("t"),
            (false, _) => singles("4u * t"),
        };
        line(format!(
            "vec4 {port}4({others}uint t) {{ {zero} vec4 x; {read} return x; }}"
        ));
        if link.changes {
            let put = if packs && (here || uneven.is_none()) {
                format!("{past} {array}[{}] = {kind}(x);", place("t"))
            } else {
                puts(&port, &before, "4u * t", "4u")
            };
            line(format!(
                "void {port}4_put({others}uint t, vec4 x) {{ {put} }}"
            ));
        }
    }
    // The four of each thread, in a piece that starts at the last index.
    let me = "gl_LocalInvocationIndex";
    let whole = 4 * THREADS;
    let mut skip = format!(
        "uint first = i_{last} + 4u * {me}; if (count < {whole}u && 4u * {me} >= count) return;"
    );
    if let Some(limit) = limit.filter(|l| !l.is_multiple_of(whole)) {
        write!(skip, " if (first >= {limit}u) return;").unwrap();
    }
    let t = format!("i_{last} / 4u + {me}");
    let read = match (own, packs) {
        (true, _) => four(&t),
        (_, true) => format!(
            "if (count % 4u == 0u) {{ {} }} else {{ {} }}",
            four(&t),
            singles("first")
        ),
        _ => singles("first"),
    };
    let cuts = uneven.as_ref().map_or(String::new(), |l| cut("first", l));
    let small = format!(
        "if (count % 4u != 0u) {}",
        cut(&format!("4u * {me}"), "count")
    );
    line(format!(
        "vec4 {port}_mine({taken}, uint count) {{ {} vec4 x; {read} {cuts} {small} return x; }}",
        skip.replace("return;", "return vec4(0.0);")
    ));
    if link.changes {
        let few = puts(
            &port,
            &before,
            "first",
            &format!("min(4u, count - 4u * {me})"),
        );
        let put = match (own, packs) {
            (true, _) => format!("{array}[{kept}] = x;"),
            (_, true) => {
                let end = uneven.filter(|_| !here);
                let end = end.map_or(String::new(), |l| format!(" && first + 4u <= {l}"));
                format!(
                    "if (count % 4u == 0u{end}) {array}[{}] = {kind}(x); else {{ {few} }}",
                    place(&t)
                )
            }
            _ => few,
        };
        line(format!(
            "void {port}_mine_put({taken}, uint count, vec4 x) {{ {skip} {put} }}"
        ));
    }
    code
}

/// Writes four numbers one by one. Those past the limit are lost.
fn puts(port: &str, before: &dyn Fn(&str) -> String, first: &str, count: &str) -> String {
    let given = before(&format!("{first} + e"));
    format!("for (uint e = 0u; e < {count}; e++) {port}_put({given}, x[e]);")
}
