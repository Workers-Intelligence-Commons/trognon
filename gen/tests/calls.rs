//! What the functions of the C interface build, one call at a time.

use std::collections::BTreeMap;
use trognon_gen::{
    calls::{Calls, Variable},
    formula::{Formula, Function, Sign, Written},
    mistake::MistakeKind,
    operation::{self, Operations},
    program::{Columns, Id, Program, Rows, View},
    schedule::Kind,
};

fn operations() -> Operations {
    operation::read(&trognon_spec::OPERATIONS).unwrap()
}

/// What a program is, whatever the names and the numbers of its values.
fn shape(program: &Program) -> String {
    let mut order: Vec<Id> = vec![];
    let mut said = String::new();
    let mut number = |id: Id| {
        let at = order.iter().position(|o| *o == id).unwrap_or_else(|| {
            order.push(id);
            order.len() - 1
        });
        let value = &program.values[id];
        format!("{at}: {:?}", value.shape())
    };
    for applied in &program.operations {
        said += &format!("{} {:?}\n", applied.operation.name, applied.sizes);
        said += &format!("  {:?}\n", applied.operation.formula);
        for (id, view) in applied.values.iter().zip(&applied.views) {
            let places: Vec<_> = view.places().map(&mut number).collect();
            let plain = view.renumbered(&|_| 0);
            said += &format!("  {} {plain:?} {places:?}\n", number(*id));
        }
    }
    let results: Vec<_> = program.results.iter().map(|r| number(*r)).collect();
    said + &format!("wants {results:?}")
}

fn same(calls: Calls, text: &str) {
    let text = format!("trognon program 1\n{text}");
    let program = Program::parse(&text, &operations()).unwrap_or_else(|m| panic!("{m}"));
    let ended = calls.end().unwrap();
    assert_eq!(shape(&ended.program), shape(&program), "\n{text}");
}

fn half(calls: &mut Calls, row: u32, rows: u32) -> Variable {
    calls.give(Kind::Half, [row, rows], None, None).unwrap()
}

fn swish(calls: &mut Calls, x: Variable) -> Variable {
    let one = calls.number(1.0).unwrap();
    let opposite = calls.opposite(x).unwrap();
    let exp = calls.of(Function::Exp, opposite).unwrap();
    let below = calls.pair(one, Sign::Plus, exp).unwrap();
    calls.pair(x, Sign::Over, below).unwrap()
}

#[test]
fn signs_that_follow_one_another_become_one_formula() {
    let mut calls = Calls::default();
    let x = half(&mut calls, 64, 4);
    let y = swish(&mut calls, x);
    calls.want(y).unwrap();
    same(calls, "give x half 64 x 4\nwant y = x / (1 + exp(-x))");
}

/// A formula in place of a value that an operation takes, and rows that go in what comes from
/// outside.
#[test]
fn a_layer_is_the_same_as_its_text() {
    let known = operations();
    let mut calls = Calls::default();
    let x = half(&mut calls, 64, 2);
    let weights = half(&mut calls, 64, 32);
    let memory = half(&mut calls, 32, 100);
    let place = calls.give(Kind::Whole, [2, 1], Some(100), None).unwrap();
    let turn = calls.give(Kind::Single, [32, 100], None, None).unwrap();
    let product = &known["matrix_product"];
    let two = calls.number(2.0).unwrap();
    let twice = calls.pair(x, Sign::Times, two).unwrap();
    let key = calls.apply(product, &[twice, weights], &[1.0]).unwrap()[0];
    let turn = calls.rows(turn, place, 1).unwrap();
    let turned = calls.pair(key, Sign::Times, turn).unwrap();
    let rows = calls.rows(memory, place, 1).unwrap();
    calls.put(rows, turned).unwrap();
    let part = calls.part(memory, 8, 24).unwrap();
    let total = calls.sum(part).unwrap();
    let total = calls.pair(total, Sign::Plus, two).unwrap();
    let total = calls.stored(Kind::Single, total).unwrap();
    calls.want(total).unwrap();
    same(
        calls,
        "give x half 64 x 2
give weights half 64 x 32
give memory half 32 x 100
give place whole 2 x 1 below 100
give turn single 32 x 100
key = matrix_product(x * 2, weights)
memory[rows place] = key * turn[rows place]
want total = single(sum(memory[8 to 24]) + 2)",
    );
}

