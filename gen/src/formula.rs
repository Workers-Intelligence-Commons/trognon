//! Reads and writes formulas, and says how a formula runs. No kernel is written by hand for
//! them, because the backend writes the code from the formula.

use crate::{
    mistake::MistakeKind::*,
    operation::{Own, Port},
    program::{Id, Program},
    schedule::{Kept, Kernel, Kind, Link, Piece, Schedule, Spread, Step},
    text::{Expression, Line, Sign as SizeSign, Wrong},
};
use std::collections::BTreeMap;
pub use trognon_spec::formula::{Formula, Function, Sign};

/// The numbers of a formula stay as they are written.
pub type Written = Formula<String>;

/// Operations, parentheses and signs that can stand inside one another. In a long sum, each sign
/// holds the sum before it.
pub const DEEPEST: usize = 64;

/// The words of formulas, before a parenthesis.
pub const WORDS: [&str; 10] = [
    "exp", "log", "sqrt", "tanh", "max", "sum", "single", "quarter", "eighth", "power",
];

/// The words that stand around a whole formula to say how its result is stored.
pub const KINDS: [Kind; 4] = [Kind::Single, Kind::Quarter, Kind::Eighth, Kind::Power];

fn one(word: &str) -> Option<Function> {
    Some(match word {
        "exp" => Function::Exp,
        "log" => Function::Log,
        "sqrt" => Function::Sqrt,
        "tanh" => Function::Tanh,
        _ => return None,
    })
}

/// Reads a value, given how deep it is. Gives its place in the list of values.
type Atom<'a> = dyn FnMut(&mut Line, usize) -> Result<usize, Wrong> + 'a;

pub fn read(line: &mut Line, depth: usize, atom: &mut Atom) -> Result<Written, Wrong> {
    let signs = [("+", Sign::Plus), ("-", Sign::Minus)];
    chain(line, depth, &signs, &mut |line, depth| {
        let signs = [("*", Sign::Times), ("/", Sign::Over)];
        chain(line, depth, &signs, &mut |line, depth| {
            single(line, depth, atom)
        })
    })
}

fn chain(
    line: &mut Line,
    depth: usize,
    signs: &[(&str, Sign)],
    part: &mut dyn FnMut(&mut Line, usize) -> Result<Written, Wrong>,
) -> Result<Written, Wrong> {
    let (mut left, mut depth) = (part(line, depth)?, depth);
    while let Some((_, sign)) = signs.iter().find(|s| line.is(s.0)) {
        depth += 1;
        let right = part(line, depth)?;
        left = Formula::Pair(Box::new(left), *sign, Box::new(right));
    }
    Ok(left)
}

fn single(line: &mut Line, depth: usize, atom: &mut Atom) -> Result<Written, Wrong> {
    if depth >= DEEPEST {
        return Err(line.wrong(line.at()..line.at() + 1, TooDeep));
    }
    if line.is("-") {
        let zero = Box::new(Formula::Number("0".to_string()));
        let right = Box::new(single(line, depth + 1, atom)?);
        return Ok(Formula::Pair(zero, Sign::Minus, right));
    }
    if line.is("(") {
        let inside = read(line, depth + 1, atom)?;
        return line.expect(")").map(|_| inside);
    }
    if line.then_number() {
        let number = line.number()?;
        if !number.parse::<f32>().is_ok_and(f32::is_finite) {
            return Err(TooLarge(number).into());
        }
        return Ok(Formula::Number(number));
    }
    if line.then("(") {
        let at = line.at();
        let word = line.words(at..at + 1);
        if let Some(function) = one(word) {
            line.name()?;
            line.expect("(")?;
            let inside = Box::new(read(line, depth + 1, atom)?);
            return line.expect(")").map(|_| Formula::Of(function, inside));
        }
        if line.is("max") {
            line.expect("(")?;
            let left = Box::new(read(line, depth + 1, atom)?);
            line.expect(",")?;
            let right = Box::new(read(line, depth + 1, atom)?);
            return line
                .expect(")")
                .map(|_| Formula::Pair(left, Sign::Largest, right));
        }
        if let Some(kind) = KINDS.into_iter().find(|k| line.is(k.name())) {
            let what = format!("the whole formula inside `{}( )`", kind.name());
            return Err(Expected(what).into());
        }
    }
    atom(line, depth).map(Formula::Value)
}

/// Writes what `read` reads.
pub fn write(formula: &Written, names: &[String]) -> String {
    let strength = |f: &Written| match f {
        Formula::Pair(_, Sign::Plus | Sign::Minus, _) => 1,
        Formula::Pair(_, Sign::Times | Sign::Over, _) => 2,
        _ => 3,
    };
    let part = |f: &Written, bare: bool| {
        let text = write(f, names);
        if bare { text } else { format!("({text})") }
    };
    match formula {
        Formula::Number(number) => number.clone(),
        Formula::Value(value) => names[*value].clone(),
        Formula::Of(function, inside) => {
            let word = WORDS.iter().find(|w| one(w) == Some(*function)).unwrap();
            format!("{word}({})", write(inside, names))
        }
        Formula::Pair(left, sign, right) => {
            let word = match sign {
                Sign::Plus => "+",
                Sign::Minus => "-",
                Sign::Times => "*",
                Sign::Over => "/",
                Sign::Largest => {
                    return format!("max({}, {})", write(left, names), write(right, names));
                }
            };
            let own = strength(formula);
            // Signs of the same strength go from left to right.
            format!(
                "{} {word} {}",
                part(left, strength(left) >= own),
                part(right, strength(right) > own)
            )
        }
    }
}

