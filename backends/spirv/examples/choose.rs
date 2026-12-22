//! Lets Trognon choose between the variants of two calculations, twice: the
//! second time it remembers. Keeps nothing on the machine afterwards.
//!
//!     cargo run --release -p trognon-vulkan --example choose

use std::time::Instant;
use trognon_gen::compositions::{Layer, Streams};
use trognon_vulkan::{Device, workshop::Workshop};

fn main() {
    let folder = std::env::temp_dir().join(format!("trognon-choose-{}", std::process::id()));
    let layer = |tokens| Layer {
        tokens,
        terms: 3072,
        heads: 24,
        key: 128,
        corrections: 3,
    };
    let streams = |rows| Streams {
        rows,
        width: 3072,
        streams: 3,
    };
    let calculations = [
        ("mix and norm, 1 token", streams(1).variants()),
        ("mix and norm, 256 tokens", streams(256).variants()),
        ("product and attention, 16 tokens", layer(16).variants()),
        ("product and attention, 256 tokens", layer(256).variants()),
    ];
    for _ in 0..2 {
        // Opened again, as another program would.
        let workshop = Workshop::open(Device::open().unwrap(), &folder).unwrap();
        for (name, variants) in &calculations {
            let start = Instant::now();
            let choice = workshop.choose(variants).unwrap();
            let took = start.elapsed();
            let kernels = variants[choice.best].len();
            println!(
                "{name}: {} variants, chosen in {took:.1?}, remembered {}",
                variants.len(),
                choice.remembered
            );
            println!(
                "    {kernels} kernels, {:.1?}",
                choice.times[choice.best].unwrap()
            );
            if !choice.remembered {
                for (kind, wanted) in [("joined", 1), ("apart", 2)] {
                    let of_kind = variants
                        .iter()
                        .zip(&choice.times)
                        .filter(|(v, _)| v.len() == wanted);
                    println!(
                        "    best {kind}: {:.1?}",
                        of_kind.filter_map(|(_, t)| *t).min()
                    );
                }
            }
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