/// The order of the calls does not change what a formula reads.
#[test]
fn what_something_else_reads_is_stored_for_everyone() {
    for want_first in [false, true] {
        let mut calls = Calls::default();
        let x = half(&mut calls, 64, 4);
        let y = calls.of(Function::Tanh, x).unwrap();
        if want_first {
            calls.want(y).unwrap();
        }
        let z = calls.pair(y, Sign::Times, x).unwrap();
        calls.want(z).unwrap();
        if !want_first {
            calls.want(y).unwrap();
        }
        let program = calls.end().unwrap().program;
        assert_eq!(program.operations.len(), 2);
        let kinds = program.values.iter().map(|v| v.kind);
        assert!(kinds.eq([Kind::Half; 3]));
    }
}

/// An operation from outside is applied like the others, and what it changes is a result.
#[test]
fn a_state_is_a_result() {
    let known = operations();
    let mut calls = Calls::default();
    let q = half(&mut calls, 8, 5);
    let x = half(&mut calls, 64, 5);
    let one = |calls: &mut Calls| calls.give(Kind::Single, [1, 5], None, None).unwrap();
    let (keep, strength) = (one(&mut calls), one(&mut calls));
    let state = calls.give(Kind::Single, [8, 64], None, None).unwrap();
    let operation = &known["linear_attention"];
    let values = [q, q, x, keep, strength, state];
    let made = calls.apply(operation, &values, &[]).unwrap();
    calls.want(made[0]).unwrap();
    let ended = calls.end().unwrap();
    assert_eq!(ended.program.results.len(), 2);
    assert!(
        ended
            .program
            .results
            .contains(&ended.values[state].unwrap())
    );

    let mut calls = Calls::default();
    let state = calls.give(Kind::Single, [8, 64], None, None).unwrap();
    let made = calls.apply(operation, &[state; 6], &[]);
    assert!(made.is_err());
}

/// Everything that a call can refuse, with what it says.
#[test]
fn a_call_says_what_is_wrong() {
    type Call = fn(&mut Calls, [Variable; 5]) -> Result<(), MistakeKind>;
    let calls: Vec<(Call, &str)> = vec![
        (
            |c, [x, y, ..]| c.pair(x, Sign::Plus, y).map(|_| ()),
            "`b` is 32 x 4 and `a` is 64 x 4. The values of a formula need the same size, or 1 in its place",
        ),
        (
            |c, [x, y, ..]| {
                let product = operations()["matrix_product"].clone();
                c.apply(&product, &[x, y], &[1.0]).map(|_| ())
            },
            "`left` has 64 numbers in a row, so `right` needs 64 numbers in a row, but it has 32",
        ),
        (
            |c, [x, ..]| {
                let norm = operations()["rms_norm"].clone();
                c.apply(&norm, &[x, x], &[f64::NAN]).map(|_| ())
            },
            "NaN cannot stand here. A number of an operation cannot be below zero, and all numbers have to fit in 32 bits",
        ),
        (
            |c, [x, _, places, ..]| c.rows(x, places, 1).map(|_| ()),
            "`x` has 4 rows, so `chosen` needs numbers below 4, but its numbers are below 9",
        ),
        (
            |c, [x, ..]| c.part(x, 60, 65).map(|_| ()),
            "`x` has 64 numbers in a row, so a part of it is for example `x[0 to 64]`",
        ),
        (
            |c, [x, ..]| {
                let part = c.part(x, 0, 8)?;
                c.part(part, 0, 4).map(|_| ())
            },
            "`x` is already a part of a value, chosen in the same way. `trognon_stored` makes a value of it",
        ),
        (
            |c, [x, ..]| {
                let part = c.part(x, 0, 8)?;
                c.want(part)
            },
            "`value` is only a part of a value. `trognon_stored` makes a value of it",
        ),
        (
            |c, _| {
                let two = c.number(2.0)?;
                c.want(two)
            },
            "`value` is made of numbers alone, and holds no value of the program",
        ),
        (
            |c, [x, y, ..]| c.put(x, y),
            "this result is half 32 x 4, so it cannot take the place of `memory`, which is half 64 x 4. Give it another name",
        ),
        (
            |c, [x, ..]| {
                let y = c.of(Function::Exp, x)?;
                c.put(y, x)
            },
            "a result can only go in a value that comes from outside, and `memory` does not",
        ),
        (
            |c, _| c.give(Kind::Half, [0, 4], None, None).map(|_| ()),
            "`row` has to be above zero",
        ),
        (
            |c, _| c.give(Kind::Half, [65536, 65536], None, None).map(|_| ()),
            "`the new value` takes 4 GB or more, which is too much for one value",
        ),
        (
            |c, [.., powers]| c.give(Kind::Half, [64, 4], None, Some(powers)).map(|_| ()),
            "only `quarter` and `eighth` numbers can be multiplied by powers, and these are `half`",
        ),
        (
            |c, [.., powers]| {
                c.give(Kind::Eighth, [64, 4], None, Some(powers))?;
                let two = c.number(2.0)?;
                let y = c.pair(powers, Sign::Times, two)?;
                let y = c.stored(Kind::Power, y)?;
                c.put(powers, y)
            },
            "`memory` holds the powers of another value, so nothing can change it",
        ),
    ];
    for (call, message) in calls {
        let mut calls = Calls::default();
        let x = half(&mut calls, 64, 4);
        let y = half(&mut calls, 32, 4);
        let places = calls.give(Kind::Whole, [3, 1], Some(9), None).unwrap();
        let single = calls.give(Kind::Single, [64, 4], None, None).unwrap();
        let powers = calls.give(Kind::Power, [2, 4], None, None).unwrap();
        let mistake = call(&mut calls, [x, y, places, single, powers]).unwrap_err();
        assert_eq!(mistake.to_string(), message);
    }
    let mut calls = Calls::default();
    half(&mut calls, 64, 4);
    assert_eq!(calls.end().err(), Some(MistakeKind::NothingWanted));
}

