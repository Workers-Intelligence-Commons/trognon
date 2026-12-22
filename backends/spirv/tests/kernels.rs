//! Every way that Trognon finds to calculate a program, against the references of its
//! operations. These tests need a graphics card, and fail where there is none.

mod common;
use common::*;
use trognon_gen::{schedule::Kind, text::Expression};
use trognon_spec::{
    attention::attention_reference,
    choice::{choice_reference, sum_reference},
    dot::dot_reference,
    formats::{eighth, power, quarter},
    formula::formula_reference,
    linear_attention::{Correction, Token, linear_attention_reference},
    rms_norm::rms_norm_reference,
    tolerance::{self, F16, F32, stored},
};
use trognon_vulkan::{Device, glsl};

fn judge_product(what: &str, terms: u32, input: &[f32], weights: &[f32], results: &[f32]) {
    let rows = |x: &[f32]| -> Vec<_> { x.chunks(terms as usize).map(wide).collect() };
    let (input, weights) = (rows(input), rows(weights));
    let expected = input.iter().flat_map(|a| {
        weights.iter().map(move |b| Expected {
            result: dot_reference(a, b),
            tolerance: tolerance::dot(F32, a, b),
        })
    });
    judge(what, results, expected);
}

#[test]
fn matrix_product_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(1);
    for (tokens, terms, columns) in [
        (16, 16, 64),
        (128, 48, 64),
        (64, 1024, 64),
        (1, 48, 16),
        (4, 1024, 32),
        (1, 16, 96),
    ] {
        let (inputs, all) = ((tokens * terms) as usize, (columns * terms) as usize);
        let program = program(&format!(
            "give input half {terms} x {tokens}\ngive weights half 16 x {}\nwant y = matrix_product(input, weights)",
            columns / 16 * terms
        ));
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            let check = |what: &str, input: Vec<f32>, weights: Vec<f32>| {
                let results = kernel.run(
                    &device,
                    &[("input", &input), ("weights", &packed(terms, &weights))],
                );
                judge_product(
                    &format!("{tokens} x {terms} x {columns} {:?} {what}", way[0].kernels),
                    terms,
                    &input,
                    &weights,
                    &results[0],
                );
            };
            for left in NUMBERS {
                for right in NUMBERS {
                    // The longest sums are slow to check, so they only take the same kind on both sides.
                    if terms > 48 && left != right {
                        continue;
                    }
                    let (input, weights) =
                        (random.of_kind(inputs, left), random.of_kind(all, right));
                    check(&format!("{left:?} x {right:?}"), input, weights);
                }
            }
            // Some matrix instructions round even whole numbers, within the accepted error (ADR 0033).
            check("whole", random.whole(inputs, 4), random.whole(all, 4));
        }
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

/// The numbers a mix takes, and what the reference makes of them.
struct Mix {
    streams: Vec<f32>,
    weights: Vec<f32>,
    results: Vec<f64>,
    tolerances: Vec<f64>,
}

fn mix(sizes: &Streams, kind: Numbers, random: &mut Random) -> Mix {
    let [rows, width, count] = [sizes.rows, sizes.width, sizes.streams].map(|x| x as usize);
    let streams = random.of_kind(rows * width * count, kind);
    let weights = random.halves(rows * count, 1.0);
    let (mut results, mut tolerances) = (vec![], vec![]);
    for row in 0..rows {
        let by = wide(&weights[row * count..][..count]);
        for column in 0..width {
            let terms: Vec<f64> = (0..count)
                .map(|s| streams[(row * count + s) * width + column] as f64)
                .collect();
            results.push(dot_reference(&by, &terms));
            tolerances.push(tolerance::dot(F32, &by, &terms));
        }
    }
    Mix {
        streams,
        weights,
        results,
        tolerances,
    }
}

fn expected(results: Vec<f64>, tolerances: Vec<f64>) -> impl Iterator<Item = Expected> {
    results
        .into_iter()
        .zip(tolerances)
        .map(|(result, tolerance)| Expected { result, tolerance })
}

/// Normalizes each row. `errors` is how far each number of `x` may already be.
fn normalized(sizes: &Streams, x: &[f64], scale: &[f32], errors: &[f64]) -> Vec<Expected> {
    let (width, floor, scale) = (sizes.width as usize, FLOOR.parse().unwrap(), wide(scale));
    let rows = x.chunks(width).zip(errors.chunks(width));
    rows.flat_map(|(x, errors)| {
        let x = x.to_vec();
        expected(
            rms_norm_reference(&x, &scale, floor),
            tolerance::rms_norm(F32, &x, &scale, floor, errors),
        )
    })
    .collect()
}

