//! The references of all the operations, applied to a whole program.

use crate::{EXACT, Expected, wide};
use std::collections::BTreeMap;
use trognon_gen::{
    operation::Role,
    program::{Applied, Columns, Id, Program, Rows, View},
    schedule::{Kind, SHARED},
    text::Expression,
};
use trognon_spec::{
    attention::attention_reference,
    choice::{choice_reference, sum_reference},
    dot::dot_reference,
    formats::{eighth, nearest_eighth, nearest_power, nearest_quarter, power, quarter},
    formula::formula_reference,
    linear_attention::{Correction, Token, linear_attention_reference},
    rms_norm::rms_norm_reference,
    tolerance::{self, F16, F32},
};

/// The places of the numbers that a view shows, row by row. This is calculated here again, and not
/// taken from the code that writes schedules, so that a mistake there shows.
fn places(program: &Program, all: &[Vec<f64>], id: usize, view: &View) -> Vec<Vec<usize>> {
    let width = |id: usize| program.values[id].row as usize;
    let whole = |id: usize| all[id].iter().map(|p| *p as usize);
    let of_all = 0..program.values[id].rows as usize;
    let rows: Vec<usize> = match view.rows {
        None => of_all.collect(),
        Some(Rows::Repeated(times)) => of_all.flat_map(|r| vec![r; times as usize]).collect(),
        Some(Rows::Chosen { by, of }) => {
            let of = of as usize;
            whole(by).flat_map(|p| p * of..(p + 1) * of).collect()
        }
    };
    let columns: Vec<Vec<usize>> = match view.columns {
        None => vec![(0..width(id)).collect()],
        Some(Columns::Part { from, count }) => {
            vec![(from as usize..(from + count) as usize).collect()]
        }
        Some(Columns::Chosen(by)) => {
            let all: Vec<usize> = whole(by).collect();
            all.chunks(width(by)).map(<[usize]>::to_vec).collect()
        }
    };
    // A single row serves for every row of places.
    let rows = match rows[..] {
        [row] => vec![row; columns.len()],
        _ => rows,
    };
    let row = |(i, row): (usize, usize)| {
        let columns = &columns[i % columns.len()];
        columns.iter().map(|c| row * width(id) + c).collect()
    };
    rows.into_iter().enumerate().map(row).collect()
}

/// What an operation reads of each value, row by row. Nothing for those that it only gives.
pub fn read(program: &Program, all: &[Vec<f64>], applied: &Applied) -> Vec<Vec<Vec<f64>>> {
    read_from(program, all, applied, all)
}

/// The same places, read in other numbers than those of `all`.
fn read_from(
    program: &Program,
    all: &[Vec<f64>],
    applied: &Applied,
    numbers: &[Vec<f64>],
) -> Vec<Vec<Vec<f64>>> {
    let ports = applied.operation.ports.iter().enumerate();
    let read = |(p, port): (usize, &trognon_gen::operation::Port)| {
        let id = applied.values[p];
        if port.role == Role::Gives {
            return vec![];
        }
        let places = places(program, all, id, &applied.views[p]);
        let row = |row: Vec<usize>| row.into_iter().map(|at| numbers[id][at]).collect();
        places.into_iter().map(row).collect()
    };
    ports.map(read).collect()
}

/// The number that a code stands for. Nothing for a code that holds no number, and for the types
/// whose numbers are not codes.
pub fn number_of(kind: Kind, code: u8) -> Option<f64> {
    match kind {
        Kind::Quarter => quarter(code),
        Kind::Eighth => Some(eighth(code)),
        Kind::Power => power(code),
        _ => None,
    }
}

/// The numbers that these codes stand for. A code that holds no number gives an invalid number.
pub fn decoded(kind: Kind, bytes: &[u8]) -> Vec<f64> {
    let number = |code| number_of(kind, code).unwrap_or(f64::NAN);
    match kind {
        Kind::Eighth => {
            let two = |b: &u8| [number(b & 15), number(b >> 4)];
            bytes.iter().flat_map(two).collect()
        }
        _ => bytes.iter().map(|b| number(*b)).collect(),
    }
}

/// The code of the number of this type that is the nearest to `x`.
pub fn code_of(kind: Kind, x: f64) -> u8 {
    match kind {
        Kind::Quarter => nearest_quarter(x),
        Kind::Eighth => nearest_eighth(x),
        Kind::Power => nearest_power(x),
        _ => panic!("{} numbers are not codes", kind.name()),
    }
}