/// A long chain where each formula reads the one before twice would double at each step.
#[test]
fn a_formula_does_not_grow_without_end() {
    let mut calls = Calls::default();
    let mut x = half(&mut calls, 64, 4);
    for _ in 0..200 {
        x = calls.pair(x, Sign::Plus, x).unwrap();
    }
    let mut y = x;
    for _ in 0..40 {
        let other = half(&mut calls, 64, 4);
        y = calls.pair(y, Sign::Plus, other).unwrap();
    }
    calls.want(y).unwrap();
    let program = calls.end().unwrap().program;
    assert!(program.operations.len() < 60);
    assert!(program.operations.iter().all(|o| o.values.len() <= 13));
    let stored = program.operations.iter().rev().skip(1);
    for applied in stored {
        let result = *applied.values.last().unwrap();
        assert_eq!(program.values[result].kind, Kind::Single);
    }
}

/// Draws whole numbers from 0, below another one.
struct Random(u64);

impl Random {
    fn below(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % below
    }
}

const ROW: usize = 3;
const ROWS: usize = 4;
const SIDE: i64 = 1 << 20;

/// Numbers of the test. What is stored in 16 bits loses its last bits, so any difference in what is
/// stored, or when, shows in the results.
fn rounded(kind: Kind, x: i64) -> i64 {
    if kind == Kind::Half { x & !3 } else { x }
}

fn signed(sign: Sign, a: i64, b: i64) -> i64 {
    match sign {
        Sign::Plus => (a + b) % SIDE,
        Sign::Minus => (a - b) % SIDE,
        Sign::Times => (a * b) % SIDE,
        _ => a.max(b),
    }
}

const SIGNS: [Sign; 4] = [Sign::Plus, Sign::Minus, Sign::Times, Sign::Largest];

/// One call, on the variables made before.
#[derive(Debug, Clone, Copy)]
enum Call {
    Pair(usize, Sign, usize),
    /// `rms_norm` stands here for any operation: it reads its first value and gives another one.
    Operation(usize),
    /// Reads the rows of a variable at the places of the test.
    Rows(usize),
    Put(usize, usize),
    PutRows(usize, usize),
    Want(usize),
    Single(usize),
}

type Numbers = Vec<i64>;

fn at_places(x: &Numbers, places: &[usize]) -> Numbers {
    places
        .iter()
        .flat_map(|p| x[p * ROW..(p + 1) * ROW].to_vec())
        .collect()
}

fn operation_on(x: &Numbers) -> Numbers {
    x.iter()
        .rev()
        .map(|x| rounded(Kind::Half, x * 3 + 1))
        .collect()
}