#[test]
fn mix_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(6);
    for sizes in STREAMS {
        let program = sizes.mix();
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            for kind in NUMBERS {
                let mix = mix(&sizes, kind, &mut random);
                let got = kernel.run(
                    &device,
                    &[("streams", &mix.streams), ("weights", &mix.weights)],
                );
                judge(
                    &format!("{sizes:?} {kind:?}"),
                    &got[0],
                    expected(mix.results, mix.tolerances),
                );
            }
        }
    }
}

/// Each token in turn, in runs of any length: the rows kept from one run serve in the next.
#[test]
fn short_convolution_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(9);
    for (rows, width, taps) in [(1, 512, 4), (2, 256, 4), (61, 768, 4), (16, 256, 2)] {
        let program = program(&format!(
            "give input half {width} x {rows}\ngive weights half {width} x {taps}\ngive before half {width} x {}\nwant y, before = short_convolution(input, weights, before)",
            taps - 1
        ));
        let kernel = ready(&device, &program, &ways(&program)[0]);
        for kind in NUMBERS {
            let input = random.of_kind(rows * width, kind);
            let weights = random.halves(taps * width, 1.0);
            let before = random.of_kind((taps - 1) * width, kind);
            let given = [
                ("input", &input[..]),
                ("weights", &weights[..]),
                ("before", &before[..]),
            ];
            let got = kernel.run(&device, &given);
            let all = [&before[..], &input[..]].concat();
            assert_eq!(
                got[1],
                all[rows * width..],
                "the rows kept for the next run"
            );
            let column = |from: &[f32], first: usize, column: usize| -> Vec<f64> {
                let mut rows = from[first * width..].chunks(width).take(taps);
                rows.by_ref().map(|row| row[column] as f64).collect()
            };
            let wanted = (0..rows * width).map(|i| {
                let (terms, by) = (
                    column(&all, i / width, i % width),
                    column(&weights, 0, i % width),
                );
                Expected {
                    result: dot_reference(&by, &terms),
                    tolerance: tolerance::dot(F32, &by, &terms),
                }
            });
            judge(&format!("{rows} x {width} {kind:?}"), &got[0], wanted);
        }
    }
}

