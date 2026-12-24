//! Every way that Trognon finds to calculate a program, against the references of its
//! operations. These tests need a graphics card, or a processor that imitates one when the variable
//! `TROGNON_TEST_ON_PROCESSOR` is set. They fail where there is none.

mod common;
use common::{
    draw::{draw, of_kinds, with_views},
    reference::{code_of, expected, number_of},
    *,
};
use std::collections::BTreeSet;
use trognon_gen::{
    program::Program,
    schedule::{Change, Kind, Piece, SHARED, Schedule, Step},
    text::{Expression, Sizes},
};
use trognon_spec::{
    formats::{eighth, power, quarter},
    tolerance::{F16, F32, stored},
};
use trognon_vulkan::{Device, glsl, known::Known};

/// Runs each way on these numbers and judges every number of every result.
fn check(device: &Device, program: &Program, ways: &[Ready], what: &str, given: &[Vec<f32>]) {
    // The reference is slow, so it serves for every way.
    let wanted = expected(program, given, |_, x| x);
    let names = program
        .given
        .iter()
        .map(|id| program.values[*id].name.as_str());
    let named: Vec<_> = names.zip(given.iter().map(|g| &g[..])).collect();
    for way in ways {
        let got = way.run(device, &named);
        for (id, got) in program.results.iter().zip(&got) {
            let value = &program.values[*id];
            let what = format!("{what}, `{}`, {}", value.name, way.what);
            if value.kind == Kind::Whole {
                let wanted: Vec<f64> = wanted[*id].iter().map(|w| w.result).collect();
                assert_eq!(wide(got), wanted, "{what}");
                continue;
            }
            let format = match value.kind {
                Kind::Single | Kind::Power => F32,
                _ => F16,
            };
            judge_as(format, &what, got, wanted[*id].iter().copied());
        }
    }
}

/// Every way to do this program on this card, ready to run.
fn all_ways(device: &Device, program: &Program) -> Vec<Ready> {
    all_ready(device, program, &ways_with(program, device.features()))
}

/// The program on numbers of each kind, the same for all that it gives, then on kinds drawn for
/// each value.
fn follows_its_reference(device: &Device, lines: &str, random: &mut Random) {
    let program = program(lines);
    let ways = all_ways(device, &program);
    // In a formula, large numbers of 32 bits can become infinite, and nothing can then be asked.
    let is_formula = program.operations[0].operation.formula.is_some();
    let single = |name: &str| program.values[program.named(name).unwrap()].kind == Kind::Single;
    let able = |name: &str, kind: Numbers| match kind {
        Numbers::Huge | Numbers::Spread if is_formula && single(name) => Numbers::Ordinary,
        kind => kind,
    };
    for kind in NUMBERS {
        let given = of_kinds(&program, random, |_, name| able(name, kind));
        check(
            device,
            &program,
            &ways,
            &format!("{lines}\n{kind:?}"),
            &given,
        );
    }
    for _ in 0..4 {
        let mut kinds = vec![];
        let given = of_kinds(&program, random, |random, name| {
            let kind = able(name, random.one(&NUMBERS));
            kinds.push((name.to_string(), kind));
            kind
        });
        check(
            device,
            &program,
            &ways,
            &format!("{lines}\n{kinds:?}"),
            &given,
        );
    }
}

/// ADR 0012: sizes of 1, prime numbers, numbers that no block divides, and those of models.
const SIZES: [u32; 20] = [
    1, 2, 3, 4, 5, 7, 13, 16, 31, 32, 61, 64, 100, 127, 128, 256, 257, 300, 512, 521,
];

fn is_quick(program: &Program) -> bool {
    let of = |id: &usize| program.values[*id].row as usize * program.values[*id].rows as usize;
    let given: usize = program.given.iter().map(of).sum();
    let results: usize = program.results.iter().map(of).sum();
    // The reference reads a row of terms for each number of the result.
    let terms = program.values[program.given[0]].row as usize;
    given < 60_000 && results < 20_000 && results * terms < 2_000_000
}

/// How many programs are drawn for each operation.
fn many() -> usize {
    let wanted = std::env::var("TROGNON_TEST_MANY").ok();
    wanted.map_or(12, |n| n.parse().unwrap())
}