/// Calculates each call when it comes, as the record says: what something else than a formula reads
/// is stored in 16 bits, for all that read it. Gives the last numbers of each variable.
fn one_by_one(calls: &[Call], given: &[Numbers], places: &[usize]) -> Vec<Numbers> {
    let mut read = vec![false; calls.len() + given.len()];
    // A view is read when it is made, and its variable leads to the value that it reads.
    let mut count = given.len();
    for call in calls {
        match call {
            Call::Operation(x) | Call::Rows(x) | Call::Want(x) => read[*x] = true,
            Call::Put(m, x) | Call::PutRows(m, x) => (read[*m], read[*x]) = (true, true),
            _ => {}
        }
        count += matches!(
            call,
            Call::Pair(..) | Call::Operation(_) | Call::Rows(_) | Call::Single(_)
        ) as usize;
    }
    assert!(count <= read.len());
    let mut numbers: Vec<Numbers> = given.to_vec();
    // The variable that a view reads.
    let mut views: BTreeMap<usize, usize> = BTreeMap::new();
    for call in calls {
        let see = |x: usize, numbers: &[Numbers]| match views.get(&x) {
            Some(from) => at_places(&numbers[*from], places),
            None => numbers[x].clone(),
        };
        match *call {
            Call::Pair(a, sign, b) => {
                let (a, b) = (see(a, &numbers), see(b, &numbers));
                let kind = if read[numbers.len()] {
                    Kind::Half
                } else {
                    Kind::Single
                };
                let pairs = a.iter().zip(&b);
                let made = pairs.map(|(a, b)| rounded(kind, signed(sign, *a, *b)));
                numbers.push(made.collect());
            }
            Call::Operation(x) => {
                let made = operation_on(&see(x, &numbers));
                numbers.push(made);
            }
            Call::Rows(x) => {
                views.insert(numbers.len(), x);
                numbers.push(vec![]);
            }
            Call::Single(x) => {
                let made = see(x, &numbers);
                numbers.push(made);
            }
            Call::Put(m, x) => numbers[m] = see(x, &numbers),
            Call::PutRows(m, x) => {
                let x = see(x, &numbers);
                for (row, place) in places.iter().enumerate() {
                    numbers[m][place * ROW..(place + 1) * ROW]
                        .copy_from_slice(&x[row * ROW..(row + 1) * ROW]);
                }
            }
            Call::Want(_) => {}
        }
    }
    numbers
}

fn formula_of(formula: &Written, read: &dyn Fn(usize) -> i64) -> i64 {
    match formula {
        Formula::Value(i) => read(*i),
        Formula::Pair(a, sign, b) => signed(*sign, formula_of(a, read), formula_of(b, read)),
        _ => panic!("the test does not write this"),
    }
}

/// Calculates a program, where each result is stored in the format of its value.
fn run(program: &Program, given: &[Numbers], places: &[usize]) -> Vec<Numbers> {
    let mut numbers = vec![vec![]; program.values.len()];
    let whole = |id: &&Id| program.values[**id].below.is_none();
    for (id, given) in program.given.iter().filter(whole).zip(given) {
        numbers[*id] = given.clone();
    }
    for applied in &program.operations {
        let see = |i: usize| match applied.views[i] {
            View {
                rows: Some(Rows::Chosen { .. }),
                columns: None,
            } => at_places(&numbers[applied.values[i]], places),
            View {
                rows: None,
                columns: None::<Columns>,
            } => numbers[applied.values[i]].clone(),
            view => panic!("the test does not write {view:?}"),
        };
        let last = applied.values.len() - 1;
        let made: Numbers = match &applied.operation.formula {
            Some(own) => {
                let inputs: Vec<Numbers> = (0..last).map(see).collect();
                let kind = program.values[applied.values[last]].kind;
                let at = |n: usize| formula_of(&own.formula, &|i| inputs[i][n]);
                (0..ROW * ROWS).map(|n| rounded(kind, at(n))).collect()
            }
            None => operation_on(&see(0)),
        };
        let result = applied.values[last];
        // A kernel can write some numbers before it reads others. Only a formula reads each number
        // before it writes it.
        let in_place = applied.operation.formula.is_some() && applied.is_whole(result);
        assert!(
            in_place || !applied.reads().contains(&result),
            "{program:#?}"
        );
        match applied.views[last].rows {
            None => numbers[result] = made,
            Some(_) => {
                for (row, place) in places.iter().enumerate() {
                    numbers[result][place * ROW..(place + 1) * ROW]
                        .copy_from_slice(&made[row * ROW..(row + 1) * ROW]);
                }
            }
        }
    }
    numbers
}