/// Formulas as models write them, with values of every size they can take.
#[test]
fn formulas_follow_their_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(10);
    for formula in [
        "x / (1 + exp(-x))",
        "x * (g / (1 + exp(-g)))",
        "max(0, 16 * tanh(x / 16)) * max(0, 16 * tanh(x / 16))",
        "single(exp(-exp(one) * (max(b, 0) + log(1 + exp(-max(b, -b))))))",
        "row * x + one * g - 0.5",
        "single(-max(-sqrt(max(x, 0)), -each * 2))",
        "x / g",
        "x[0 to 1] * g + x",
        "one * g",
        "x[128 to 384] * 2 - x[0 to 256] + g[255 to 256]",
        "single(x[3 to 20] * one)",
    ] {
        let sizes = [(512, 3), (24, 5), (1, 7), (3072, 1)];
        // A part of a row has to be in the row.
        let sizes = if formula.contains('[') {
            &sizes[..1]
        } else {
            &sizes
        };
        for &(width, rows) in sizes {
            let single = |name: &str, row: usize, rows: usize| {
                let given = format!("give {name} single {row} x {rows}\n");
                if formula.contains(name) {
                    given
                } else {
                    String::new()
                }
            };
            let half = |name: &str| {
                let given = format!("give {name} half {width} x {rows}\n");
                if formula.contains(name) {
                    given
                } else {
                    String::new()
                }
            };
            let text = [
                half("g"),
                single("one", 1, 1),
                single("row", width, 1),
                single("each", 1, rows),
            ];
            let b = if formula.contains("(b") {
                format!("give b single {width} x {rows}\n")
            } else {
                String::new()
            };
            // A name of its own, so that the letters of `exp` and `max` do not count.
            let x = format!("give x half {width} x {rows}\n");
            let program = program(&format!("{x}{}{b}want y = {formula}", text.concat()));
            let applied = &program.operations[0];
            let own = applied.operation.formula.as_ref().unwrap();
            let firsts = &own.firsts;
            let exact = own.formula.with(&|n| n.parse::<f64>().unwrap());
            for way in ways(&program) {
                let kernel = ready(&device, &program, &way);
                for kind in NUMBERS {
                    let numbers: Vec<(String, Vec<f32>)> = program
                        .values
                        .iter()
                        .map(|v| {
                            let count = (v.row * v.rows) as usize;
                            let kind = if v.kind == Kind::Single {
                                Numbers::Ordinary
                            } else {
                                kind
                            };
                            (v.name.clone(), random.of_kind(count, kind))
                        })
                        .collect();
                    let given: Vec<(&str, &[f32])> = numbers
                        .iter()
                        .filter(|n| n.0 != "y")
                        .map(|n| (&n.0[..], &n.1[..]))
                        .collect();
                    let got = kernel.run(&device, &given);
                    let width = program.values.last().unwrap().row as usize;
                    for (i, got) in got[0].iter().enumerate() {
                        let (row, column) = (i / width, i % width);
                        let reads = applied.reads();
                        let ports = reads.iter().zip(firsts).zip(&applied.operation.ports);
                        let read = ports
                            .map(|((id, first), port)| {
                                let v = &program.values[*id];
                                let row = if v.rows == 1 { 0 } else { row };
                                let one = port.row == Expression::Number(1);
                                let column = *first as usize + if one { 0 } else { column };
                                numbers[*id].1[row * v.row as usize + column] as f64
                            })
                            .collect();
                        let Some(result) = formula_reference(&exact, &read) else {
                            continue;
                        };
                        let tolerance = tolerance::formula(F32, &exact, &read, result);
                        judge(
                            &format!("{formula} on {read:?}"),
                            &[*got],
                            [Expected { result, tolerance }],
                        );
                    }
                }
            }
        }
    }
}

/// A formula can write over a value that it reads.
#[test]
fn a_formula_can_take_the_place_of_what_it_reads() {
    let device = Device::open().unwrap();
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

/// Each part of a row is normalized as if it were alone.
#[test]
fn rms_norm_by_groups_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(11);
    let floor: f64 = FLOOR.parse().unwrap();
    for (width, rows, groups) in [(1536, 5, 24), (3072, 3, 24), (512, 2, 2), (256, 1, 64)] {
        let program = program(&format!(
            "give x half {width} x {rows}\ngive scale half {width} x 1\nwant y = rms_norm(x, scale, floor = {FLOOR}, groups = {groups})"
        ));
        let kernel = ready(&device, &program, &ways(&program)[0]);
        let group = width / groups;
        for kind in NUMBERS {
            let x = random.of_kind(width * rows, kind);
            let scale = random.halves(width, 1.0);
            let got = kernel.run(&device, &[("x", &x), ("scale", &scale)]);
            let wanted = x.chunks(group).enumerate().flat_map(|(i, x)| {
                let (x, scale) = (wide(x), wide(&scale[i % groups * group..][..group]));
                let errors = vec![0.0; group];
                expected(
                    rms_norm_reference(&x, &scale, floor),
                    tolerance::rms_norm(F32, &x, &scale, floor, &errors),
                )
            });
            judge(&format!("{width} in {groups} {kind:?}"), &got[0], wanted);
        }
    }
}

#[test]
fn rms_norm_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(7);
    for sizes in STREAMS {
        let program = sizes.norm();
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            for kind in NUMBERS {
                let x = random.of_kind((sizes.rows * sizes.width) as usize, kind);
                let scale = random.halves(sizes.width as usize, 1.0);
                let got = kernel.run(&device, &[("mixed", &x), ("scale", &scale)]);
                let wanted = normalized(&sizes, &wide(&x), &scale, &vec![0.0; x.len()]);
                judge(&format!("{sizes:?} {kind:?}"), &got[0], wanted);
            }
        }
    }
}

