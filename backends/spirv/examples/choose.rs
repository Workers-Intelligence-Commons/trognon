//! Prepares a few programs twice: the second time, Trognon remembers. Keeps nothing on the machine afterwards.
//!
//!     cargo run --release -p trognon-vulkan --example choose

#[path = "../tests/common/mod.rs"]
mod common;
use common::{Layer, Streams, program};
use std::{collections::BTreeMap, time::Instant};
use trognon_gen::program::Program;
use trognon_vulkan::{Device, workshop::Workshop};

/// Each layer works on what the one before gives.
fn layers(count: usize) -> Program {
    let mut text = String::from(
        "give x half 3072 x 256\ngive weights single 1 x 256\ngive scale half 3072 x 1\n",
    );
    for layer in 0..count {
        let want = if layer + 1 == count { "want " } else { "" };
        text += &format!("{want}x_{layer} = rms_norm(mix(x, weights), scale, floor = 0.000001)\n")
            .replace(
                "mix(x,",
                &if layer == 0 {
                    "mix(x,".into()
                } else {
                    format!("mix(x_{},", layer - 1)
                },
            );
    }
    program(&text)
}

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
        ("30 layers of mix and norm, 256 tokens", layers(30)),
    ];
    for _ in 0..2 {
        // Opened again, as another program would.
        let workshop = Workshop::open(Device::open().unwrap(), &folder).unwrap();
        for (name, program) in &calculations {
            let start = Instant::now();
            let ready = workshop.prepare(program).unwrap();
            let took = start.elapsed();
            let all = ready.parts.len();
            println!(
                "{name}: {all} parts, {} measured, in {took:.1?}",
                ready.measured
            );
            let (kernels, surprise) = (ready.chosen.len(), ready.is_surprising());
            println!(
                "    {kernels} kernels, {:.1?} expected, {:.1?} together{}",
                ready.expected,
                ready.whole,
                if surprise { ", a surprise" } else { "" }
            );
            let mut best = BTreeMap::new();
            for (part, time) in ready.parts.iter().zip(&ready.times) {
                if let Some(time) = time.filter(|_| ready.measured > 0) {
                    let kept = best.entry(&part.operations).or_insert(time);
                    *kept = time.min(*kept);
                }
            }
            for (operations, time) in best.into_iter().take(7) {
                println!("    best for operations {operations:?}: {time:.1?}");
            }
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
