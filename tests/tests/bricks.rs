//! Every operation written with the others and with formulas: its bricks (ADR 0007).
//!
//! An operation enters only when the others cannot do it, or when they are measured too slow
//! together (ADR 0029). So the bricks must give the same numbers as the operation, and the kernels
//! of each backend must be faster than the bricks in a program of the repository.

mod common;
use common::{ON_THE_HARDWARE, programs_of_models};
use std::{collections::BTreeMap, time::Duration};
use trognon_gen::program::Program;
use trognon_tests::{
    Machine, Random, on_every_machine_that_says_times, operations, reference::reference,
};

/// The operations that the others cannot give. Only the owner of the repository adds one here.
const WITHOUT_BRICKS: [&str; 1] = ["choose"];

/// The bricks of the other operations. Those of an operation can only use the ones above it, and
/// those without bricks. So two operations can never be the bricks of each other.
const WITH_BRICKS: [(&str, Draw, From); 6] = [
    (
        "matrix_product",
        |any| matrix_product(any(6), any(4), any(4)),
        |of| (of("matrices") == 1).then(|| matrix_product(of("terms"), of("rows"), of("columns"))),
    ),
    (
        "mix",
        |any| mix(any(8), any(6), any(4)),
        |of| Some(mix(of("width"), of("count"), of("rows"))),
    ),
    (
        "rms_norm",
        |any| rms_norm(any(5), any(4), any(4)),
        |of| Some(rms_norm(of("group"), of("groups"), of("rows"))),
    ),
    (
        "short_convolution",
        |any| short_convolution(any(8), any(5), 1 + any(6)),
        |of| Some(short_convolution(of("width"), of("rows"), of("taps"))),
    ),
    (
        "attention",
        |any| attention(any(6), any(5), any(5), any(7), any(4)),
        |of| {
            let one = || {
                attention(
                    of("heads"),
                    of("key"),
                    of("value"),
                    of("rows"),
                    of("tokens"),
                )
            };
            (of("sets") == 1).then(one)
        },
    ),
    (
        "linear_attention",
        |any| linear_attention(any(3), any(4), any(3), any(3), any(3)),
        |of| {
            let each = of("values_per_head");
            let (heads, key, tokens) = (of("heads"), of("key"), of("tokens"));
            Some(linear_attention(
                heads,
                key,
                of("corrections"),
                each,
                tokens,
            ))
        },
    ),
];

/// Bricks for small sizes. The function that it receives draws a size from 1 to a limit.
type Draw = fn(&mut dyn FnMut(usize) -> usize) -> Bricks;
/// Bricks for the sizes of an operation in a program, received by their names. Nothing for several
/// matrices or several sets, which are the same calculation several times.
type From = fn(&dyn Fn(&str) -> usize) -> Option<Bricks>;

/// Bricks with more lines than this are not measured. They take long to prepare, and are slow.
const MOST_LINES: usize = 64;

/// One calculation written in two ways, which give results of the same names.
struct Bricks {
    sizes: String,
    /// What both programs take.
    given: String,
    operation: String,
    /// What only the bricks take: places, and numbers that are 0 or 1.
    tables: String,
    numbers: BTreeMap<String, Vec<f32>>,
    lines: String,
}

impl Bricks {
    fn new(sizes: String, given: &[String], operation: &str) -> Bricks {
        Bricks {
            sizes,
            given: given.iter().map(|g| format!("give {g}\n")).collect(),
            operation: operation.to_string(),
            tables: String::new(),
            numbers: BTreeMap::new(),
            lines: String::new(),
        }
    }

    fn line(&mut self, line: impl AsRef<str>) {
        self.lines += line.as_ref();
        self.lines += "\n";
    }