/// Three operations in a row: every choice of what is joined follows the three references.
#[test]
fn a_chain_follows_its_references_however_it_is_joined() {
    let device = Device::open().unwrap();
    let mut random = Random(8);
    for sizes in STREAMS {
        let program = sizes.three();
        let ways = ways(&program);
        let mut kernels: Vec<_> = ways.iter().map(|w| w.len()).collect();
        kernels.sort();
        assert_eq!(kernels, [1, 2, 2, 3]);
        for way in ways {
            let kernel = ready(&device, &program, &way);
            for kind in NUMBERS {
                let mix = mix(&sizes, kind, &mut random);
                // A mix too large for 16 bits is infinite, and nothing can be asked of what follows.
                if mix.results.iter().any(|x| x.abs() > 65000.0) {
                    continue;
                }
                let scale = random.halves(sizes.width as usize, 1.0);
                let gains = random.halves(sizes.rows as usize, 2.0);
                let given: [(&str, &[f32]); 4] = [
                    ("streams", &mix.streams),
                    ("weights", &mix.weights),
                    ("scale", &scale),
                    ("gains", &gains),
                ];
                let got = kernel.run(&device, &given);
                // A kernel may round what passes from one operation to the next to 16 bits, or not.
                let errors: Vec<f64> = mix
                    .results
                    .iter()
                    .zip(&mix.tolerances)
                    .map(|(x, t)| t + tolerance::stored(F16, *x))
                    .collect();
                let wanted = normalized(&sizes, &mix.results, &scale, &errors)
                    .into_iter()
                    .enumerate()
                    .map(|(i, n)| {
                        let gain = gains[i / sizes.width as usize] as f64;
                        let before = n.tolerance + tolerance::stored(F16, n.result);
                        let own = tolerance::dot(F32, &[gain], &[n.result]);
                        Expected {
                            result: gain * n.result,
                            tolerance: gain.abs() * before + own,
                        }
                    });
                judge(
                    &format!("{sizes:?} {kind:?}, {} kernels", way.len()),
                    &got[0],
                    wanted,
                );
            }
        }
    }
}

/// What one row of the state of one head sees.
fn tokens(
    layer: &Layer,
    values: &[f32],
    rest: &Rest,
    head: usize,
    value: usize,
) -> Vec<Token<f64>> {
    let [key, corrections, heads, width] =
        [layer.key, layer.corrections, layer.heads, VALUES].map(|x| x as usize);
    (0..layer.tokens as usize)
        .map(|t| {
            // This head, among those of all the tokens.
            let head = t * heads + head;
            let correction = |c: usize| {
                let at = head * corrections + c;
                Correction {
                    key: wide(&rest.keys[at * key..][..key]),
                    value: values[at * width + value] as f64,
                    strength: rest.strength[at] as f64,
                }
            };
            Token {
                query: wide(&rest.queries[head * key..][..key]),
                keep: rest.keep[head] as f64,
                corrections: (0..corrections).map(correction).collect(),
            }
        })
        .collect()
}

