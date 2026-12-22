//! Every way that Trognon finds to calculate a program, against the references of its
//! operations. These tests need a graphics card, and fail where there is none.

mod common;
use common::*;
use trognon_spec::{
    dot::dot_reference,
    linear_attention::{Correction, Token, linear_attention_reference},
    rms_norm::rms_norm_reference,
    tolerance::{self, F16, F32},
};
use trognon_vulkan::{Device, glsl};

fn judge_product(what: &str, layer: &Layer, input: &[f32], weights: &[f32], results: &[f32]) {
    let rows = |x: &[f32]| -> Vec<_> { x.chunks(layer.terms as usize).map(wide).collect() };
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
    for (tokens, terms, key) in [(16, 16, 16), (128, 48, 64), (64, 1024, 128)] {
        let layer = Layer {
            tokens,
            terms,
            heads: 1,
            key,
            corrections: 1,
        };
        let (inputs, all) = (
            (tokens * terms) as usize,
            (layer.results() * terms) as usize,
        );
        let program = layer.product();
        for way in ways(&program) {
            let kernel = ready(&device, &program, &way);
            let check = |what: &str, input: Vec<f32>, weights: Vec<f32>| {
                let results = kernel.run(
                    &device,
                    &[("input", &input), ("weights", &packed(&layer, &weights))],
                );
                judge_product(
                    &format!("{layer:?} {:?} {what}", way[0].kernels),
                    &layer,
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
        width: 256,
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
fn tokens(layer: &Layer, mixed: &[f32], rest: &Rest, head: usize, value: usize) -> Vec<Token<f64>> {
    let (key, corrections, heads) = (
        layer.key as usize,
        layer.corrections as usize,
        layer.heads as usize,
    );
    let per_head = layer.per_head() as usize;
    (0..layer.tokens as usize)
        .map(|t| {
            let mine = &mixed[(t * heads + head) * per_head..][..per_head];
            let (query, others) = mine.split_at(key);
            let (keys, values) = others.split_at(corrections * key);
            Token {
                query: wide(query),
                keep: rest.keep[t * heads + head] as f64,
                corrections: (0..corrections)
                    .map(|c| Correction {
                        key: wide(&keys[c * key..][..key]),
                        value: values[c * VALUES as usize + value] as f64,
                        strength: rest.strength[(t * heads + head) * corrections + c] as f64,
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Queries, keys and values as a model gives them: keys and queries of length one.
fn mixed(layer: &Layer, random: &mut Random, values: Numbers) -> Vec<f32> {
    let mut mixed = random.halves((layer.tokens * layer.results()) as usize, 1.0);
    let normal = (layer.key * (1 + layer.corrections)) as usize;
    for head in mixed.chunks_mut(layer.per_head() as usize) {
        for key in head[..normal].chunks_mut(layer.key as usize) {
            let length = key.iter().map(|x| x * x).sum::<f32>().sqrt();
            key.iter_mut().for_each(|x| {
                *x = trognon_vulkan::half::to(trognon_vulkan::half::from(*x / length))
            });
        }
        let others = head.len() - normal;
        head[normal..].copy_from_slice(&random.of_kind(others, values));
    }
    mixed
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
            let mixed = mixed(&layer, &mut random, kind);
            let rest = rest(&layer, &mut random);
            let got = kernel.run(&device, &given(&mixed, &rest));
            let rows = (layer.heads * VALUES) as usize;
            for row in (0..rows).step_by(7) {
                let state = wide(&rest.state[row * key as usize..][..key as usize]);
                let tokens = tokens(
                    &layer,
                    &mixed,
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

fn given<'a>(mixed: &'a [f32], rest: &'a Rest) -> [(&'a str, &'a [f32]); 4] {
    [
        ("mixed", mixed),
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
        &layer,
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
    let (mixed, rest) = (
        mixed(&layer, &mut random, Numbers::Ordinary),
        rest(&layer, &mut random),
    );
    let program = layer.attention();
    let kernel = ready(&device, &program, &ways(&program)[0]);
    // Ten launches in a row, so that sending them takes little of the time.
    let plan = kernel.plan(&device, &given(&mixed, &rest), 10);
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