    /// The sum of these terms, a few in each line, because a formula cannot read many values.
    fn sum(&mut self, result: &str, count: usize, term: impl Fn(usize) -> String) {
        let terms: Vec<String> = (0..count).map(term).collect();
        let mut before = String::new();
        let groups = terms.chunks(4);
        let last = groups.len() - 1;
        for (i, group) in groups.enumerate() {
            let sum = before + &group.join(" + ");
            if i == last {
                self.line(format!("want {result} = {sum}"));
                return;
            }
            self.line(format!("part_{i} = single({sum})"));
            before = format!("part_{i} + ");
        }
    }

    /// Places in rows of `row`, all below `below`. `place` receives the row and the column.
    fn places(
        &mut self,
        name: &str,
        [row, rows, below]: [usize; 3],
        place: impl Fn(usize, usize) -> usize,
    ) {
        self.tables += &format!("give {name} whole {row} x {rows} below {below}\n");
        self.fill(name, [row, rows], place);
    }

    /// 1 where `is_one` says so, and 0 everywhere else.
    fn ones(&mut self, name: &str, [row, rows]: [usize; 2], is_one: impl Fn(usize, usize) -> bool) {
        self.tables += &format!("give {name} half {row} x {rows}\n");
        self.fill(name, [row, rows], |r, c| is_one(r, c) as usize);
    }

    fn fill(
        &mut self,
        name: &str,
        [row, rows]: [usize; 2],
        number: impl Fn(usize, usize) -> usize,
    ) {
        let all = (0..row * rows).map(|i| number(i / row, i % row) as f32);
        self.numbers.insert(name.to_string(), all.collect());
    }

    /// The program of the operation, and the one of the bricks.
    fn programs(&self) -> [Program; 2] {
        let Bricks { given, tables, .. } = self;
        [
            format!("trognon program 1\n{given}{}", self.operation),
            format!("trognon program 1\n{given}{tables}{}", self.lines),
        ]
        .map(|text| match Program::parse(&text, &operations()) {
            Ok(program) => program,
            Err(mistake) => panic!("{mistake:?} in\n{text}"),
        })
    }

    /// Numbers for all that a program takes. The same name always gets the same numbers.
    fn drawn(&self, program: &Program, seed: u64) -> Vec<Vec<f32>> {
        let numbers = |id: &usize| {
            let value = &program.values[*id];
            if let Some(numbers) = self.numbers.get(&value.name) {
                return numbers.clone();
            }
            let letters = value.name.bytes().enumerate();
            let name: u64 = letters.map(|(i, b)| (i as u64 + 1) * b as u64).sum();
            let mut random = Random(seed * 100_003 + name);
            let count = (value.row * value.rows) as usize;
            match value.below {
                // The only whole numbers that an operation takes here are the limits of attention,
                // which are at least 1.
                Some(below) => (0..count)
                    .map(|_| 1.0 + random.below(below as usize - 1) as f32)
                    .collect(),
                None => random.halves(count, 1.0),
            }
        };
        program.given.iter().map(numbers).collect()
    }
}

/// Each column of the result is a sum. It is put at its place in the row by a row that is 1 there.
fn matrix_product(terms: usize, rows: usize, columns: usize) -> Bricks {
    let mut b = Bricks::new(
        format!("{terms} x {rows} by {columns}"),
        &[
            format!("left half {terms} x {rows}"),
            format!("right half {terms} x {columns}"),
        ],
        "want y = matrix_product(left, right)",
    );
    for c in 0..columns {
        b.places(&format!("row_{c}"), [1, 1, columns], |_, _| c);
        b.ones(&format!("at_{c}"), [columns, 1], |_, i| i == c);
        b.line(format!("sum_{c} = sum(left * right[rows row_{c}])"));
    }
    b.sum("y", columns, |c| format!("sum_{c} * at_{c}"));
    b
}

fn mix(width: usize, count: usize, rows: usize) -> Bricks {
    let mut b = Bricks::new(
        format!("{count} streams of {width} x {rows}"),
        &[
            format!("streams half {width} x {}", count * rows),
            format!("weights single {count} x {rows}"),
        ],
        "want y = mix(streams, weights)",
    );
    for s in 0..count {
        let stream = format!("stream_{s}");
        b.places(&stream, [1, rows, count * rows], |r, _| r * count + s);
    }
    b.sum("y", count, |s| {
        format!("weights[{s} to {}] * streams[rows stream_{s}]", s + 1)
    });
    b
}