/// Two tests for each operation, which can then run side by side.
macro_rules! on_any_size {
    ($($operation:ident)*) => {
        mod alone {
            $(#[test] fn $operation() { super::follows_on_any_size(stringify!($operation)) })*
        }
        mod joined {
            $(#[test] fn $operation() { super::follows_joined_to_others(stringify!($operation)) })*
        }

        #[test]
        fn every_operation_is_tested_on_any_size() {
            let known = Known::own();
            let tested = [$(stringify!($operation)),*];
            assert!(known.operations.keys().eq(tested), "{:?}", known.operations.keys());
        }
    };
}

on_any_size! { attention choose linear_attention matrix_product mix rms_norm short_convolution }

/// The ways to do this program that fit on this card.
fn able_ways(device: &Device, program: &Program) -> Vec<Vec<Schedule>> {
    let mut ways = ways_with(program, device.features());
    let fits = |s: &Schedule| glsl::group_memory(s, device.features()) <= device.group_memory();
    ways.retain(|w| w.iter().all(fits));
    assert!(!ways.is_empty(), "{program:?}");
    ways
}

/// Some of the ways, drawn at random when there are many, because each one has to be compiled.
fn some_ways(
    device: &Device,
    program: &Program,
    random: &mut Random,
    joined: usize,
) -> Vec<Vec<Schedule>> {
    let mut ways = able_ways(device, program);
    ways.sort_by_key(Vec::len);
    while ways.len() > 6 {
        ways.remove(joined + random.below(ways.len() - joined));
    }
    ways
}

fn all_ready(device: &Device, program: &Program, ways: &[Vec<Schedule>]) -> Vec<Ready> {
    ways.iter().map(|w| ready(device, program, w)).collect()
}

/// A number that a kernel tries for one of its settings: kernel, setting, number.
type Tried = (String, String, String);

fn tried(way: &[Schedule]) -> impl Iterator<Item = Tried> {
    let kernels = way.iter().flat_map(|s| &s.kernels);
    kernels.flat_map(|k| {
        let settings = k.settings.iter();
        settings.map(|(name, n)| (k.source.clone(), name.clone(), n.clone()))
    })
}

/// The same kind of numbers in every value, for each kind, then kinds drawn for each value.
fn on_all_numbers(
    device: &Device,
    program: &Program,
    ways: &[Ready],
    text: &str,
    random: &mut Random,
) {
    for kind in NUMBERS {
        let given = of_kinds(program, random, |_, _| kind);
        check(device, program, ways, &format!("{text}\n{kind:?}"), &given);
    }
    for _ in 0..3 {
        let given = of_kinds(program, random, |random, _| random.one(&NUMBERS));
        check(device, program, ways, text, &given);
    }
}

/// ADR 0012: an operation, alone, on sizes and numbers drawn at random. Half of the programs also
/// read or write chosen rows, parts of rows, and numbers of 8 or 4 bits. Each number that a kernel
/// tries for a setting has to run at least once.
fn follows_on_any_size(name: &str) {
    let device = card();
    let mut random = Random(51);
    let operation = &Known::own().operations[name];
    let quick = |random: &mut Random| {
        std::iter::repeat_with(|| draw(operation, random, &SIZES))
            .find(|(_, p)| is_quick(p))
            .unwrap()
    };
    let able = |k: &&trognon_gen::kernel::Kernel| {
        let has = |u: &String| device.features().contains(&u.as_str());
        k.operation().name == name && k.uses.iter().all(has)
    };
    let known = Known::own();
    let kernels = known.kernels.iter().filter(able);
    let mut left: BTreeSet<Tried> = kernels
        .flat_map(|k| {
            let all = k.tried().into_iter();
            all.map(|(setting, n)| (k.name.clone(), setting.to_string(), n.to_string()))
        })
        .collect();
    for round in 0..many() {
        let (text, plain) = quick(&mut random);
        let text = match round % 2 {
            0 => text,
            _ => with_views(&plain, &mut random),
        };
        let program = Known::own()
            .read(&text)
            .unwrap_or_else(|m| panic!("{m:?}\n{text}"));
        let ways = some_ways(&device, &program, &mut random, 0);
        let ready = all_ready(&device, &program, &ways);
        on_all_numbers(&device, &program, &ready, &text, &mut random);
        ways.iter().flat_map(|w| tried(w)).for_each(|t| {
            left.remove(&t);
        });
    }
    // Sizes drawn at random rarely suit some of these numbers, so many more programs are drawn.
    for _ in 0..5000 {
        if left.is_empty() {
            return;
        }
        let (text, program) = quick(&mut random);
        let new = |w: &&Vec<Schedule>| tried(w).any(|t| left.contains(&t));
        let Some(way) = able_ways(&device, &program).iter().find(new).cloned() else {
            continue;
        };
        tried(&way).for_each(|t| {
            left.remove(&t);
        });
        let ready = all_ready(&device, &program, &[way]);
        on_all_numbers(&device, &program, &ready, &text, &mut random);
    }
    panic!("never tested: {left:?}");
}

/// ADR 0012 and ADR 0031: the same between two others, joined and apart. What comes before is exact
/// in 16 bits, so it cannot hide a mistake. What comes after multiplies by two, which is exact too.
fn follows_joined_to_others(operation: &str) {
    let device = card();
    let mut random = Random(52);
    {
        let operation = &Known::own().operations[operation];
        for _ in 0..many() {
            let (text, _) = std::iter::repeat_with(|| draw(operation, &mut random, &SIZES))
                .find(|(_, p)| is_quick(p))
                .unwrap();
            let lines: Vec<&str> = text.lines().skip(1).collect();
            // With large keys, the state of linear attention soon becomes infinite.
            let is_half = |l: &&&str| {
                let small = operation.name != "linear_attention" || l.contains(" values ");
                l.starts_with("give") && l.contains(" half ") && small
            };
            let halves: Vec<&str> = lines.iter().filter(is_half).copied().collect();
            let mut new = vec![];
            let mut before = String::new();
            if !halves.is_empty() {
                let line = random.one(&halves);
                let words: Vec<&str> = line.split(' ').collect();
                let (name, row, rows) = (words[1], words[3], words[5].parse::<u32>().unwrap());
                let is_changed = text.contains(&format!(", {name} = "))
                    || text.contains(&format!("want {name} = "));
                if !is_changed {
                    new.push(line);
                    before = match random.below(4) {
                        0 => format!("give whole_a half {row} x {rows}\n{name} = whole_a * 2 - 1"),
                        1 => format!(
                            "give whole_a half {row} x {}\ngive whole_b single 2 x {rows}\n{name} = mix(whole_a, whole_b)",
                            rows * 2
                        ),
                        2 => format!(
                            "give whole_a half 5 x {rows}\ngive whole_b half 5 x {row}\n{name} = matrix_product(whole_a, whole_b)"
                        ),
                        _ => format!(
                            "give whole_a half {row} x {rows}\ngive whole_b half {row} x 2\ngive whole_c half {row} x 1\n{name}, whole_c = short_convolution(whole_a, whole_b, whole_c)"
                        ),
                    };
                }
            }
            let (last, given) = lines.split_last().unwrap();
            let given = given.iter().filter(|l| !new.contains(l)).copied();
            let mut all: Vec<String> = given.map(String::from).collect();
            all.push(before);
            // The first result, when it holds numbers of 16 bits.
            let result = &operation
                .with(trognon_gen::operation::Role::Gives)
                .next()
                .unwrap()
                .1;
            let last = last.strip_prefix("want ").unwrap();
            let follows = result.kind == Kind::Half;
            all.push(if follows {
                last.to_string()
            } else {
                format!("want {last}")
            });
            if follows {
                all.push(format!("want doubled = {} * 2", result.name));
            }
            let program = program(&all.join("\n"));
            // The most joined ones come first, then some others.
            let ways = some_ways(&device, &program, &mut random, 3);
            let ready = all_ready(&device, &program, &ways);
            for _ in 0..2 {
                let given = of_kinds(&program, &mut random, |random, name| {
                    if name.starts_with("whole") {
                        Numbers::Whole
                    } else {
                        random.one(&NUMBERS)
                    }
                });
                check(&device, &program, &ready, &all.join("\n"), &given);
            }
        }
    }
}

#[test]
fn matrix_product_follows_its_reference() {
    let device = card();
    let mut random = Random(1);
    for (tokens, terms, columns) in [
        (16, 16, 64),
        (128, 48, 64),
        (64, 1024, 64),
        (1, 48, 16),
        (4, 1024, 32),
        (1, 16, 96),
    ] {
        let lines = format!(
            "give input half {terms} x {tokens}\ngive weights half {terms} x {columns}\nwant y = matrix_product(input, weights)"
        );
        follows_its_reference(&device, &lines, &mut random);
    }
}

/// Each row of the result with a matrix of its own, when the rows of `left` serve once or more.
#[test]
fn a_product_with_chosen_matrices_follows_its_reference() {
    let device = card();
    let mut random = Random(13);
    for (terms, columns, matrices, count, rows, serving) in [
        (48, 64, 5, 3, 2, 3),
        (48, 64, 5, 3, 2, 1),
        (768, 128, 4, 2, 3, 2),
        // 50 rows choose between 2 matrices, so more than 16 of them choose the same one.
        (48, 64, 2, 5, 10, 1),
        (16, 16, 2, 1, 1, 1),
    ] {
        let results = count * rows;
        let lines = format!(
            "give left half {terms} x {}\ngive right half {terms} x {}\ngive chosen whole {count} x {rows} below {matrices}\nwant y = matrix_product(left[rows repeated {serving}], right[rows chosen by {columns}], matrices = {results})",
            results / serving,
            columns * matrices
        );
        follows_its_reference(&device, &lines, &mut random);
    }
}

const STREAMS: [Streams; 3] = [
    Streams {
        rows: 1,
        width: 3072,
        streams: 3,
    },
    Streams {
        rows: 5,
        width: 512,
        streams: 1,
    },
    Streams {
        rows: 16,
        width: 1024,
        streams: 4,
    },
];

#[test]
fn mix_and_rms_norm_follow_their_references() {
    let device = card();
    let mut random = Random(6);
    for Streams {
        rows,
        width,
        streams,
    } in STREAMS
    {
        let lines = format!(
            "give streams half {width} x {}\ngive weights single {streams} x {rows}\nwant y = mix(streams, weights)",
            rows * streams
        );
        follows_its_reference(&device, &lines, &mut random);
        let lines = format!(
            "give x half {width} x {rows}\ngive scale half {width} x 1\nwant y = rms_norm(x, scale, floor = {FLOOR})"
        );
        follows_its_reference(&device, &lines, &mut random);
    }
}

/// Each part of a row is normalized as if it were alone.
#[test]
fn rms_norm_by_groups_follows_its_reference() {
    let device = card();
    let mut random = Random(11);
    for (width, rows, groups) in [(1536, 5, 24), (3072, 3, 24), (512, 2, 2), (256, 1, 64)] {
        let lines = format!(
            "give x half {width} x {rows}\ngive scale half {width} x 1\nwant y = rms_norm(x, scale, floor = {FLOOR}, groups = {groups})"
        );
        follows_its_reference(&device, &lines, &mut random);
    }
}

/// Each token in turn, in runs of any length: the rows kept from one run serve in the next.
#[test]
fn short_convolution_follows_its_reference() {
    let device = card();
    let mut random = Random(9);
    for (rows, width, taps) in [(1, 512, 4), (2, 256, 4), (61, 768, 4), (16, 256, 2)] {
        let lines = format!(
            "give input half {width} x {rows}\ngive weights half {width} x {taps}\ngive before half {width} x {}\nwant y, before = short_convolution(input, weights, before)",
            taps - 1
        );
        follows_its_reference(&device, &lines, &mut random);
    }
}

/// Formulas as models write them, with values of every size they can take.
#[test]
fn formulas_follow_their_reference() {
    let device = card();
    let mut random = Random(10);
    let given = |width: u32, rows: u32, count: u32| {
        [
            ("x", format!("give x half {width} x {rows}\n")),
            ("g", format!("give g half {width} x {rows}\n")),
            ("b", format!("give b single {width} x {rows}\n")),
            ("one", "give one single 1 x 1\n".to_string()),
            ("line", format!("give line single {width} x 1\n")),
            ("each", format!("give each single 1 x {rows}\n")),
            (
                "places",
                format!("give places whole {count} x {rows} below {width}\n"),
            ),
            ("some", format!("give some whole {rows} x 1 below {rows}\n")),
        ]
    };
    let any = [
        (512, 3, 10),
        (24, 5, 256),
        (1, 7, 1),
        (3072, 1, 3),
        (3, 70, 2),
        (300, 2, 5),
        (64, 3, 64),
    ];
    for (formula, sizes) in [
        ("x / (1 + exp(-x))", &any[..]),
        ("x * (g / (1 + exp(-g)))", &any),
        (
            "max(0, 16 * tanh(x / 16)) * max(0, 16 * tanh(x / 16))",
            &any,
        ),
        (
            "single(exp(-exp(one) * (max(b, 0) + log(1 + exp(-max(b, -b))))))",
            &any,
        ),
        ("line * x + one * g - 0.5", &any),
        ("single(-max(-sqrt(max(x, 0)), -each * 2))", &any),
        ("x / g", &any),
        ("x[0 to 1] * g + x", &any),
        ("one * g", &any),
        ("x[128 to 384] * 2 - x[0 to 256] + g[255 to 256]", &any[..1]),
        ("single(x[3 to 20] * one)", &any[..2]),
        ("single(sum(x * g))", &any),
        ("single(sum(x[places]))", &any),
        ("single(x[places] / 2 + g[0 to 1])", &any),
        ("single(line[places] - x[places])", &any),
        ("x[rows some] + g[rows some][places]", &[(5, 4, 5)]),
        ("sum(x[rows some] * each) - each", &any),
    ] {
        for (width, rows, count) in sizes {
            let given = given(*width, *rows, *count);
            let words: Vec<&str> = formula.split(|c: char| !c.is_alphanumeric()).collect();
            let used = given.iter().filter(|g| words.contains(&g.0));
            let given: String = used.map(|g| &g.1[..]).collect();
            let lines = format!("{given}want y = {formula}");
            follows_its_reference(&device, &lines, &mut random);
        }
    }
}

/// Results of 8 and 4 bits. Some rows are short or have an odd length, so that several threads write
/// in the same word.
#[test]
fn stored_codes_follow_their_reference() {
    let device = card();
    let mut random = Random(47);
    for word in ["quarter", "eighth", "power"] {
        for (width, rows) in [
            (512, 3),
            (256, 1),
            (260, 3),
            (24, 5),
            (3, 70),
            (1, 9),
            (301, 2),
        ] {
            let give = format!(
                "give x half {width} x {rows}\ngive s single 1 x {rows}\ngive places whole 1 x {rows} below 80\ngive memory {word} {width} x 80\ngive old {word} {width} x {rows}\n"
            );
            for lines in [
                format!("want y = {word}(x)"),
                format!("want y = {word}(x * s * 7)"),
                format!("memory[rows places] = {word}(x / s)"),
                format!("small = {word}(x * 5)\nwant y = small * s"),
                // The result takes the place of a value that the same formula reads.
                format!("want old = {word}(old * 3 + x)"),
                format!("small = {word}(x * 5)\nwant small\nwant y = single(small + s)"),
            ] {
                follows_its_reference(&device, &format!("{give}{lines}"), &mut random);
            }
        }
    }
}

/// 16 bits hold these numbers exactly, so only the nearest code is accepted. Some of them are in the
/// middle between two numbers of a format.
#[test]
fn the_nearest_code_is_stored() {
    let device = card();
    let x: Vec<f32> = (0..=u16::MAX)
        .step_by(32)
        .map(trognon_vulkan::half::to)
        .filter(|x| x.is_finite())
        .collect();
    for kind in [Kind::Quarter, Kind::Eighth, Kind::Power] {
        let program = program(&format!(
            "give x half {} x 1\nwant y = {}(x)",
            x.len(),
            kind.name()
        ));
        let wanted = |x: &f32| number_of(kind, code_of(kind, *x as f64)).unwrap() as f32;
        let wanted: Vec<f32> = x.iter().map(wanted).collect();
        for way in all_ways(&device, &program) {
            let got = &way.run(&device, &[("x", &x)])[0];
            for ((x, got), wanted) in x.iter().zip(got).zip(&wanted) {
                // Hardware can turn the smallest power into zero.
                let small = kind == Kind::Power && *wanted < f32::MIN_POSITIVE;
                assert!(
                    got == wanted || small && *got <= *wanted,
                    "{x}: {got} for {wanted}"
                );
            }
        }
    }
}

/// A formula can write over a value that it reads.
#[test]
fn a_formula_can_take_the_place_of_what_it_reads() {
    let device = card();
    for width in [256, 3] {
        let program = program(&format!(
            "give x half {width} x 2\ngive kept single 1 x 1\nwant x = kept * x + 1"
        ));
        let x: Vec<f32> = (0..width * 2).map(|i| i as f32).collect();
        let kernel = ready(&device, &program, &ways(&program)[0]);
        let got = kernel.run(&device, &[("x", &x), ("kept", &[2.0])]);
        assert!(got[0].iter().zip(&x).all(|(y, x)| *y == 2.0 * x + 1.0));
    }
}

/// Three operations in a row: every choice of what is joined follows the three references.
#[test]
fn a_chain_follows_its_references_however_it_is_joined() {
    let device = card();
    let mut random = Random(8);
    for sizes in STREAMS {
        let program = sizes.three();
        let mut kernels: Vec<_> = ways(&program).iter().map(|w| w.len()).collect();
        kernels.sort();
        assert_eq!(kernels, [1, 2, 2, 3]);
        let ways = all_ways(&device, &program);
        for kind in NUMBERS {
            let given = of_kinds(&program, &mut random, |random, name| match name {
                "streams" => kind,
                _ => random.one(&[Numbers::Ordinary, Numbers::Whole]),
            });
            let wanted = expected(&program, &given, |_, x| x);
            let of = |name: &str| &wanted[program.named(name).unwrap()];
            // A mix too large for 16 bits is infinite, and nothing can be asked of what follows.
            if of("mixed").iter().any(|x| x.result.abs() > 65000.0) {
                continue;
            }
            // A kernel may round what passes from one operation to the next to 16 bits, or not.
            let error = |x: &Expected| x.tolerance + stored(F16, x.result);
            let results: Vec<f64> = of("mixed").iter().map(|x| x.result).collect();
            let errors: Vec<f64> = of("mixed").iter().map(error).collect();
            let given_as = |name: &str| {
                let at = program
                    .given
                    .iter()
                    .position(|id| program.values[*id].name == name);
                wide(&given[at.unwrap()])
            };
            let (scale, gains) = (given_as("scale"), given_as("gains"));
            let width = sizes.width as usize;
            let floor = FLOOR.parse().unwrap();
            let rows = results.chunks(width).zip(errors.chunks(width));
            let normalized = rows.flat_map(|(x, errors)| {
                let x = x.to_vec();
                trognon_spec::tolerance::rms_norm(F32, &x, &scale, floor, errors)
            });
            let last: Vec<Expected> = normalized
                .zip(of("result"))
                .enumerate()
                .map(|(i, (tolerance, x))| {
                    let gain = gains[i / width];
                    let own = trognon_spec::tolerance::dot(F32, &[gain], &[x.result]);
                    Expected::new(
                        gain * x.result,
                        gain.abs() * (tolerance + stored(F16, x.result)) + own,
                    )
                })
                .collect();
            let names = program
                .given
                .iter()
                .map(|id| program.values[*id].name.as_str());
            let named: Vec<_> = names.zip(given.iter().map(|g| &g[..])).collect();
            for way in &ways {
                let got = way.run(&device, &named);
                let what = format!("{sizes:?} {kind:?}, {}", way.what);
                judge(&what, &got[0], last.iter().copied());
            }
        }
    }
}

#[test]
fn linear_attention_follows_its_reference() {
    let device = card();
    let mut random = Random(3);
    for (tokens, key, corrections, values, heads) in [
        (1, 128, 3, 64, 3),
        (16, 128, 3, 64, 3),
        (61, 128, 1, 64, 3),
        (256, 64, 2, 64, 3),
        (1021, 16, 1, 64, 3),
        (3, 128, 1, 128, 2),
        (4, 5, 2, 70, 1),
    ] {
        let strengths = heads * corrections;
        let lines = format!(
            "give queries half {} x {tokens}\ngive keys half {} x {tokens}\ngive values half {} x {tokens}\ngive keep single {heads} x {tokens}\ngive strength single {strengths} x {tokens}\ngive state single {key} x {}\nwant y, state = linear_attention(queries, keys, values, keep, strength, state)",
            heads * key,
            strengths * key,
            strengths * values,
            heads * values
        );
        follows_its_reference(&device, &lines, &mut random);
    }
}

fn given<'a>(values: &'a [f32], rest: &'a Rest) -> [(&'a str, &'a [f32]); 6] {
    [
        ("values", values),
        ("queries", &rest.queries),
        ("keys", &rest.keys),
        ("keep", &rest.keep),
        ("strength", &rest.strength),
        ("state", &rest.state),
    ]
}

/// Joined to a matrix product, linear attention does the same calculation, so no bit changes. The
/// compiler can round a product in another way once it is joined, so the product is given whole
/// numbers, which it does not round.
#[test]
fn joining_a_product_to_attention_changes_no_bit() {
    let device = card();
    // Without calculations on 16 bits, what passes inside a group keeps more digits.
    if !device.features().contains(&glsl::HALVES) {
        return;
    }
    let mut random = Random(4);
    let layer = Layer {
        tokens: 64,
        terms: 256,
        heads: 3,
        key: 64,
        corrections: 1,
    };
    let input = random.whole((layer.tokens * layer.terms) as usize, 1);
    let weights = random.whole((layer.results() * layer.terms) as usize, 1);
    let rest = rest(&layer, &mut random);
    let given = [
        &given(&[], &rest)[1..],
        &[("input", &input[..]), ("weights", &weights[..])],
    ]
    .concat();
    let program = layer.both();
    let (mut joined, mut apart) = (0, vec![]);
    // Those apart first, since the others are compared with them.
    let mut ways = ways_with(&program, device.features());
    ways.sort_by_key(|way| std::cmp::Reverse(way.len()));
    for way in ways {
        if way
            .iter()
            .any(|c| glsl::group_memory(c, device.features()) > device.group_memory())
        {
            continue;
        }
        let results = ready(&device, &program, &way).run(&device, &given);
        assert!(results[0].iter().all(|x| x.is_finite()));
        let product = |c: &trognon_gen::schedule::Schedule| {
            c.kernels
                .iter()
                .find(|b| b.source.starts_with("matrix_product"))
                .cloned()
        };
        let kernel = way.iter().find_map(product).unwrap();
        if way.len() == 2 {
            apart.push((kernel, results));
        } else {
            let same = apart
                .iter()
                .find(|a| a.0 == kernel)
                .expect("the same product, apart");
            assert!(same.1 == results, "{kernel:?}");
            joined += 1;
        }
    }
    assert!(joined > 5, "{joined}");
}

/// The clock of a card can give wrong times, so it is compared with the one of the processor.
#[test]
fn the_card_and_the_processor_agree_on_time() {
    let device = card();
    let mut random = Random(5);
    let layer = Layer {
        tokens: 256,
        terms: 16,
        heads: 24,
        key: 128,
        corrections: 3,
    };
    let values = random.halves((layer.tokens * layer.results()) as usize, 1.0);
    let rest = rest(&layer, &mut random);
    let program = layer.attention();
    let kernel = ready(
        &device,
        &program,
        &ways_with(&program, device.features())[0],
    );
    // Ten launches in a row, so that sending them takes little of the time.
    let plan = kernel.plan(&device, &given(&values, &rest), 10);
    // Other software can only make the processor wait longer, so the closest run counts.
    let mut closest = 0.0f64;
    for _ in 0..10 {
        let start = std::time::Instant::now();
        let card = plan.run().unwrap();
        let processor = start.elapsed();
        assert!(card <= processor, "{card:?} against {processor:?}");
        closest = closest.max(card.as_secs_f64() / processor.as_secs_f64());
    }
    assert!(closest > 0.5, "the card counts {closest} of the time");
}

/// Among the first numbers of a row only, when they are fewer or more than what is chosen.
#[test]
fn choose_follows_its_reference() {
    let device = card();
    let mut random = Random(15);
    for (width, rows, count) in [
        (512, 6, 10),
        (256, 1, 256),
        (3, 4, 2),
        (100, 5, 1),
        (4096, 2, 7),
        (300, 6, 300),
        (4500, 6, 2048),
    ] {
        let program = program(&format!(
            "give x single {width} x {rows}\ngive among whole 1 x {rows} below {}\nwant places = choose(x, among, count = {count})",
            width + 1
        ));
        let ways = all_ways(&device, &program);
        let limits = [width, 0, 1, count, count + 1, width / 2];
        let among: Vec<f32> = (0..rows).map(|r| limits[r % 6].min(width) as f32).collect();
        let all = width * rows;
        let run = |what: &str, x: Vec<f32>| {
            let what = format!("{what}, {count} of {width}");
            check(&device, &program, &ways, &what, &[x, among.clone()]);
        };
        // Whole numbers are often equal.
        for kind in NUMBERS {
            run(&format!("{kind:?}"), random.of_kind(all, kind));
        }
        let odd = [
            0.0,
            -0.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            -1e-30,
        ];
        run("odd", (0..all).map(|_| random.one(&odd)).collect());
        // The places stay in the row, each larger than the one before, even when no number is valid.
        let given = [("x", &vec![f32::NAN; all][..]), ("among", &among[..])];
        for way in &ways {
            for (row, got) in way.run(&device, &given)[0].chunks(count).enumerate() {
                let chosen = count.min(among[row] as usize);
                let got: Vec<_> = got[..chosen].iter().map(|p| *p as usize).collect();
                let ordered = got.is_sorted_by(|a, b| a < b);
                let inside = got.last().is_none_or(|p| *p < among[row] as usize);
                assert!(ordered && inside, "{got:?}");
            }
        }
    }
}

/// Each token with rows of its own, from a single one to all that it can read, or all the tokens
/// with the same rows. One test for each size, so that they can run side by side.
macro_rules! attention {
    ($($name:ident $sizes:expr;)*) => {
        mod attention {
            $(mod $name {
                use super::super::card;
                #[test]
                fn chosen_rows() { super::super::attention_follows(&card(), $sizes, true) }
                #[test]
                fn same_rows() { super::super::attention_follows(&card(), $sizes, false) }
            })*
        }
    };
}

attention! {
    large_heads [16, 256, 40, 12, 3];
    long_text [3, 64, 1100, 1030, 1];
    many_rows [8, 64, 100, 7, 4];
    one_token [16, 16, 5, 5, 1];
    uneven_sizes [3, 20, 9, 4, 2];
}

/// Without instructions that add between threads, the threads add through the memory of the group.
#[test]
fn attention_follows_without_teams() {
    let device = card_with(&[glsl::HALVES]);
    attention_follows(&device, [3, 20, 70, 9, 2], false);
}

fn attention_follows(
    device: &Device,
    [heads, key, rows, count, tokens]: [usize; 5],
    chosen_rows: bool,
) {
    let mut random = Random(17);
    {
        let given = format!(
            "give q half {} x {tokens}\ngive k half {key} x {rows}\ngive v half {key} x {rows}\ngive among whole 1 x {tokens} below {}\n",
            heads * key,
            rows + 1
        );
        let chosen = format!(
            "{given}give places whole {count} x {tokens} below {rows}\nwant y = attention(q, k[rows places], v[rows places], among, sets = {tokens})"
        );
        let same = format!("{given}want y = attention(q, k, v, among)");
        let (lines, most) = if chosen_rows {
            (chosen, count)
        } else {
            (same, rows)
        };
        {
            let program = program(&lines);
            let ways = all_ways(device, &program);
            let at = |name: &str| {
                let mut given = program.given.iter();
                given
                    .position(|id| program.values[*id].name == name)
                    .unwrap()
            };
            for scores in NUMBERS {
                for values in NUMBERS {
                    let mut given = of_kinds(&program, &mut random, |_, name| {
                        if name == "v" { values } else { scores }
                    });
                    let limits = [1, rows, most / 2 + 1, most];
                    given[at("among")] = (0..tokens).map(|t| limits[t % 4] as f32).collect();
                    let what = format!("{lines}\n{scores:?} {values:?}");
                    check(device, &program, &ways, &what, &given);
                }
            }
        }
    }
}

/// ADR 0043: in the places that cannot be read, no number can change a result.
#[test]
fn what_attention_cannot_read_changes_nothing() {
    let device = card();
    let mut random = Random(19);
    let program = program(
        "give q half 60 x 2\ngive k half 20 x 11\ngive v half 20 x 11\ngive among whole 1 x 2 below 12\nwant y = attention(q, k, v, among)",
    );
    let q = random.halves(120, 1.0);
    let among = [3.0, 7.0];
    for way in all_ways(&device, &program) {
        let (mut k, mut v) = (random.halves(220, 1.0), random.halves(220, 1.0));
        let run = |k: &[f32], v: &[f32]| {
            way.run(&device, &[("q", &q), ("k", k), ("v", v), ("among", &among)])
        };
        let before = run(&k, &v);
        for wrong in [f32::NAN, f32::INFINITY] {
            k[7 * 20..].fill(wrong);
            v[7 * 20..].fill(wrong);
            assert!(run(&k, &v) == before, "{}", way.what);
        }
    }
}

/// Rows put in a memory: the new ones are there, and no other number has changed.
#[test]
fn a_program_changes_only_the_rows_that_it_names() {
    let device = card();
    let mut random = Random(18);
    for (width, count, rows) in [
        (256, 1, 32),
        (128, 5, 16),
        (64, 16, 16),
        (16, 3, 48),
        (3, 40, 90),
    ] {
        let program = program(&format!(
            "give x half {width} x {count}\ngive places whole {count} x 1 below {rows}\ngive memory half {width} x {rows}\nmemory[rows places] = x * 1"
        ));
        for way in all_ways(&device, &program) {
            for first in [0, 1.min(rows - count), rows - count] {
                let x = random.of_kind(width * count, Numbers::Spread);
                let before = random.of_kind(width * rows, Numbers::Spread);
                let places: Vec<f32> = (first..first + count).map(|p| p as f32).collect();
                let mut wanted = before.clone();
                wanted[first * width..][..count * width].copy_from_slice(&x);
                let given: [(&str, &[f32]); 3] =
                    [("x", &x), ("places", &places), ("memory", &before)];
                let got = way.run(&device, &given);
                assert!(
                    got[0] == wanted,
                    "{count} rows of {width} from {first} in {rows}"
                );
            }
        }
    }
}

#[test]
fn chosen_rows_are_the_ones_of_the_table() {
    let device = card();
    let mut random = Random(19);
    for (width, given, rows) in [(256, 40, 1), (3072, 5, 9), (12, 300, 7)] {
        let program = program(&format!(
            "give table half {width} x {given}\ngive chosen whole 1 x {rows} below {given}\nwant y = table[rows chosen] * 1"
        ));
        let table = random.of_kind(width * given, Numbers::Spread);
        let mut chosen: Vec<f32> = (0..rows).map(|_| random.below(given) as f32).collect();
        chosen[rows - 1] = given as f32 - 1.0;
        let wanted: Vec<f32> = chosen
            .iter()
            .flat_map(|p| table[*p as usize * width..][..width].to_vec())
            .collect();
        for way in all_ways(&device, &program) {
            let got = way.run(&device, &[("table", &table), ("chosen", &chosen)]);
            assert!(got[0] == wanted, "{rows} rows of {width} among {given}");
        }
    }
}

/// Places in a row of `below` numbers, as a value of whole numbers holds them.
fn places(random: &mut Random, count: usize, below: usize) -> Vec<f32> {
    (0..count).map(|_| random.below(below) as f32).collect()
}

/// Programs where kernels and formulas read small numbers in different ways.
fn small_programs(kind: &str) -> Vec<String> {
    let give = |row: usize, rows: usize| {
        format!(
            "give powers power {} x {rows}\ngive small {kind} {row} x {rows} scaled by powers\n",
            row / 32
        )
    };
    vec![
        // Four numbers at a time, one at a time, a sum, a part of a row, and chosen places.
        format!("{}want y = small * 1", give(256, 64)),
        format!("{}want y = small * 1", give(32, 64)),
        // Six powers, which do not fill two words of 32 bits.
        format!("{}want y = small * 1", give(64, 3)),
        format!("{}want y = sum(small)", give(32, 64)),
        format!("{}want y = small[3 to 8] * 1", give(32, 64)),
        // Each thread takes another number of the four that one read gives.
        format!(
            "give q half 256 x 32\ngive keep single 2 x 32\ngive state single 128 x 128\n{}want y, state = linear_attention(q, q, small, keep, keep, state)",
            give(128, 32)
        ),
        // A single number of the four that one read gives.
        format!(
            "give x half 256 x 64\n{}want y = x + small[4 to 5]",
            give(256, 64)
        ),
        format!(
            "{}give chosen whole 3 x 64 below 32\nwant y = small[chosen] * 1",
            give(32, 64)
        ),
        format!(
            "{}give chosen whole 1 x 5 below 64\nwant y = small[rows chosen] * 1",
            give(256, 64)
        ),
        format!(
            "give x half 64 x 4\n{}want y = matrix_product(x, small)",
            give(64, 64)
        ),
        format!(
            "give x half 64 x 3\n{}give chosen whole 2 x 3 below 4\nwant y = matrix_product(x[rows repeated 2], small[rows chosen by 64], matrices = 6)",
            give(64, 256)
        ),
    ]
}

/// Small numbers give the same bits as the numbers of 16 bits that they stand for.
#[test]
fn small_numbers_are_read_like_the_halves_they_stand_for() {
    let device = card();
    let mut random = Random(21);
    for kind in ["quarter", "eighth"] {
        for text in small_programs(kind) {
            let small = program(&text);
            // The same program with halves. Its kernels include those that read small numbers.
            let lines = text.replace(kind, "half").replace(" scaled by powers", "");
            let lines = lines.replace("give powers power", "give powers half");
            let large = program(&lines);
            let given: Vec<(&str, Vec<f32>)> = small
                .given
                .iter()
                .map(|id| {
                    let value = &small.values[*id];
                    let count = (value.row * value.rows) as usize;
                    let numbers = match value.kind {
                        Kind::Whole => places(&mut random, count, value.below.unwrap() as usize),
                        // Every product is exact in 16 bits, or is zero with the smallest power.
                        Kind::Power => places(&mut random, count, 24)
                            .iter()
                            .map(|p| if *p == 0.0 { 0.0 } else { p + 111.0 })
                            .collect(),
                        // Every code that holds a number.
                        Kind::Quarter => places(&mut random, count, 256)
                            .iter()
                            .map(|c| if *c as u8 & 127 == 127 { 0.0 } else { *c })
                            .collect(),
                        Kind::Eighth => places(&mut random, count, 16),
                        _ => random.halves(count, 1.0),
                    };
                    (value.name.as_str(), numbers)
                })
                .collect();
            let find = |name: &str| &given.iter().find(|g| g.0 == name).unwrap().1;
            let decoded: Vec<f32> = find("small")
                .iter()
                .enumerate()
                .map(|(i, code)| {
                    let number = match kind {
                        "quarter" => quarter(*code as u8).unwrap(),
                        _ => eighth(*code as u8),
                    };
                    let scale = power(find("powers")[i / SHARED as usize] as u8);
                    trognon_vulkan::half::to(trognon_vulkan::half::from(
                        (number * scale.unwrap()) as f32,
                    ))
                })
                .collect();
            let of_small: Vec<(&str, &[f32])> = given.iter().map(|g| (g.0, &g.1[..])).collect();
            let of_large: Vec<(&str, &[f32])> = given
                .iter()
                .map(|g| {
                    (
                        g.0,
                        if g.0 == "small" {
                            &decoded[..]
                        } else {
                            &g.1[..]
                        },
                    )
                })
                .collect();
            let large_ways = ways_with(&large, device.features());
            for way in ways_with(&small, device.features()) {
                // The same kernels with the same settings, on halves.
                let same = large_ways.iter().find(|w| {
                    let pairs = w.iter().zip(&way);
                    w.len() == way.len() && pairs.into_iter().all(|(a, b)| a.kernels == b.kernels)
                });
                let same = same.expect("a kernel that also reads halves");
                let got = ready(&device, &small, &way).run(&device, &of_small);
                let wanted = ready(&device, &large, same).run(&device, &of_large);
                let bits = |all: &[Vec<f32>]| -> Vec<u32> {
                    let of = |x: &f32| if x.is_nan() { u32::MAX } else { x.to_bits() };
                    all.concat().iter().map(of).collect()
                };
                assert!(bits(&got) == bits(&wanted), "{text}\n{:?}", way[0].kernels);
            }
        }
    }
}

/// The numbers of each value that the steps say they need, then those that they say they give.
type Said = [BTreeSet<(String, u32)>; 2];

fn said(schedule: &Schedule, steps: &[Step], at: &Sizes, said: &mut Said) {
    // The values of these programs are read whole.
    let whole = |value: &str, _: u32, _: u32| panic!("a place in `{value}`");
    let mut add = |which: usize, piece: &Piece, from: &Expression, columns: u32| {
        let value = schedule.values.iter().find(|v| v.name == piece.value);
        let value = value.unwrap();
        let trognon_gen::schedule::Place::Memory { rows } = value.place else {
            panic!("`{}` is not in memory", value.name)
        };
        let row = piece.row.floor(at, &whole);
        // Nothing is past the end of a row, or after the last row.
        let from = from.floor(at, &whole);
        for r in row..rows.min(row + piece.rows) {
            let columns = from..value.row.min(from + columns);
            said[which].extend(columns.map(|c| (piece.value.clone(), r * value.row + c)));
        }
    };
    for step in steps {
        match step {
            Step::Needs { piece, kept } => {
                add(0, piece, &piece.column, piece.columns);
                add(0, piece, &kept.from, kept.columns);
            }
            Step::Gives(piece) => add(1, piece, &piece.column, piece.columns),
            _ => {}
        }
    }
    for step in steps {
        if let Step::Each {
            index,
            from,
            to,
            by,
            steps,
        } = step
        {
            for i in (*from..*to).step_by(*by as usize) {
                let mut at = at.clone();
                at.insert(index.clone(), i.to_string());
                self::said(schedule, steps, &at, said);
            }
        }
    }
}

/// ADR 0031: a false declaration gives wrong results once the kernel is joined. One group runs
/// alone, twice, and between the two everything that it does not say it needs changes. What it
/// gives has to stay the same, and it must write all of it and nothing else.
#[test]
fn a_kernel_reads_and_writes_what_it_says() {
    let device = card();
    let mut random = Random(41);
    let known = Known::own();
    let sizes = [1, 2, 3, 4, 16, 32, 64, 128, 256, 512];
    // Only the kernels that this card can run.
    let able = |k: &&trognon_gen::kernel::Kernel| {
        k.uses
            .iter()
            .all(|u| device.features().contains(&u.as_str()))
    };
    for kernel in known.kernels.iter().filter(able) {
        let programs = std::iter::repeat_with(|| draw(kernel.operation(), &mut random, &sizes).1);
        let programs = programs.take(3000).filter(|p| {
            let count = |id: &usize| p.values[*id].row * p.values[*id].rows;
            !kernel.works(p, 0).is_empty() && p.given.iter().map(count).sum::<u32>() < 200_000
        });
        let programs: Vec<_> = programs.take(3).collect();
        assert!(!programs.is_empty(), "{}", kernel.name);
        for program in programs {
            for work in kernel.works(&program, 0) {
                let mut at = Sizes::new();
                for (index, count) in &work.groups {
                    let one = (random.share() * *count as f32) as u32;
                    at.insert(index.clone(), one.to_string());
                }
                let same = |name: &str| name.to_string();
                let group = |name: &str| at.get(name)?.parse().ok().map(Expression::Number);
                let change = Change {
                    kernel: &same,
                    value: &same,
                    name: &group,
                    size: &|n: &u32| Some(*n),
                };
                let mut one = change.schedule(&work.alone()).unwrap();
                one.groups.iter_mut().for_each(|g| g.1 = 1);
                let mut read_and_written = Said::default();
                said(&one, &one.steps, &Sizes::new(), &mut read_and_written);
                let [needs, gives] = read_and_written;
                let all = |random: &mut Random| -> Vec<Vec<f32>> {
                    let of = |v: &trognon_gen::program::Value| {
                        let count = (v.row * v.rows) as usize;
                        match v.below {
                            Some(below) => places(random, count, below as usize),
                            None => random.halves(count, 1.0),
                        }
                    };
                    program.values.iter().map(of).collect()
                };
                let first = all(&mut random);
                let mut second = all(&mut random);
                for (id, value) in program.values.iter().enumerate() {
                    for (i, x) in second[id].iter_mut().enumerate() {
                        if needs.contains(&(value.name.clone(), i as u32)) {
                            *x = first[id][i];
                        }
                    }
                }
                let ready = ready(&device, &program, &[one]);
                let run = |numbers: &[Vec<f32>]| {
                    let names = program.values.iter().map(|v| v.name.as_str());
                    let given: Vec<_> = names.zip(numbers.iter().map(|n| &n[..])).collect();
                    ready.run(&device, &given)
                };
                let (one, two) = (run(&first), run(&second));
                for (r, id) in program.results.iter().enumerate() {
                    let name = &program.values[*id].name;
                    for i in 0..one[r].len() {
                        let what = format!("{}, number {i} of `{name}`", kernel.name);
                        let left = one[r][i] == first[*id][i] && two[r][i] == second[*id][i];
                        if gives.contains(&(name.clone(), i as u32)) {
                            let same = one[r][i].to_bits() == two[r][i].to_bits();
                            assert!(same, "{what} depends on something it does not say");
                        } else {
                            assert!(left, "{what} is written, and it does not say so");
                        }
                    }
                }
            }
        }
    }
}
