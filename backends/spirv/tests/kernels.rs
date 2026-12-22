//! Every kernel, alone and joined, against the reference of its operation.
//! These tests need a graphics card, and fail where there is none.

mod common;
use common::*;
use trognon_gen::compositions::{FLOOR, Layer, Streams, Tile, VALUES};
use trognon_spec::{
    dot::dot_reference,
    linear_attention::{Correction, Token, linear_attention_reference},
    rms_norm::rms_norm_reference,
    tolerance::{self, F16, F32},
};
use trognon_vulkan::{Device, Launch};

const TILES: [Tile; 9] = [
    Tile::Matrix {
        rows: 1,
        columns: 1,
    },
    Tile::Matrix {
        rows: 2,
        columns: 2,
    },
    Tile::Matrix {
        rows: 1,
        columns: 4,
    },
    Tile::Matrix {
        rows: 4,
        columns: 1,
    },
    Tile::Matrix {
        rows: 4,
        columns: 4,
    },
    Tile::Matrix {
        rows: 8,
        columns: 2,
    },
    Tile::Matrix {
        rows: 8,
        columns: 4,
    },
    Tile::Plain { rows: 4 },
    Tile::Plain { rows: 16 },
];

fn layer(tokens: u32, terms: u32, heads: u32) -> Layer {
    Layer {
        tokens,
        terms,
        heads,
        key: 128,
        corrections: 3,
    }
}

fn product(
    device: &Device,
    layer: &Layer,
    kernel: &Ready,
    input: &[f32],
    weights: &[f32],
) -> Vec<f32> {
    let results = empty(device, (layer.tokens * layer.results()) as usize);
    let buffers = [
        halves(device, input),
        halves(device, &packed(layer, weights)),
        results.clone(),
    ];
    kernel.run(device, &buffers);
    read_halves(&results)
}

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
    for tile in TILES {
        for (tokens, terms) in [(16, 16), (128, 48), (64, 1024)] {
            let layer = layer(tokens, terms, 1);
            if !layer.fits(tile) {
                continue;
            }
            let kernel = ready(&device, &layer.product_alone(tile));
            let (inputs, all) = (
                (tokens * terms) as usize,
                (layer.results() * terms) as usize,
            );
            for left in NUMBERS {
                for right in NUMBERS {
                    // The longest sums are slow to check, so they only take the same kind on both sides.
                    if terms > 48 && left != right {
                        continue;
                    }
                    let (input, weights) =
                        (random.of_kind(inputs, left), random.of_kind(all, right));
                    let results = product(&device, &layer, &kernel, &input, &weights);
                    judge_product(
                        &format!("{layer:?} {tile:?} {left:?} x {right:?}"),
                        &layer,
                        &input,
                        &weights,
                        &results,
                    );
                }
            }
            // Some matrix instructions round even whole numbers, within the accepted error (ADR 0033).
            let (input, weights) = (random.whole(inputs, 4), random.whole(all, 4));
            let results = product(&device, &layer, &kernel, &input, &weights);
            judge_product(
                &format!("{layer:?} {tile:?} whole"),
                &layer,
                &input,
                &weights,
                &results,
            );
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
        let kernel = ready(&device, &sizes.mix_alone());
        for kind in NUMBERS {
            let mix = mix(&sizes, kind, &mut random);
            let got = empty(&device, mix.results.len());
            kernel.run(
                &device,
                &[
                    halves(&device, &mix.streams),
                    singles(&device, &mix.weights),
                    got.clone(),
                ],
            );
            judge(
                &format!("{sizes:?} {kind:?}"),
                &read_halves(&got),
                expected(mix.results, mix.tolerances),
            );
        }
    }
}

#[test]
fn rms_norm_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(7);
    for sizes in STREAMS {
        let kernel = ready(&device, &sizes.norm_alone());
        for kind in NUMBERS {
            let x = random.of_kind((sizes.rows * sizes.width) as usize, kind);
            let scale = random.halves(sizes.width as usize, 1.0);
            let got = empty(&device, x.len());
            kernel.run(
                &device,
                &[halves(&device, &x), halves(&device, &scale), got.clone()],
            );
            let wanted = normalized(&sizes, &wide(&x), &scale, &vec![0.0; x.len()]);
            judge(&format!("{sizes:?} {kind:?}"), &read_halves(&got), wanted);
        }
    }
}

#[test]
fn mix_joined_to_rms_norm_follows_both_references() {
    let device = Device::open().unwrap();
    let mut random = Random(8);
    for sizes in STREAMS {
        let kernel = ready(&device, &sizes.joined());
        for kind in NUMBERS {
            let mix = mix(&sizes, kind, &mut random);
            // A mix too large for 16 bits is infinite, and nothing can be asked of what follows.
            if mix.results.iter().any(|x| x.abs() > 65000.0) {
                continue;
            }
            let scale = random.halves(sizes.width as usize, 1.0);
            let got = empty(&device, mix.results.len());
            let streams = halves(&device, &mix.streams);
            let buffers = [
                streams,
                singles(&device, &mix.weights),
                halves(&device, &scale),
                got.clone(),
            ];
            kernel.run(&device, &buffers);
            // The kernel may round the mix to 16 bits or not.
            let errors: Vec<f64> = mix
                .results
                .iter()
                .zip(&mix.tolerances)
                .map(|(x, t)| t + tolerance::stored(F16, *x))
                .collect();
            let wanted = normalized(&sizes, &mix.results, &scale, &errors);
            judge(&format!("{sizes:?} {kind:?}"), &read_halves(&got), wanted);
        }
    }
}