fn rms_norm(group: usize, groups: usize, rows: usize) -> Bricks {
    let width = group * groups;
    let mut b = Bricks::new(
        format!("{groups} groups of {group} x {rows}"),
        &[
            format!("x half {width} x {rows}"),
            format!("scale half {width} x 1"),
        ],
        &format!("want y = rms_norm(x, scale, floor = 0.000001, groups = {groups})"),
    );
    let mut sum = "sum(x * x)";
    if groups > 1 {
        b.ones("members", [width, groups], |g, i| i / group == g);
        b.places("group", [width, 1, groups], |_, i| i / group);
        b.line("squares = matrix_product(x * x, members)");
        sum = "squares[group]";
    }
    b.line(format!(
        "want y = x / sqrt({sum} / {group} + 0.000001) * scale"
    ));
    b
}

/// The rows from before and the new ones are put in one value, where each tap reads its rows.
fn short_convolution(width: usize, rows: usize, taps: usize) -> Bricks {
    let (kept, all) = (taps - 1, taps - 1 + rows);
    let mut b = Bricks::new(
        format!("{width} x {rows}, {taps} taps"),
        &[
            format!("input half {width} x {rows}"),
            format!("weights half {width} x {taps}"),
            format!("before half {width} x {kept}"),
        ],
        "want y, before = short_convolution(input, weights, before)",
    );
    b.ones("signal", [width, all], |_, _| false);
    b.places("old", [1, kept, all], |r, _| r);
    b.places("new", [1, rows, all], |r, _| r + kept);
    b.places("last", [1, kept, all], |r, _| r + rows);
    b.line("signal[rows old] = before * 1");
    b.line("signal[rows new] = input * 1");
    for t in 0..taps {
        b.places(&format!("tap_{t}"), [1, 1, taps], |_, _| t);
        b.places(&format!("near_{t}"), [1, rows, all], |r, _| r + t);
    }
    b.sum("y", taps, |t| {
        format!("weights[rows tap_{t}] * signal[rows near_{t}]")
    });
    b.line("want before = signal[rows last] * 1");
    b
}

/// Each head of each token first has a row of its own.
fn attention(heads: usize, key: usize, value: usize, rows: usize, tokens: usize) -> Bricks {
    let (across, all) = (heads * value, heads * tokens);
    let mut b = Bricks::new(
        format!("{heads} heads of {key} and {value}, {rows} rows, {tokens} tokens"),
        &[
            format!("queries half {} x {tokens}", heads * key),
            format!("keys half {key} x {rows}"),
            format!("values half {value} x {rows}"),
            format!("among whole 1 x {tokens} below {}", rows + 1),
        ],
        "want y = attention(queries, keys, values, among)",
    );
    b.places("query", [key, all, heads * key], |r, i| r % heads * key + i);
    b.ones("first", [rows, rows + 1], |among, r| r < among);
    b.places("every", [1, rows * all, rows], |r, _| r % rows);
    b.places("number", [across, 1, value], |_, i| i % value);
    b.line(format!(
        "query_rows = queries[rows repeated {heads}][query] * 1"
    ));
    b.line("scores = single(matrix_product(query_rows, keys) * 1)");
    b.line(format!(
        "top = choose(scores, among[rows repeated {heads}], count = 1)"
    ));
    b.line("read = first[rows among] * 1");
    // The scores of the rows that are not read can be larger than the top one.
    b.line(format!(
        "shares = single(exp(0 - max(scores[top] - scores, 0)) * read[rows repeated {heads}])"
    ));
    b.line("weights = single(shares / sum(shares))");
    b.line("results = mix(values[rows every], weights)");
    for h in 0..heads {
        b.places(&format!("head_{h}"), [1, tokens, all], |t, _| t * heads + h);
        b.ones(&format!("at_{h}"), [across, 1], |_, i| i / value == h);
    }
    b.sum("y", heads, |h| {
        format!("results[rows head_{h}][number] * at_{h}")
    });
    b
}