#[test]
fn linear_attention_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(3);
    for (tokens_, key, corrections) in [
        (1, 128, 3),
        (16, 128, 3),
        (61, 128, 1),
        (256, 64, 2),
        (1021, 16, 1),
    ] {
        let layer = Layer {
            tokens: tokens_,
            terms: 16,
            heads: 3,
            key,
            corrections,
        };
        let program = layer.attention();
        let kernel = ready(&device, &program, &ways(&program)[0]);
        for kind in NUMBERS {
            let values = random.of_kind((layer.tokens * layer.results()) as usize, kind);
            let rest = rest(&layer, &mut random);
            let got = kernel.run(&device, &given(&values, &rest));
            let rows = (layer.heads * VALUES) as usize;
            for row in (0..rows).step_by(7) {
                let state = wide(&rest.state[row * key as usize..][..key as usize]);
                let tokens = tokens(
                    &layer,
                    &values,
                    &rest,
                    row / VALUES as usize,
                    row % VALUES as usize,
                );
                let tolerances = tolerance::linear_attention(F32, &state, &tokens);
                let (wanted, _) = linear_attention_reference(state, &tokens);
                let results: Vec<f32> = got[0].iter().skip(row).step_by(rows).copied().collect();
                judge(
                    &format!("{layer:?} {kind:?} row {row}"),
                    &results,
                    expected(wanted, tolerances),
                );
            }
        }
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

/// Joined to a matrix product, linear attention does the same calculation, so no bit changes.
#[test]
fn joining_a_product_to_attention_changes_no_bit() {
    let device = Device::open().unwrap();
    let mut random = Random(4);
    let layer = Layer {
        tokens: 64,
        terms: 256,
        heads: 3,
        key: 64,
        corrections: 1,
    };
    let input = random.halves((layer.tokens * layer.terms) as usize, 0.5);
    let weights = packed(
        layer.terms,
        &random.halves((layer.results() * layer.terms) as usize, 0.02),
    );
    let rest = rest(&layer, &mut random);
    let given = [
        &given(&[], &rest)[1..],
        &[("input", &input[..]), ("weights", &weights[..])],
    ]
    .concat();
    let program = layer.both();
    let (mut joined, mut apart) = (0, vec![]);
    // Those apart first, since the others are compared with them.
    let mut ways = ways(&program);
    ways.sort_by_key(|way| std::cmp::Reverse(way.len()));
    for way in ways {
        if way
            .iter()
            .any(|c| glsl::group_memory(c) > device.group_memory())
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

/// The clock of the card has given no time at all to kernels that ran for a millisecond.
#[test]
fn the_card_and_the_processor_agree_on_time() {
    let device = Device::open().unwrap();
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
    let kernel = ready(&device, &program, &ways(&program)[0]);
    // Ten launches in a row, so that sending them takes little of the time.
    let plan = kernel.plan(&device, &given(&values, &rest), 10);
    // Other programs can only make the processor wait longer, so the closest run counts.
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

/// Places in a row of `below` numbers, as a value of whole numbers holds them.
fn places(random: &mut Random, count: usize, below: usize) -> Vec<f32> {
    (0..count)
        .map(|_| (random.share() * below as f32) as usize as f32)
        .collect()
}

#[test]
fn choose_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(12);
    for (width, rows, count) in [
        (512, 3, 10),
        (256, 1, 256),
        (3, 4, 2),
        (100, 5, 1),
        (4096, 2, 7),
    ] {
        let program = program(&format!(
            "give x single {width} x {rows}\nwant places = choose(x, count = {count})"
        ));
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            let check = |what: &str, x: Vec<f32>| {
                let got = &kernel.run(&device, &[("x", &x)])[0];
                for (x, got) in x.chunks(width).zip(got.chunks(count)) {
                    let chosen = choice_reference(&wide(x), count);
                    let wanted: Vec<_> = (0..width).filter(|i| chosen[*i]).collect();
                    let mut got: Vec<_> = got.iter().map(|p| *p as usize).collect();
                    got.sort();
                    assert_eq!(got, wanted, "{what}, {count} of {width}");
                }
            };
            for kind in NUMBERS {
                check(&format!("{kind:?}"), random.of_kind(width * rows, kind));
            }
            // Many equal numbers, some infinite ones, and zeros of both signs.
            check("whole", random.whole(width * rows, 3));
            let odd = [
                0.0,
                -0.0,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::MAX,
                -1e-40,
            ];
            let of = places(&mut random, width * rows, odd.len());
            check("odd", of.iter().map(|i| odd[*i as usize]).collect());
        }
        // The places stay in the row, and are all different, even when no number is valid.
        let kernel = ready(&device, &program, &ways(&program)[0]);
        let got = &kernel.run(&device, &[("x", &vec![f32::NAN; width * rows])])[0];
        for got in got.chunks(count) {
            let mut got: Vec<_> = got.iter().map(|p| *p as usize).collect();
            got.sort();
            got.dedup();
            assert!(got.len() == count && got[count - 1] < width, "{got:?}");
        }
    }
}

/// Each row of the result with a matrix of its own, when the rows of `left` serve once or more.
#[test]
fn chosen_product_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(13);
    for (terms, columns, matrices, count, rows, serving) in [
        (48, 64, 5, 3, 2, 3),
        (48, 64, 5, 3, 2, 1),
        (768, 128, 4, 2, 3, 2),
        (16, 16, 2, 1, 1, 1),
    ] {
        let results = count * rows;
        let program = program(&format!(
            "give left half {terms} x {}\ngive right half 16 x {}\ngive chosen whole {count} x {rows} below {matrices}\nwant y = chosen_product(left, right, chosen, columns = {columns})",
            results / serving,
            columns / 16 * terms * matrices
        ));
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            for kind in NUMBERS {
                let left = random.of_kind(terms * results / serving, kind);
                let weights = random.of_kind(terms * columns * matrices, Numbers::Ordinary);
                let one = weights.chunks(terms * columns);
                let right: Vec<f32> = one.clone().flat_map(|w| packed(terms as u32, w)).collect();
                let mut chosen = places(&mut random, results, matrices);
                chosen[0] = matrices as f32 - 1.0;
                let got = kernel.run(
                    &device,
                    &[("left", &left), ("right", &right), ("chosen", &chosen)],
                );
                let matrices: Vec<_> = one.collect();
                let what = format!("{terms} x {columns}, {count} of {rows}, {kind:?}");
                for (row, got) in got[0].chunks(columns).enumerate() {
                    let left = &left[row / serving * terms..][..terms];
                    let matrix = matrices[chosen[row] as usize];
                    judge_product(&what, terms as u32, left, matrix, got);
                }
            }
        }
    }
}