/// The numbers that a program gives. Those of 8 and 4 bits come as codes, and leave multiplied by
/// their powers of two, when they have some.
pub fn given_numbers(program: &Program, given: &[Vec<f32>]) -> Vec<Vec<f64>> {
    let mut all: Vec<Vec<f64>> = vec![vec![]; program.values.len()];
    for (id, numbers) in program.given.iter().zip(given) {
        all[*id] = wide(numbers);
    }
    for id in &program.given {
        let kind = program.values[*id].kind;
        if kind.is_code() {
            all[*id]
                .iter_mut()
                .for_each(|x| *x = number_of(kind, *x as u8).unwrap());
        }
    }
    for id in &program.given {
        if let Some(powers) = &program.values[*id].scaled {
            let powers = all[program.named(powers).unwrap()].clone();
            let numbers = all[*id].iter_mut().enumerate();
            numbers.for_each(|(i, x)| *x *= powers[i / SHARED as usize]);
        }
    }
    all
}

/// The program by the references. `stored` is what becomes of a number between two operations. The
/// accepted errors are not added from one operation to the next. After many operations they can
/// become infinite, and a formula then gives no number.
pub fn reference(
    program: &Program,
    given: &[Vec<f32>],
    stored: impl Fn(Kind, f64) -> f64,
) -> Vec<Vec<f64>> {
    let no_error = |_, all: &[Expected]| vec![0.0; all.len()];
    let all = calculated(program, given, stored, no_error, &BTreeMap::new()).into_iter();
    all.map(|v| v.into_iter().map(|x| x.result).collect())
        .collect()
}

/// The same, with the error accepted from the last operation that wrote each number. Only formulas
/// also count the errors of the operations before. When one of these errors is infinite, the formula
/// gives no number.
pub fn expected(
    program: &Program,
    given: &[Vec<f32>],
    stored: impl Fn(Kind, f64) -> f64,
) -> Vec<Vec<Expected>> {
    let errors = |kind, all: &[Expected]| all.iter().map(|x| error(kind, x)).collect();
    calculated(program, given, stored, errors, &BTreeMap::new())
}

/// The program by the references, where the lines that follow a value of `seen` read its numbers
/// from `seen`. A tiny error can change a code or a choice, and then everything after it.
///
/// Gives all the values as the references calculate them, those of `seen` too, so that the caller
/// can judge these. In the accepted error of a formula, each number that an operation wrote before
/// can be wrong by `share` of the size of its value. Codes and whole numbers count as exact.
pub fn following(
    program: &Program,
    given: &[Vec<f32>],
    stored: impl Fn(Kind, f64) -> f64,
    share: f64,
    seen: &BTreeMap<Id, Vec<f64>>,
) -> Vec<Vec<Expected>> {
    let errors = |kind: Kind, all: &[Expected]| {
        let squares: f64 = all.iter().map(|x| x.result * x.result).sum();
        let size = (squares / all.len() as f64).sqrt();
        let is_stored = kind.is_code() || kind == Kind::Whole;
        vec![if is_stored { 0.0 } else { share * size }; all.len()]
    };
    calculated(program, given, stored, errors, seen)
}

/// What the functions above share. `left` says how far each number of a value may already be from the
/// right one when a formula reads it.
fn calculated(
    program: &Program,
    given: &[Vec<f32>],
    stored: impl Fn(Kind, f64) -> f64,
    left: impl Fn(Kind, &[Expected]) -> Vec<f64>,
    seen: &BTreeMap<Id, Vec<f64>>,
) -> Vec<Vec<Expected>> {
    let mut all = given_numbers(program, given);
    let given = |numbers: &Vec<f64>| numbers.iter().map(|x| exact(*x)).collect();
    let mut found: Vec<Vec<Expected>> = all.iter().map(given).collect();
    let mut errors: Vec<Vec<f64>> = all.iter().map(|v| vec![0.0; v.len()]).collect();
    for applied in &program.operations {
        let errors_read = read_from(program, &all, applied, &errors);
        let made = calculate(applied, &read(program, &all, applied), &errors_read);
        let ports = &applied.operation.ports;
        let written = (0..ports.len()).filter(|p| ports[*p].role != Role::Takes);
        for (port, mut made) in written.zip(made) {
            let id = applied.values[port];
            let kind = program.values[id].kind;
            // `calculate` has already rounded the numbers of 8 and 4 bits to their format.
            if !kind.is_code() {
                made.iter_mut()
                    .for_each(|x| x.result = stored(kind, x.result));
            }
            let view = &applied.views[port];
            if view.is_whole() {
                found[id] = made;
            } else {
                for (at, x) in places(program, &all, id, view)
                    .concat()
                    .into_iter()
                    .zip(made)
                {
                    found[id][at] = x;
                }
            }
            all[id] = match seen.get(&id) {
                Some(seen) => seen.clone(),
                None => found[id].iter().map(|x| x.result).collect(),
            };
            errors[id] = left(kind, &found[id]);
        }
    }
    found
}

