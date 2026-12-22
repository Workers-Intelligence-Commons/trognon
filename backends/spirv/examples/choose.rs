//! Lets Trognon choose between the variants of two calculations, twice: the
//! second time it remembers. Keeps nothing on the machine afterwards.
//!
//!     cargo run --release -p trognon-vulkan --example choose

#[path = "../tests/common/mod.rs"]
mod common;
use common::{Layer, Streams};
use std::time::Instant;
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
        ("mix and norm, 1 token", streams(1).both()),
        ("mix and norm, 256 tokens", streams(256).both()),
        ("mix, norm and gain, 256 tokens", streams(256).three()),
        ("product and attention, 16 tokens", layer(16).both()),
        ("product and attention, 256 tokens", layer(256).both()),
    ];
    for _ in 0..2 {
        // Opened again, as another program would.
        let workshop = Workshop::open(Device::open().unwrap(), &folder).unwrap();
        for (name, program) in &calculations {
            let start = Instant::now();
            let variants = workshop.variants(program);
            let choice = workshop.choose(&variants).unwrap();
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
                for kernels in 1..=program.operations.len() {
                    let of_kind = variants
                        .iter()
                        .zip(&choice.times)
                        .filter(|(v, _)| v.len() == kernels);
                    println!(
                        "    best with {kernels}: {:.1?}",
                        of_kind.filter_map(|(_, t)| *t).min()
                    );
                }
            }
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
