//! Reads and writes formulas, and says how a formula runs. No kernel is written by hand for
//! them, because the backend writes the code from the formula.

use crate::{
    mistake::MistakeKind::*,
    operation::{Own, PLACE},
    program::Program,
    schedule::{Kept, Kernel, Kind, Link, Piece, Place, Schedule, Spread, Step, Value},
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
pub const WORDS: [&str; 7] = ["exp", "log", "sqrt", "tanh", "max", "single", "sum"];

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
        if line.is("single") {
            let what = "the whole formula inside `single( )`";
            return Err(Expected(what.to_string()).into());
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
pub fn work(program: &Program, number: usize) -> Option<Schedule> {
    let applied = &program.operations[number];
    let Own {
        formula,
        firsts,
        added,
    } = applied.operation.formula.as_ref()?;
    let ports = &applied.operation.ports;
    let result = &program.values[*applied.values.last()?];
    let by_piece = added.is_none() && result.row.is_multiple_of(PIECE);
    let is_place = |port: &str| port.ends_with(PLACE);
    let is_chosen = |port: &str| ports.iter().any(|p| p.name == format!("{port}{PLACE}"));
    let name = format!("formula_{number}");
    let index = |name: &str| format!("{name}_{number}");
    let call = |name: &str| Expression::Name(index(name));
    let mut values: Vec<Value> = vec![];
    let (mut links, mut steps) = (vec![], vec![]);
    let (row, column) = (call("r"), call("c"));
    let piece = |value: &str| Piece {
        value: value.to_string(),
        row: row.clone(),
        column: column.clone(),
        rows: 1,
        columns: PIECE,
        spread: Spread::Turn,
    };
    // The result is written from its first number.
    let firsts = firsts.iter().chain([&0]);
    let read: Vec<_> = applied.values.iter().zip(firsts).zip(ports).collect();
    for ((id, first), port) in &read {
        let value = &program.values[**id];
        let gives = port.name == "result";
        let width = port.row.size(&applied.sizes)?;
        // One number, or one row, can serve for all.
        let at = |size: u32, index: &str| match size {
            1 => Expression::Number(0),
            _ => Expression::name(index),
        };
        links.push(Link {
            kernel: name.clone(),
            port: port.name.clone(),
            indexes: vec!["row".to_string(), "column".to_string()],
            value: value.name.clone(),
            at_row: at(value.rows, "row"),
            at_column: match (at(width, "column"), **first) {
                // A place comes as the column.
                _ if is_chosen(&port.name) => Expression::name("column"),
                (column, 0) => column,
                (Expression::Number(_), first) => Expression::Number(first),
                (column, first) => {
                    Expression::pair(column, SizeSign::Plus, Expression::Number(first))
                }
            },
            changes: gives,
        });
        if by_piece
            && !gives
            && !is_place(&port.name)
            && !is_chosen(&port.name)
            && **first == 0
            && (value.row, value.rows) == (result.row, result.rows)
        {
            let (from, columns) = (column.clone(), PIECE);
            let kept = Kept { from, columns };
            let piece = piece(&value.name);
            steps.push(Step::Needs { piece, kept });
        }
        if values.iter().any(|v| v.name == value.name) {
            continue;
        }
        // A value read in several places is read in one way.
        let mut reads = read.iter().filter(|r| r.0.0 == *id);
        let whole = value.row.is_multiple_of(4)
            && reads.all(|r| r.0.1.is_multiple_of(4) && !is_chosen(&r.1.name));
        let four = by_piece && value.kind.read_as() == Kind::Half && whole;
        values.push(Value {
            name: value.name.clone(),
            place: Place::Memory { rows: value.rows },
            kind: if four {
                Kind::Half4
            } else {
                value.kind.read_as()
            },
            row: value.row,
            below: value.below,
            scaled: None,
        });
    }
    let run = |part: &str, arguments| Step::Run {
        kernel: name.clone(),
        part: part.to_string(),
        arguments,
    };
    let mut settings = BTreeMap::new();
    let (mut groups, mut asks) = (vec![], vec![]);
    if let Some(added) = added {
        settings.insert("added".to_string(), added.to_string());
        steps.push(run("total", vec![call("row")]));
        groups.push((index("row"), result.rows));
    } else if by_piece {
        steps.push(run("piece", vec![row.clone(), column.clone()]));
        steps.push(Step::Gives(piece(&result.name)));
        groups.push((index("row"), result.rows));
        groups.push((index("part"), result.row / PIECE));
        let first = Expression::pair(call("part"), SizeSign::Times, Expression::Number(PIECE));
        asks = vec![(index("r"), call("row")), (index("c"), first)];
    } else {
        // Each thread does one number, and the last group can hold too many threads.
        let count = result.row * result.rows;
        settings.insert("width".to_string(), result.row.to_string());
        settings.insert("count".to_string(), count.to_string());
        steps.push(run("each", vec![call("part")]));
        groups.push((index("part"), count.div_ceil(THREADS)));
    }
    let names = ports.iter().map(|p| p.name.clone());
    let names = names.filter(|n| n != "result" && !is_place(n)).collect();
    let schedule = Schedule {
        kernels: vec![Kernel {
            source: "formula".to_string(),
            formula: Some((names, formula.clone())),
            name,
            settings,
        }],
        values,
        links,
        groups,
        asks,
        steps,
    };
    Some(schedule.stored_as(program))
}