struct Attention {
    results: Vec<f32>,
    state: Vec<f32>,
}

fn attention(device: &Device, layer: &Layer, mixed: &[f32], rest: &Rest) -> Attention {
    let kernel = ready(device, &layer.attention_alone());
    let results = vec![f32::NAN; (layer.tokens * layer.heads * VALUES) as usize];
    let buffers = [
        halves(device, mixed),
        singles(device, &rest.keep),
        singles(device, &rest.strength),
        singles(device, &rest.state),
        halves(device, &results),
    ];
    let launch = Launch {
        kernel: &kernel.kernel,
        buffers: &buffers,
        constants: &[],
        groups: kernel.groups,
    };
    device.plan(&[launch]).unwrap().run().unwrap();
    Attention {
        results: read_halves(&buffers[4]),
        state: buffers[3].read(),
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
    for (count, key, corrections) in [
        (1, 128, 3),
        (16, 128, 3),
        (61, 128, 1),
        (256, 64, 2),
        (1021, 16, 1),
    ] {
        let layer = Layer {
            tokens: count,
            terms: 16,
            heads: 3,
            key,
            corrections,
        };
        for kind in NUMBERS {
            let mixed = mixed(&layer, &mut random, kind);
            let rest = rest(&layer, &mut random);
            let got = attention(&device, &layer, &mixed, &rest);
            for row in (0..(layer.heads * VALUES) as usize).step_by(7) {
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
                let results: Vec<f32> = got
                    .results
                    .iter()
                    .skip(row)
                    .step_by((layer.heads * VALUES) as usize)
                    .copied()
                    .collect();
                judge(
                    &format!("{layer:?} {kind:?} row {row}"),
                    &results,
                    expected(wanted, tolerances),
                );
            }
        }
    }
}

/// Joined, the two kernels do the same calculation, so nothing may change.
#[test]
fn joining_changes_no_bit() {
    let device = Device::open().unwrap();
    let mut random = Random(4);
    for tile in TILES {
        // A group has too little memory of its own for the tiles of 64 tokens.
        if matches!(tile, Tile::Matrix { rows: 4 | 8, .. }) {
            continue;
        }
        let layer = layer(64, 256, 3);
        let input = random.halves((layer.tokens * layer.terms) as usize, 0.5);
        let weights = random.halves((layer.results() * layer.terms) as usize, 0.02);
        let rest = rest(&layer, &mut random);
        let mixed = product(
            &device,
            &layer,
            &ready(&device, &layer.product_alone(tile)),
            &input,
            &weights,
        );
        let apart = attention(&device, &layer, &mixed, &rest);

        let kernel = ready(&device, &layer.joined(tile));
        let buffers = [
            halves(&device, &input),
            halves(&device, &packed(&layer, &weights)),
            singles(&device, &rest.keep),
            singles(&device, &rest.strength),
            singles(&device, &rest.state),
            halves(&device, &vec![f32::NAN; apart.results.len()]),
        ];
        let launch = Launch {
            kernel: &kernel.kernel,
            buffers: &buffers,
            constants: &[],
            groups: kernel.groups,
        };
        device.plan(&[launch]).unwrap().run().unwrap();
        assert!(apart.results.iter().all(|x| x.is_finite()));
        assert_eq!(read_halves(&buffers[5]), apart.results, "{tile:?}");
        assert_eq!(buffers[4].read::<f32>(), apart.state, "{tile:?}");
    }
}

/// The clock of the card has given no time at all to kernels that ran for a millisecond.
#[test]
fn the_card_and_the_processor_agree_on_time() {
    let device = Device::open().unwrap();
    let mut random = Random(5);
    let layer = layer(256, 16, 24);
    let (mixed, rest) = (
        mixed(&layer, &mut random, Numbers::Ordinary),
        rest(&layer, &mut random),
    );
    let kernel = ready(&device, &layer.attention_alone());
    let buffers = [
        halves(&device, &mixed),
        singles(&device, &rest.keep),
        singles(&device, &rest.strength),
        singles(&device, &rest.state),
        halves(
            &device,
            &vec![0.0; (layer.tokens * layer.heads * VALUES) as usize],
        ),
    ];
    let launch = Launch {
        kernel: &kernel.kernel,
        buffers: &buffers,
        constants: &[],
        groups: kernel.groups,
    };
    // Ten launches in a row, so that sending them takes little of the time.
    let launches: Vec<_> = (0..10).map(|_| Launch { ..launch }).collect();
    let plan = device.plan(&launches).unwrap();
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