/// Joining formulas, leaving out what nobody needs and putting results directly in their place
/// change no number that the software can see.
#[test]
fn a_program_gives_what_its_calls_give_one_by_one() {
    let norm = operations()["rms_norm"].clone();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let (mut joined, mut direct, mut single) = (0, 0, 0);
    for _ in 0..20_000 {
        const GIVEN: usize = 3;
        let mut places: Vec<usize> = (0..ROWS).collect();
        for i in (1..ROWS).rev() {
            places.swap(i, random.below(i + 1));
        }
        let mut numbers = || {
            (0..ROW * ROWS)
                .map(|_| random.below(4000) as i64 * 4)
                .collect()
        };
        let given: Vec<Numbers> = (0..GIVEN).map(|_| numbers()).collect();

        let mut build = Calls::default();
        let size = [ROW as u32, ROWS as u32];
        for _ in 0..GIVEN {
            half(&mut build, size[0], size[1]);
        }
        // The variables of the test have other numbers, because these come between them.
        let chosen = build.give(Kind::Whole, [ROWS as u32, 1], Some(ROWS as u32), None);
        let chosen = chosen.unwrap();
        let scale = build.give(Kind::Half, [size[0], 1], None, None).unwrap();
        let mut variables: Vec<Variable> = (0..GIVEN).collect();
        // Whether each one can be read in another way, wanted, or put in a value of 16 bits.
        let (mut views, mut singles) = (vec![], vec![]);
        let mut calls: Vec<Call> = vec![];
        for step in 0..3 + random.below(14) {
            let any = |random: &mut Random| {
                let count = variables.len();
                // Often one of the last, so that formulas follow one another.
                match random.below(3) {
                    0 => random.below(count),
                    _ => count - 1 - random.below(count.min(3)),
                }
            };
            let (a, b) = (any(&mut random), any(&mut random));
            let (is_view, is_single) = (views.contains(&a), singles.contains(&a));
            let last = step > 12;
            let made = match random.below(12) {
                0..=4 => {
                    let sign = SIGNS[random.below(SIGNS.len())];
                    calls.push(Call::Pair(a, sign, b));
                    Some(build.pair(variables[a], sign, variables[b]).unwrap())
                }
                5 if !is_single => {
                    calls.push(Call::Operation(a));
                    let made = build.apply(&norm, &[variables[a], scale], &[1.0]);
                    Some(made.unwrap()[0])
                }
                6 if !is_view => {
                    calls.push(Call::Rows(a));
                    views.push(variables.len());
                    if is_single {
                        singles.push(variables.len());
                    }
                    Some(build.rows(variables[a], chosen, 1).unwrap())
                }
                7 if !is_single => {
                    calls.push(Call::Put(b % GIVEN, a));
                    build.put(variables[b % GIVEN], variables[a]).unwrap();
                    None
                }
                8 if !is_single => {
                    calls.push(Call::PutRows(b % GIVEN, a));
                    let rows = build.rows(variables[b % GIVEN], chosen, 1).unwrap();
                    build.put(rows, variables[a]).unwrap();
                    None
                }
                9 => {
                    calls.push(Call::Single(a));
                    singles.push(variables.len());
                    Some(build.stored(Kind::Single, variables[a]).unwrap())
                }
                _ if !is_view && !last => {
                    calls.push(Call::Want(a));
                    build.want(variables[a]).unwrap();
                    None
                }
                _ => None,
            };
            variables.extend(made);
        }
        let is_seen = |c: &Call| matches!(c, Call::Want(_) | Call::Put(..) | Call::PutRows(..));
        if !calls.iter().any(is_seen) {
            continue;
        }
        let expected = one_by_one(&calls, &given, &places);
        let ended = build.end().unwrap();
        let program = &ended.program;
        let mut inputs = given.clone();
        inputs.push(vec![4; ROW]);
        let got = run(program, &inputs, &places);
        for call in &calls {
            let (Call::Want(seen) | Call::Put(seen, _) | Call::PutRows(seen, _)) = call else {
                continue;
            };
            let id = ended.values[variables[*seen]].unwrap();
            assert!(program.results.contains(&id));
            assert_eq!(
                got[id], expected[*seen],
                "{seen} in {calls:?}\n{program:#?}"
            );
        }
        for applied in &program.operations {
            let result = *applied.values.last().unwrap();
            let own = applied.operation.formula.is_some();
            joined += (own && applied.values.len() > 3) as usize;
            direct += (!own && program.given.contains(&result)) as usize;
            single += (program.values[result].kind == Kind::Single) as usize;
        }
    }
    // The programs drawn really reach each of these.
    assert!(
        joined > 1000 && direct > 100 && single > 1000,
        "{joined} {direct} {single}"
    );
}

/// A result that fits in 16 bits can take too much memory in 32 bits.
#[test]
fn a_formula_kept_in_32_bits_still_has_to_fit() {
    let mut calls = Calls::default();
    let x = half(&mut calls, 32768, 32768);
    let other = half(&mut calls, 32768, 32768);
    let y = calls.of(Function::Exp, x).unwrap();
    // The formula cannot be joined to the next one, because what it reads changes between them.
    calls.put(x, other).unwrap();
    let z = calls.of(Function::Exp, y).unwrap();
    calls.want(z).unwrap();
    assert!(matches!(calls.end(), Err(MistakeKind::TooMuchMemory(_))));
}