/// How far a number may be from the right one once it has passed to another operation, through
/// memory or not.
fn error(kind: Kind, x: &Expected) -> f64 {
    if x.tolerance == EXACT {
        return 0.0;
    }
    match kind {
        // Too large for 16 bits when it goes through memory, so nothing can be asked.
        Kind::Half if !(x.result.abs() + x.tolerance <= 65000.0) => f64::INFINITY,
        Kind::Half => x.tolerance + tolerance::stored(F16, x.result),
        // 16 bits hold these numbers exactly.
        Kind::Quarter | Kind::Eighth => x.tolerance,
        _ => x.tolerance + tolerance::stored(F32, x.result),
    }
}

fn exact(result: f64) -> Expected {
    Expected::new(result, EXACT)
}

/// The results of one operation on what it reads, each with the error accepted from a kernel, in
/// the order of the values that it writes. `errors` is how far the numbers that it reads may already
/// be from the right ones. Only formulas use it.
fn calculate(
    applied: &Applied,
    read: &[Vec<Vec<f64>>],
    errors: &[Vec<Vec<f64>>],
) -> Vec<Vec<Expected>> {
    let ports = &applied.operation.ports;
    let rows = |port: usize| read[port].clone();
    let row = |port: usize| read[port][0].len();
    let size = |name: &str| -> usize { applied.sizes[name].parse().unwrap() };
    let dot =
        |a: &Vec<f64>, b: &Vec<f64>| Expected::new(dot_reference(a, b), tolerance::dot(F32, a, b));
    // Where the operation does not say what the result is.
    let nothing = || Expected::new(f64::NAN, f64::INFINITY);
    match &applied.operation.name[..] {
        "formula" | "sum" => {
            let own = applied.operation.formula.as_ref().unwrap();
            let formula = own.formula.with(&|n| n.parse::<f64>().unwrap());
            let result = ports.last().unwrap();
            let result_kind = result.kind;
            let size = |e: &Expression| e.size(&applied.sizes).unwrap() as usize;
            let across = own.added.map_or(size(&result.row), |a| a as usize);
            let numbers = (0..across * size(&result.rows)).map(|i| {
                // One row, or one number, can serve for all.
                let number = |rows: &Vec<Vec<f64>>| {
                    let row = &rows[i / across % rows.len()];
                    row[i % across % row.len()]
                };
                let numbers: Vec<f64> = read[..ports.len() - 1].iter().map(number).collect();
                let errors: Vec<f64> = errors[..ports.len() - 1].iter().map(number).collect();
                if errors.contains(&f64::INFINITY) {
                    return nothing();
                }
                let Some(result) = formula_reference(&formula, &numbers) else {
                    return nothing();
                };
                let tolerance = tolerance::formula(F32, &formula, &numbers, &errors, result);
                if result.is_nan() || tolerance.is_nan() {
                    return nothing();
                }
                if !result_kind.is_code() {
                    return Expected::new(result, tolerance);
                }
                let near =
                    |x: f64| number_of(result_kind, code_of(result_kind, x)).expect("a number");
                let right = near(result);
                let (low, high) = tolerance::nearest(near, result, tolerance);
                Expected {
                    between: Some((low, high)),
                    ..Expected::new(right, (right - low).max(high - right))
                }
            });
            let numbers: Vec<Expected> = numbers.collect();
            let sum = |row: &[Expected]| {
                let numbers = row.iter().map(|x| x.result).collect();
                let errors: Vec<f64> = row.iter().map(|x| x.tolerance).collect();
                Expected::new(
                    sum_reference(&numbers),
                    tolerance::sum_of(F32, &numbers, &errors),
                )
            };
            vec![match own.added {
                Some(_) => numbers.chunks(across).map(sum).collect(),
                None => numbers,
            }]
        }
        "matrix_product" => {
            let (together, columns, right) = (size("together"), size("columns"), rows(1));
            let row = |(r, left): (usize, Vec<f64>)| {
                let matrix = &right[r / together * columns..][..columns];
                matrix.iter().map(|b| dot(&left, b)).collect::<Vec<_>>()
            };
            vec![rows(0).into_iter().enumerate().flat_map(row).collect()]
        }
        "choose" => {
            let count = size("count");
            let places = rows(0).into_iter().zip(rows(1)).flat_map(|(x, among)| {
                let chosen = choice_reference(&x[..among[0] as usize].to_vec(), count);
                let places = (0..chosen.len()).filter(|p| chosen[*p]);
                let mut places: Vec<f64> = places.map(|p| p as f64).collect();
                places.resize(count, 0.0);
                places
            });
            vec![places.map(exact).collect()]
        }
        "attention" => {
            let (keys, values, key) = (rows(1), rows(2), row(1));
            let result = rows(0).into_iter().enumerate().flat_map(|(t, queries)| {
                let many = size("rows").min(rows(3)[t][0] as usize);
                // The operation asks for at least one row.
                if many == 0 {
                    let count = queries.len() / key * row(2);
                    return (0..count).map(|_| nothing()).collect();
                }
                let first = t / size("readers") * size("rows");
                let keys = keys[first..][..many].to_vec();
                let values = &values[first..][..many];
                let column = |i: usize| values.iter().map(|v| v[i]).collect::<Vec<_>>();
                let heads = queries.chunks(key).flat_map(|q| {
                    let number = |i: usize| {
                        let (q, column) = (q.to_vec(), column(i));
                        Expected::new(
                            attention_reference(&q, &keys, &column),
                            tolerance::attention(F32, &q, &keys, &column),
                        )
                    };
                    (0..row(2)).map(number).collect::<Vec<_>>()
                });
                heads.collect::<Vec<_>>()
            });
            vec![result.collect()]
        }
        "mix" => {
            let count = row(1);
            let result = (0..rows(1).len() * row(0)).map(|i| {
                let (r, column) = (i / row(0), i % row(0));
                let terms = read[0][r * count..][..count].iter().map(|s| s[column]);
                dot(&terms.collect(), &read[1][r])
            });
            vec![result.collect()]
        }
        "rms_norm" => {
            let (group, floor) = (size("group"), applied.sizes["floor"].parse().unwrap());
            let scale: Vec<Vec<f64>> = read[1][0].chunks(group).map(<[f64]>::to_vec).collect();
            let all = read[0].concat();
            let groups = all.chunks(group).enumerate().flat_map(|(i, x)| {
                let (x, scale) = (x.to_vec(), &scale[i % scale.len()]);
                let results = rms_norm_reference(&x, scale, floor);
                let tolerances = tolerance::rms_norm(F32, &x, scale, floor, &vec![0.0; group]);
                let both = results.into_iter().zip(tolerances);
                let both = both.map(|(result, tolerance)| Expected::new(result, tolerance));
                both.collect::<Vec<_>>()
            });
            vec![groups.collect()]
        }
        "short_convolution" => {
            let (input, weights, before) = (rows(0), rows(1), rows(2));
            let all = [&before[..], &input[..]].concat();
            let column =
                |rows: &[Vec<f64>], c: usize| -> Vec<f64> { rows.iter().map(|r| r[c]).collect() };
            let result = (0..input.len()).flat_map(|r| {
                let near = &all[r..][..weights.len()];
                let number = |c| dot(&column(&weights, c), &column(near, c));
                (0..row(0)).map(number).collect::<Vec<_>>()
            });
            let kept = all[input.len()..].concat();
            vec![kept.into_iter().map(exact).collect(), result.collect()]
        }
        "linear_attention" => {
            let (queries, keys, values, keep, strength) =
                (rows(0), rows(1), rows(2), rows(3), rows(4));
            let (key, corrections) = (row(5), size("corrections"));
            let (each, states) = (size("values_per_head"), size("states"));
            let mut columns = vec![];
            let mut kept = vec![];
            for (s, state) in rows(5).into_iter().enumerate() {
                let (head, value) = (s / each, s % each);
                let tokens = (0..queries.len()).map(|t| Token {
                    query: queries[t][head * key..][..key].to_vec(),
                    keep: keep[t][head],
                    corrections: (head * corrections..(head + 1) * corrections)
                        .map(|c| Correction {
                            key: keys[t][c * key..][..key].to_vec(),
                            value: values[t][c * each + value],
                            strength: strength[t][c],
                        })
                        .collect(),
                });
                let tokens: Vec<_> = tokens.collect();
                let (tolerances, last) = tolerance::linear_attention(F32, &state, &tokens);
                let (results, state) = linear_attention_reference(state, &tokens);
                columns.push((results, tolerances));
                let tolerance = last;
                kept.extend(
                    state
                        .into_iter()
                        .map(|result| Expected::new(result, tolerance)),
                );
            }
            let result = (0..queries.len() * states).map(|i| {
                let (results, tolerances) = &columns[i % states];
                Expected::new(results[i / states], tolerances[i / states])
            });
            vec![kept, result.collect()]
        }
        other => panic!("no reference for {other}"),
    }
}
