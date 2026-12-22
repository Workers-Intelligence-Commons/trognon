//! Measures a matrix product followed by linear attention, apart and joined,
//! with the sizes of a layer of Mistral 5 Nano.
//!
//!     cargo run --release -p trognon-vulkan --example joined

#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use trognon_gen::compositions::{Layer, Tile, VALUES};
use trognon_vulkan::{Device, Launch, Plan};

const RUNS: usize = 15;

fn main() {
    let device = Device::open().unwrap();
    println!("{}", device.name());
    let mut random = Random(1);
    let tokens = 256;
    let layer = Layer {
        tokens,
        terms: 3072,
        heads: 24,
        key: 128,
        corrections: 3,
    };
    let halves_of = |n: u32| vec![0.01; n as usize];
    let input = halves(&device, &halves_of(tokens * layer.terms));
    let weights = halves(&device, &halves_of(layer.results() * layer.terms));
    let mixed = halves(&device, &halves_of(tokens * layer.results()));
    let rest = rest(&layer, &mut random);
    let keep = singles(&device, &rest.keep);
    let strength = singles(&device, &rest.strength);
    let state = singles(&device, &rest.state);
    let result = halves(&device, &halves_of(tokens * layer.heads * VALUES));

    let product_buffers = [input.clone(), weights.clone(), mixed.clone()];
    let attention_buffers = [&mixed, &keep, &strength, &state, &result].map(Clone::clone);
    let joined_buffers = [&input, &weights, &keep, &strength, &state, &result].map(Clone::clone);

    let tiles = [
        (1, 4),
        (2, 2),
        (2, 4),
        (4, 2),
        (4, 4),
        (8, 1),
        (8, 2),
        (8, 4),
        (16, 1),
        (16, 2),
    ]
    .map(|(rows, columns)| Tile::Matrix { rows, columns })
    .into_iter()
    .chain([Tile::Plain { rows: 32 }]);

    let attention = ready(&device, &layer.attention_alone());
    let attention = Launch {
        kernel: &attention.kernel,
        buffers: &attention_buffers,
        constants: &[],
        groups: attention.groups,
    };
    let mut plans: Vec<(String, Plan)> =
        vec![("attention".into(), device.plan(&[attention]).unwrap())];

    // What the way through memory costs at most: the same kernels, when the product
    // always writes over the same small place, which stays in the cache, and when attention always reads the same token.
    let tile = Tile::Matrix {
        rows: 4,
        columns: 4,
    };
    let kept = layer
        .product_alone(tile)
        .replace("= mixed[row, column]", "= mixed[row % 64, column % 64]");
    assert!(kept.contains("% 64]"));
    let kept = ready(&device, &kept);
    let kept = Launch {
        kernel: &kept.kernel,
        buffers: &product_buffers,
        constants: &[],
        groups: kept.groups,
    };
    plans.push((
        "product 4 4, always the same place".into(),
        device.plan(&[kept]).unwrap(),
    ));
    let same = ready(
        &device,
        &layer
            .attention_alone()
            .replace("mixed[token,", "mixed[token % 1,"),
    );
    let same = Launch {
        kernel: &same.kernel,
        buffers: &attention_buffers,
        constants: &[],
        groups: same.groups,
    };
    plans.push((
        "attention, always the same token".into(),
        device.plan(&[same]).unwrap(),
    ));
    for tile in tiles {
        let product = ready(&device, &layer.product_alone(tile));
        let product = Launch {
            kernel: &product.kernel,
            buffers: &product_buffers,
            constants: &[],
            groups: product.groups,
        };
        plans.push((
            format!("product   {tile:?}"),
            device.plan(&[product]).unwrap(),
        ));
        // A group keeps at most 64 KB for itself, which is 32 tokens of a head.
        if matches!(tile, Tile::Matrix { rows: 1 | 2, .. } | Tile::Plain { .. }) {
            let joined = ready(&device, &layer.joined(tile));
            let joined = Launch {
                kernel: &joined.kernel,
                buffers: &joined_buffers,
                constants: &[],
                groups: joined.groups,
            };
            plans.push((
                format!("joined    {tile:?}"),
                device.plan(&[joined]).unwrap(),
            ));
        }
    }
    let mut times = vec![vec![]; plans.len()];
    for _ in 0..RUNS {
        // One after the other, so that what disturbs the machine disturbs them all.
        for (times, (_, plan)) in times.iter_mut().zip(&plans) {
            times.push(plan.run().unwrap().as_secs_f64() * 1e3);
        }
    }
    for (times, (name, _)) in times.iter_mut().zip(&plans) {
        times.sort_by(f64::total_cmp);
        println!(
            "{name:45} {:7.2} ms  ({:.2} to {:.2})",
            times[RUNS / 2],
            times[RUNS / 10],
            times[RUNS * 9 / 10]
        );
    }
}
