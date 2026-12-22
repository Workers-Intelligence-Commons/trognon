//! Measures a chain of small operations, apart, joined and written by hand:
//! three streams are mixed, then normalized, as before each layer of Mistral 5 Nano.
//!
//!     cargo run --release -p trognon-vulkan --example small

#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use std::rc::Rc;
use trognon_gen::compositions::Streams;
use trognon_vulkan::{Buffer, Device, Kernel, Launch, compose};

const WIDTH: usize = 3072;
/// The chain runs this many times in each measurement, to measure more than the launch.
const REPEATS: usize = 20;
const RUNS: usize = 41;

const BY_HAND: &str = "#version 450
#extension GL_EXT_shader_explicit_arithmetic_types_float16 : require
#extension GL_EXT_shader_16bit_storage : require
#extension GL_EXT_control_flow_attributes : require
#extension GL_KHR_shader_subgroup_arithmetic : require
layout(local_size_x = 64) in;
layout(set = 0, binding = 0) restrict readonly buffer A { f16vec4 streams[]; };
layout(set = 0, binding = 1) restrict readonly buffer B { float weights[]; };
layout(set = 0, binding = 2) restrict readonly buffer C { f16vec4 scale[]; };
layout(set = 0, binding = 3) restrict writeonly buffer D { f16vec4 result[]; };
void main() {
    uint row = gl_WorkGroupID.x, me = gl_LocalInvocationIndex;
    vec3 w = vec3(weights[3 * row], weights[3 * row + 1], weights[3 * row + 2]);
    f16vec4 x[12];
    float sum = 0.0;
    [[unroll]] for (uint i = 0; i < 12; i++) {
        uint at = row * 2304 + i * 64 + me;
        vec4 m = w.x * vec4(streams[at]) + w.y * vec4(streams[at + 768]) + w.z * vec4(streams[at + 1536]);
        x[i] = f16vec4(m);
        sum += dot(vec4(x[i]), vec4(x[i]));
    }
    float by = inversesqrt(subgroupAdd(sum) / 3072.0 + 1e-6);
    [[unroll]] for (uint i = 0; i < 12; i++)
        result[row * 768 + i * 64 + me] = f16vec4(vec4(x[i]) * by * vec4(scale[i * 64 + me]));
}
";

fn main() {
    let device = Device::open().unwrap();
    println!("{}", device.name());
    let mut random = Random(1);
    for tokens in [1usize, 16, 256] {
        let streams = random.halves(tokens * 3 * WIDTH, 1.0);
        let weights: Vec<f32> = (0..tokens * 3).map(|_| random.share()).collect();
        let scale = random.halves(WIDTH, 1.0);
        let [a, c] = [&streams, &scale].map(|x| halves(&device, x));
        let b = singles(&device, &weights);
        let empty = || halves(&device, &vec![f32::NAN; tokens * WIDTH]);
        let mixed = empty();

        let sizes = Streams {
            rows: tokens as u32,
            width: WIDTH as u32,
            streams: 3,
        };
        let mix = ready(&device, &sizes.mix_alone());
        let norm = ready(&device, &sizes.norm_alone());
        let joined = ready(&device, &sizes.joined());
        let by_hand = Rc::new(
            device
                .kernel(
                    &compose::words(&compose::compile(BY_HAND).unwrap()),
                    4,
                    0,
                    compose::THREADS,
                )
                .unwrap(),
        );

        let results = [empty(), empty(), empty()];
        let row = [tokens as u32, 1, 1];
        let chains: [(&str, Vec<(&Rc<Kernel>, Vec<Rc<Buffer>>, [u32; 3])>); 3] = [
            (
                "apart",
                vec![
                    (
                        &mix.kernel,
                        vec![a.clone(), b.clone(), mixed.clone()],
                        mix.groups,
                    ),
                    (
                        &norm.kernel,
                        vec![mixed.clone(), c.clone(), results[0].clone()],
                        norm.groups,
                    ),
                ],
            ),
            (
                "joined",
                vec![(
                    &joined.kernel,
                    vec![a.clone(), b.clone(), c.clone(), results[1].clone()],
                    row,
                )],
            ),
            (
                "by hand",
                vec![(
                    &by_hand,
                    vec![a.clone(), b.clone(), c.clone(), results[2].clone()],
                    row,
                )],
            ),
        ];
        let plans = chains.each_ref().map(|(_, chain)| {
            let launches: Vec<Launch> = (0..REPEATS)
                .flat_map(|_| {
                    chain.iter().map(|(kernel, buffers, groups)| Launch {
                        kernel,
                        buffers,
                        constants: &[],
                        groups: *groups,
                    })
                })
                .collect();
            device.plan(&launches).unwrap()
        });
        let mut times = [vec![], vec![], vec![]];
        for _ in 0..RUNS {
            for (times, plan) in times.iter_mut().zip(&plans) {
                times.push(plan.run().unwrap().as_secs_f64() * 1e6 / REPEATS as f64);
            }
        }
        println!("{tokens} tokens");
        for (times, (name, _)) in times.iter_mut().zip(&chains) {
            times.sort_by(f64::total_cmp);
            println!(
                "  {name:8} {:8.2} µs  ({:.2} to {:.2})",
                times[RUNS / 2],
                times[RUNS / 10],
                times[RUNS * 9 / 10]
            );
        }
    }
}