/// The sum of a formula, and formulas that read the numbers at chosen places.
#[test]
fn sums_and_chosen_places_follow_their_references() {
    let device = Device::open().unwrap();
    let mut random = Random(14);
    for (width, rows, count) in [(512, 3, 10), (24, 5, 256), (3072, 1, 3), (1, 2, 1)] {
        for formula in [
            "sum(x * g)",
            "sum(x[places])",
            "x[places] / 2 + g[0 to 1]",
            "one[places] - x[places]",
        ] {
            let program = program(&format!(
                "give x half {width} x {rows}\ngive g half {width} x {rows}\ngive one single {width} x 1\ngive places whole {count} x {rows} below {width}\nwant y = single({formula})"
            ));
            let one = random.of_kind(width, Numbers::Ordinary);
            let places = places(&mut random, count * rows, width);
            for way in ways(&program) {
                let kernel = ready(&device, &program, &way);
                for kind in [Numbers::Ordinary, Numbers::Tiny, Numbers::Zero] {
                    let mut halves = || random.of_kind(width * rows, kind);
                    let (x, g) = (halves(), halves());
                    let given: [(&str, &[f32]); 4] =
                        [("x", &x), ("g", &g), ("one", &one), ("places", &places)];
                    let got = &kernel.run(&device, &given)[0];
                    // What each number of the result is the sum of.
                    let sums = (0..rows).flat_map(|row| {
                        let of = |all: &[f32]| wide(&all[row * width..][..width]);
                        let (x, g) = (of(&x), of(&g));
                        let places = places[row * count..][..count].iter().map(|p| *p as usize);
                        match formula {
                            "sum(x * g)" => vec![x.iter().zip(&g).map(|(x, g)| x * g).collect()],
                            "sum(x[places])" => vec![places.map(|p| x[p]).collect()],
                            "one[places] - x[places]" => {
                                places.map(|p| vec![one[p] as f64, -x[p]]).collect()
                            }
                            _ => places.map(|p| vec![x[p] / 2.0, g[0]]).collect::<Vec<_>>(),
                        }
                    });
                    let mut count = 0;
                    for (i, terms) in sums.enumerate() {
                        let rounded = |x: &f64| stored(F32, *x);
                        let errors: Vec<f64> = terms.iter().map(rounded).collect();
                        let result = sum_reference(&terms);
                        assert!(
                            (got[i] as f64 - result).abs()
                                <= tolerance::sum_of(F32, &terms, &errors),
                            "{formula}, {width} x {rows}, {kind:?}, {i}: {} for {result}",
                            got[i]
                        );
                        count += 1;
                    }
                    assert_eq!(count, got.len());
                }
            }
        }
    }
}

/// Among the first numbers of a row only, when they are fewer or more than what is chosen.
#[test]
fn choose_among_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(15);
    for (width, rows, count) in [(512, 6, 10), (300, 6, 300), (3, 4, 2), (4500, 6, 2048)] {
        let program = program(&format!(
            "give x single {width} x {rows}\ngive among whole 1 x {rows} below {}\nwant places = choose_among(x, among, count = {count})",
            width + 1
        ));
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            let mut check = |what: &str, x: Vec<f32>| {
                let mut among = places(&mut random, rows, width + 1);
                let limits = [0, 1, count, count + 1, width];
                for (among, limit) in among.iter_mut().zip(limits) {
                    *among = limit.min(width) as f32;
                }
                let got = &kernel.run(&device, &[("x", &x), ("among", &among)])[0];
                for (row, got) in got.chunks(count).enumerate() {
                    let among = among[row] as usize;
                    let chosen = choice_reference(&wide(&x[row * width..][..among]), count);
                    let wanted: Vec<_> = (0..among).filter(|i| chosen[*i]).collect();
                    let mut got: Vec<_> = got.iter().map(|p| *p as usize).collect();
                    assert!(
                        got[wanted.len()..].iter().all(|p| *p == 0),
                        "{what}, {among} of {width}: what is left has to be 0"
                    );
                    got.truncate(wanted.len());
                    got.sort();
                    assert_eq!(got, wanted, "{what}, {count} among {among} of {width}");
                }
            };
            let all = width * rows;
            let mut random = Random(16);
            for kind in NUMBERS {
                check(&format!("{kind:?}"), random.of_kind(all, kind));
            }
            check("whole", random.whole(all, 3));
            let odd = [
                0.0,
                -0.0,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::MAX,
                -1e-30,
            ];
            let of = places(&mut random, all, odd.len());
            check("odd", of.iter().map(|i| odd[*i as usize]).collect());
        }
    }
}