/// Numbers that a group does at once, four for each thread in turn.
const PIECE: u32 = 256;
/// Threads of a group.
const THREADS: u32 = 64;

/// The schedule that does a formula of a program. Nothing when the operation is another one.
///
/// A group does 256 numbers of a row, or as many short rows as it has threads for, or the sum of a row.
pub fn work(program: &Program, number: usize) -> Option<Schedule> {
    let applied = &program.operations[number];
    let Own { formula, added } = applied.operation.formula.as_ref()?;
    let ports = &applied.operation.ports;
    let size = |port: &Port| {
        let of = |e: &Expression| e.size(&applied.sizes);
        Some([of(&port.row)?, of(&port.rows)?])
    };
    let [width, height] = size(ports.last()?)?;
    let name = format!("formula_{number}");
    let index = |name: &str| format!("{name}_{number}");
    let call = |name: &str| Expression::Name(index(name));
    let run = |part: &str, arguments| Step::Run {
        kernel: name.clone(),
        part: part.to_string(),
        arguments,
    };
    let zero = Expression::Number(0);
    let times = |a: &str, b| Expression::pair(call(a), SizeSign::Times, Expression::Number(b));
    let mut settings = BTreeMap::new();
    let mut set = |name: &str, size: u32| settings.insert(name.to_string(), size.to_string());
    // The corner of what a group does, then its size when a value has one number for each number of
    // the result.
    let (corner, [rows, columns], spread, step, groups);
    if let Some(added) = added {
        set("added", *added);
        corner = [call("r"), zero.clone()];
        [rows, columns] = [1, *added];
        spread = Spread::Any;
        step = run("total", vec![call("r")]);
        groups = vec![(index("row"), height)];
    } else if width >= THREADS {
        corner = [call("r"), call("c")];
        [rows, columns] = [1, PIECE];
        spread = Spread::Turn;
        step = run("piece", vec![call("r"), call("c")]);
        groups = vec![
            (index("row"), height),
            (index("part"), width.div_ceil(PIECE)),
        ];
    } else {
        corner = [call("r"), zero.clone()];
        [rows, columns] = [THREADS / width, width];
        spread = Spread::Any;
        set("width", width);
        set("together", rows);
        set("rows_of_all", height);
        step = run("rows", vec![call("r")]);
        groups = vec![(index("row"), height.div_ceil(rows))];
    }
    let piece = |value: Id, [across, down]: [u32; 2]| {
        let single = [down == 1 && height > 1, across == 1];
        Piece {
            value: program.values[value].name.clone(),
            row: if single[0] {
                zero.clone()
            } else {
                corner[0].clone()
            },
            column: if single[1] {
                zero.clone()
            } else {
                corner[1].clone()
            },
            rows: if single[0] { 1 } else { rows },
            columns: if single[1] { 1 } else { columns },
            // What serves for several rows or numbers is not made again for each.
            spread: if single == [false; 2] {
                spread
            } else {
                Spread::Any
            },
        }
    };
    let (mut links, mut steps) = (vec![], vec![]);
    for ((id, view), port) in applied.values.iter().zip(&applied.views).zip(ports) {
        let gives = port.name == "result";
        let [across, down] = size(port)?;
        // One number, or one row, can serve for all.
        let at = |size: u32, index: &str| match size {
            1 => Expression::Number(0),
            _ => Expression::name(index),
        };
        let [at_row, at_column] = program.place(*id, view, &at(down, "row"), &at(across, "column"));
        links.push(Link {
            kernel: name.clone(),
            port: port.name.clone(),
            indexes: vec!["row".to_string(), "column".to_string()],
            below: (across > 1).then_some(Expression::Number(across)),
            value: program.values[*id].name.clone(),
            at_row,
            at_column,
            changes: gives,
        });
        // The pieces of a value that is not read whole cannot be told here.
        if gives || !applied.is_whole(*id) {
            continue;
        }
        let piece = piece(*id, [across, down]);
        let kept = Kept {
            from: piece.column.clone(),
            columns: piece.columns,
        };
        steps.push(Step::Needs { piece, kept });
    }
    steps.push(step);
    let result = *applied.values.last()?;
    if applied.is_whole(result) {
        steps.push(Step::Gives(piece(result, [width, height])));
    }
    let asks = match added {
        Some(_) => vec![],
        None => vec![
            (index("r"), times("row", rows)),
            (
                index("c"),
                match groups.len() {
                    1 => zero.clone(),
                    _ => times("part", PIECE),
                },
            ),
        ],
    };
    let names = ports.iter().map(|p| p.name.clone());
    let names = names.filter(|n| n != "result").collect();
    let work = Schedule {
        kernels: vec![Kernel {
            source: "formula".to_string(),
            formula: Some((names, formula.clone())),
            name: name.clone(),
            settings,
        }],
        values: program.memory(&applied.touches()),
        links,
        groups,
        asks,
        steps,
    };
    // Without a second index nobody asks for a piece, so the row is the one of the group.
    Some(match added {
        Some(_) => Schedule {
            asks: vec![(index("r"), call("row"))],
            ..work
        }
        .alone(),
        None => work,
    })
}
