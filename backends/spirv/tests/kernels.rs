//! Every kernel, alone and joined, against the reference of its operation.
//! These tests need a graphics card, and fail where there is none.

mod common;
use common::*;
use trognon_gen::compositions::{Layer, Tile, VALUES};
use trognon_spec::{
    dot::dot_reference,
    linear_attention::{Correction, Token, linear_attention_reference},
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

fn wide(x: &[f32]) -> Vec<f64> {
    x.iter().map(|x| *x as f64).collect()
}

fn product(device: &Device, layer: &Layer, tile: Tile, input: &[f32], weights: &[f32]) -> Vec<f32> {
    let kernel = ready(device, &layer.product_alone(tile));
    let mixed = vec![f32::NAN; (layer.tokens * layer.results()) as usize];
    let buffers = [
        halves(device, input),
        halves(device, &packed(layer, weights)),
        halves(device, &mixed),
    ];
    let launch = Launch {
        kernel: &kernel.kernel,
        buffers: &buffers,
        constants: &[],
        groups: kernel.groups,
    };
    device.plan(&[launch]).unwrap().run().unwrap();
    read_halves(&buffers[2])
}

fn check_product(layer: &Layer, tile: Tile, input: &[f32], weights: &[f32], results: &[f32]) {
    let terms = layer.terms as usize;
    for (t, left) in input.chunks(terms).enumerate() {
        for (c, right) in weights.chunks(terms).enumerate() {
            let (a, b) = (wide(left), wide(right));
            let result = results[t * layer.results() as usize + c] as f64;
            let wanted = dot_reference(&a, &b);
            let accepted = tolerance::dot(F32, &a, &b) + tolerance::stored(F16, wanted);
            assert!(
                (result - wanted).abs() <= accepted,
                "{layer:?} {tile:?} token {t} column {c}: {result} for {wanted}"
            );
        }
    }
}

#[test]
fn matrix_product_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(1);
    for tile in TILES {
        for (tokens, terms, scale) in [
            (16, 16, 1.0),
            (64, 48, 1.0),
            (128, 208, 1e-3),
            (64, 1024, 8.0),
        ] {
            let layer = layer(tokens, terms, 1);
            if !layer.fits(tile) {
                continue;
            }
            let input = random.halves((tokens * terms) as usize, scale);
            let weights = random.halves((layer.results() * terms) as usize, 1.0);
            let results = product(&device, &layer, tile, &input, &weights);
            check_product(&layer, tile, &input, &weights, &results);
        }
    }
}

/// Some matrix instructions round even whole numbers, within the accepted error (ADR 0033).
#[test]
fn matrix_product_of_whole_numbers_follows_its_reference() {
    let device = Device::open().unwrap();
    let mut random = Random(2);
    for tile in TILES {
        let layer = layer(128, 112, 1);
        let input = random.whole((layer.tokens * layer.terms) as usize, 4);
        let weights = random.whole((layer.results() * layer.terms) as usize, 4);
        check_product(
            &layer,
            tile,
            &input,
            &weights,
            &product(&device, &layer, tile, &input, &weights),
        );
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
fn mixed(layer: &Layer, random: &mut Random) -> Vec<f32> {
    let mut mixed = random.halves((layer.tokens * layer.results()) as usize, 1.0);
    let normal = (layer.key * (1 + layer.corrections)) as usize;
    for head in mixed.chunks_mut(layer.per_head() as usize) {
        for key in head[..normal].chunks_mut(layer.key as usize) {
            let length = key.iter().map(|x| x * x).sum::<f32>().sqrt();
            key.iter_mut().for_each(|x| {
                *x = trognon_vulkan::half::to(trognon_vulkan::half::from(*x / length))
            });
        }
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
        let (mixed, rest) = (mixed(&layer, &mut random), rest(&layer, &mut random));
        let got = attention(&device, &layer, &mixed, &rest);
        for head in 0..layer.heads as usize {
            for value in (0..VALUES as usize).step_by(7) {
                let row = head * VALUES as usize + value;
                let state = wide(&rest.state[row * key as usize..][..key as usize]);
                let tokens = tokens(&layer, &mixed, &rest, head, value);
                let accepted = tolerance::linear_attention(F32, &state, &tokens);
                let (wanted, _) = linear_attention_reference(state, &tokens);
                for (t, wanted) in wanted.iter().enumerate() {
                    let result = got.results[t * (layer.heads * VALUES) as usize + row] as f64;
                    let accepted = accepted[t] + tolerance::stored(F16, *wanted);
                    assert!(
                        (result - wanted).abs() <= accepted,
                        "{layer:?} token {t} row {row}: {result} for {wanted}"
                    );
                }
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
        let mixed = product(&device, &layer, tile, &input, &weights);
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
    let (mixed, rest) = (mixed(&layer, &mut random), rest(&layer, &mut random));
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