/// Each token with places of its own, from a single one to all that a row can hold.
#[test]
fn chosen_attention_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(17);
    for (heads, key, rows, count, tokens) in
        [(16, 256, 40, 12, 3), (8, 64, 100, 7, 4), (16, 16, 5, 5, 1)]
    {
        let program = program(&format!(
            "give q half {} x {tokens}\ngive k half {key} x {rows}\ngive v half {key} x {rows}\ngive places whole {count} x {tokens} below {rows}\ngive among whole 1 x {tokens} below {}\nwant y = chosen_attention(q, k, v, places, among)",
            heads * key,
            rows + 1
        ));
        let kernels: Vec<_> = ways(&program)
            .into_iter()
            .map(|way| (ready(&device, &program, &way), way))
            .collect();
        for scores in NUMBERS {
            for values in NUMBERS {
                let q = random.of_kind(heads * key * tokens, scores);
                let k = random.of_kind(key * rows, scores);
                let v = random.of_kind(key * rows, values);
                let places = places(&mut random, count * tokens, rows);
                // One place, then more than a row of places holds, then some of them.
                let among: Vec<f32> = (0..tokens)
                    .map(|t| [1, rows, count / 2 + 1, count][t % 4] as f32)
                    .collect();
                let given: [(&str, &[f32]); 5] = [
                    ("q", &q),
                    ("k", &k),
                    ("v", &v),
                    ("places", &places),
                    ("among", &among),
                ];
                let row = |all: &[f32], row: usize| wide(&all[row * key..][..key]);
                let wanted = (0..tokens).flat_map(|t| {
                    let many = (among[t] as usize).min(count);
                    let chosen = places[t * count..][..many].iter().map(|p| *p as usize);
                    let chosen: Vec<_> = chosen.collect();
                    let keys: Vec<_> = chosen.iter().map(|p| row(&k, *p)).collect();
                    let values: Vec<_> = chosen.iter().map(|p| row(&v, *p)).collect();
                    let q = &q;
                    (0..heads * key).map(move |i| {
                        let query = row(q, t * heads + i / key);
                        let value = values.iter().map(|v| v[i % key]).collect();
                        Expected {
                            result: attention_reference(&query, &keys, &value),
                            tolerance: tolerance::attention(F32, &query, &keys, &value),
                        }
                    })
                });
                // The reference is slow, so it serves for every way.
                let (results, tolerances): (Vec<f64>, Vec<f64>) =
                    wanted.map(|e| (e.result, e.tolerance)).unzip();
                for (kernel, way) in &kernels {
                    let what = format!(
                        "{heads} x {key}, {count} of {rows}, {scores:?} {values:?} {:?}",
                        way[0].kernels
                    );
                    let got = kernel.run(&device, &given);
                    judge(
                        &what,
                        &got[0],
                        expected(results.clone(), tolerances.clone()),
                    );
                }
            }
        }
    }
}