/// The program has the lines of one token once for each token, because each one needs the state
/// that the one before leaves.
fn linear_attention(
    heads: usize,
    key: usize,
    corrections: usize,
    each: usize,
    tokens: usize,
) -> Bricks {
    let (states, strengths) = (heads * each, heads * corrections);
    let mut b = Bricks::new(
        format!("{heads} heads of {key} x {each}, {corrections} corrections, {tokens} tokens"),
        &[
            format!("queries half {} x {tokens}", heads * key),
            format!("keys half {} x {tokens}", strengths * key),
            format!("values half {} x {tokens}", corrections * states),
            format!("keep single {heads} x {tokens}"),
            format!("strength single {strengths} x {tokens}"),
            format!("state single {key} x {states}"),
        ],
        "want y, state = linear_attention(queries, keys, values, keep, strength, state)",
    );
    b.ones("y", [states, tokens], |_, _| false);
    b.ones("one", [1, 1], |_, _| true);
    b.places("head", [1, states, heads], |s, _| s / each);
    b.places("query", [key, states, heads * key], |s, i| {
        s / each * key + i
    });
    for c in 0..corrections {
        let of = move |s: usize| s / each * corrections + c;
        b.places(&format!("strength_{c}"), [1, states, strengths], |s, _| {
            of(s)
        });
        b.places(
            &format!("key_{c}"),
            [key, states, strengths * key],
            |s, i| of(s) * key + i,
        );
        b.places(
            &format!("value_{c}"),
            [1, states, corrections * states],
            |s, _| of(s) * each + s % each,
        );
    }
    let mut state = "state".to_string();
    for t in 0..tokens {
        b.places(&format!("token_{t}"), [1, states, tokens], |_, _| t);
        b.places(&format!("row_{t}"), [1, 1, tokens], |_, _| t);
        b.line(format!(
            "faded_{t} = single({state} * keep[rows token_{t}][head])"
        ));
        state = format!("faded_{t}");
        for c in 0..corrections {
            let now = format!("{t}_{c}");
            b.line(format!("k_{now} = keys[rows token_{t}][key_{c}] * 1"));
            b.line(format!("answer_{now} = single(sum({state} * k_{now}))"));
            b.line(format!(
                "state_{now} = single({state} + strength[rows token_{t}][strength_{c}] * (values[rows token_{t}][value_{c}] - answer_{now}) * k_{now})"
            ));
            state = format!("state_{now}");
        }
        b.line(format!(
            "read_{t} = sum({state} * queries[rows token_{t}][query])"
        ));
        // This makes a row of a column.
        b.line(format!("y[rows row_{t}] = matrix_product(one, read_{t})"));
    }
    b.line(format!("want state = single({state} * 1)"));
    b
}

/// ADR 0007: a new operation comes with its bricks, or the owner says that it cannot have any.
#[test]
fn every_operation_has_bricks() {
    let listed: Vec<&str> = WITHOUT_BRICKS
        .into_iter()
        .chain(WITH_BRICKS.iter().map(|b| b.0))
        .collect();
    let operations = operations();
    for name in operations.keys() {
        assert!(
            listed.contains(&&name[..]),
            "ADR 0007: write `{name}` with the other operations and with formulas, in \
             `WITH_BRICKS`. If they are fast enough, `{name}` must not be added (ADR 0029). If they \
             cannot do it, ask the owner of the repository."
        );
    }
    for name in listed {
        assert!(operations.contains_key(name), "`{name}` is gone");
    }
}