/// Both ways to put rows in a memory: the new ones are there, and no other number has moved.
#[test]
fn stores_change_only_their_rows() {
    let device = Device::open().unwrap();
    let mut random = Random(18);
    for (width, count, rows) in [(256, 1, 32), (128, 5, 16), (64, 16, 16), (16, 3, 48)] {
        let text = "give x half WIDTH x COUNT\ngive first whole 1 x 1 below LIMIT\n"
            .replace("WIDTH", &width.to_string())
            .replace("COUNT", &count.to_string())
            .replace("LIMIT", &(rows - count + 1).to_string());
        for (operation, row, all) in [
            ("store", width, rows),
            ("store_packed", 16, rows / 16 * width),
        ] {
            let program = program(&format!(
                "{text}give memory half {row} x {all}\nmemory = {operation}(x, first, memory)"
            ));
            for way in ways(&program) {
                let kernel = ready(&device, &program, &way);
                for first in [0, 1.min(rows - count), rows - count] {
                    let x = random.of_kind(width * count, Numbers::Spread);
                    let before = random.of_kind(width * rows, Numbers::Spread);
                    let first_given = [first as f32];
                    let mut wanted = before.clone();
                    wanted[first * width..][..count * width].copy_from_slice(&x);
                    let as_stored = |m: &[f32]| match operation {
                        "store" => m.to_vec(),
                        _ => packed(width as u32, m),
                    };
                    let memory = as_stored(&before);
                    let given: [(&str, &[f32]); 3] =
                        [("x", &x), ("first", &first_given), ("memory", &memory)];
                    let got = kernel.run(&device, &given);
                    assert!(
                        got[0] == as_stored(&wanted),
                        "{operation}, {count} rows of {width} from {first} in {rows}"
                    );
                }
            }
        }
    }
}

#[test]
fn chosen_rows_are_the_ones_of_the_table() {
    let device = Device::open().unwrap();
    let mut random = Random(19);
    for (width, given, rows) in [(256, 40, 1), (3072, 5, 9), (12, 300, 7)] {
        let program = program(&format!(
            "give table half {width} x {given}\ngive chosen whole 1 x {rows} below {given}\nwant y = chosen_rows(table, chosen)"
        ));
        let table = random.of_kind(width * given, Numbers::Spread);
        let mut chosen = places(&mut random, rows, given);
        chosen[rows - 1] = given as f32 - 1.0;
        let wanted: Vec<f32> = chosen
            .iter()
            .flat_map(|p| table[*p as usize * width..][..width].to_vec())
            .collect();
        for way in ways(&program) {
            let got = ready(&device, &program, &way)
                .run(&device, &[("table", &table), ("chosen", &chosen)]);
            assert!(got[0] == wanted, "{rows} rows of {width} among {given}");
        }
    }
}

/// Programs where kernels and formulas read small numbers in different ways.
fn small_programs(kind: &str) -> Vec<String> {
    let give = |row: usize, rows: usize| {
        format!(
            "give powers power {row} x {}\ngive small {kind} {row} x {rows} scaled by powers\n",
            rows / 32
        )
    };
    vec![
        // Four numbers at a time, one at a time, a sum, a part of a row, and chosen places.
        format!("{}want y = small * 1", give(256, 64)),
        format!("{}want y = small * 1", give(6, 64)),
        // Six powers, which do not fill two words of 32 bits.
        format!("{}want y = small * 1", give(6, 32)),
        format!("{}want y = sum(small)", give(16, 64)),
        format!("{}want y = small[3 to 8] * 1", give(16, 64)),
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
            "{}give chosen whole 3 x 64 below 16\nwant y = small[chosen] * 1",
            give(16, 64)
        ),
        format!(
            "{}give chosen whole 1 x 5 below 64\nwant y = chosen_rows(small, chosen)",
            give(256, 64)
        ),
        format!(
            "give x half 64 x 4\n{}want y = matrix_product(x, small)",
            give(16, 256)
        ),
        format!(
            "give x half 64 x 3\n{}give chosen whole 2 x 3 below 4\nwant y = chosen_product(x, small, chosen, columns = 64)",
            give(16, 1024)
        ),
    ]
}

/// Small numbers give the same bits as the numbers of 16 bits that they stand for.
#[test]
fn small_numbers_are_read_like_the_halves_they_stand_for() {
    let device = Device::open().unwrap();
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
            let row = small.values[small.named("small").unwrap()].row as usize;
            let decoded: Vec<f32> = find("small")
                .iter()
                .enumerate()
                .map(|(i, code)| {
                    let number = match kind {
                        "quarter" => quarter(*code as u8).unwrap(),
                        _ => eighth(*code as u8),
                    };
                    let scale = power(find("powers")[i / row / 32 * row + i % row] as u8);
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
            let large_ways = ways(&large);
            for way in ways(&small) {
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