/// The same numbers by the references, which almost do not round.
#[test]
fn bricks_give_the_numbers_of_the_operation() {
    let mut random = Random(41);
    let mut allowed = WITHOUT_BRICKS.to_vec();
    for (name, draw, _) in WITH_BRICKS {
        for seed in 1..=40 {
            let bricks = draw(&mut |most| 1 + random.below(most));
            let sizes = &bricks.sizes;
            let programs = bricks.programs();
            for applied in &programs[1].operations {
                let used = &applied.operation;
                assert!(
                    used.formula.is_some() || allowed.contains(&&used.name[..]),
                    "the bricks of `{name}` use `{}`, which is not above it",
                    used.name
                );
            }
            let results = programs.each_ref().map(|program| {
                let all = reference(program, &bricks.drawn(program, seed), |_, x| x);
                let named = |id: &usize| (program.values[*id].name.clone(), all[*id].clone());
                // A changed value has the name of the one that it replaces, and comes after it.
                (0..program.values.len())
                    .map(|id| named(&id))
                    .collect::<BTreeMap<_, _>>()
            });
            for wanted in &programs[0].results {
                let result = &programs[0].values[*wanted].name;
                let [right, got] = results.each_ref().map(|r| &r[result]);
                assert_eq!(right.len(), got.len(), "{name}, {sizes}: `{result}`");
                for (i, (right, got)) in right.iter().zip(got).enumerate() {
                    assert!(
                        (right - got).abs() <= 1e-9 * (1.0 + right.abs()),
                        "{name}, {sizes}: number {i} of `{result}` is {right}, and {got} with bricks"
                    );
                }
            }
        }
        allowed.push(name);
    }
}

/// ADR 0029: an operation that bricks can give stays only if its kernels are faster for some size
/// of the programs in the repository.
#[test]
fn kernels_are_faster_than_bricks_somewhere() {
    let _alone = ON_THE_HARDWARE.lock();
    let programs = programs_of_models();
    let used: Vec<_> = programs.iter().flat_map(|p| &p.1.operations).collect();
    let mut found = vec![];
    on_every_machine_that_says_times(|backend, machine| {
        for (name, _, from) in WITH_BRICKS {
            let named = used.iter().filter(|a| a.operation.name == name);
            let cases = named.filter_map(|a| from(&|size| a.sizes[size].parse().unwrap()));
            let small = cases.filter(|b| b.lines.lines().count() <= MOST_LINES);
            let sizes: BTreeMap<String, Bricks> = small.map(|b| (b.sizes.clone(), b)).collect();
            // One size is enough, and the others are not measured.
            let is_faster = sizes.iter().any(|(sizes, bricks)| {
                let [kernel, together] = times(machine, bricks);
                println!("{name}, {sizes}: {kernel:.1?}, and {together:.1?} with bricks");
                kernel < together
            });
            if !is_faster {
                found.push(format!("`{name}` in `{}`", backend.folder()));
            }
        }
    });
    assert!(
        found.is_empty(),
        "ADR 0029: in the programs of the repository, bricks are as fast as {found:?}. Remove the \
         operation, or add the program of a model that needs it"
    );
}

/// How long the operation takes, then its bricks.
fn times(machine: &dyn Machine, bricks: &Bricks) -> [Duration; 2] {
    let run = bricks.programs().map(|program| {
        let chosen = machine.chosen(&program).into_iter();
        let chosen: Vec<_> = chosen.map(|(part, _)| part.schedule).collect();
        let numbers = bricks.drawn(&program, 1);
        let names = program.given.iter().map(|id| &program.values[*id].name[..]);
        let given: Vec<_> = names.zip(numbers.iter().map(|n| &n[..])).collect();
        machine.ready(&program, &chosen).timed(&given)
    });
    let mut times = [vec![], vec![]];
    // One after the other, so that what disturbs the hardware disturbs both.
    for _ in 0..15 {
        for (run, times) in run.iter().zip(&mut times) {
            times.push(run());
        }
    }
    times.map(|mut times| {
        times.sort();
        times[times.len() / 2]
    })
}
