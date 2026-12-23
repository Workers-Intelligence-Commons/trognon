//! Measures a chain of small operations, apart, joined and written by hand:
//! three streams are mixed, then normalized, as before each layer of Mistral 5 Nano.
//!
//!     cargo run --release -p trognon-vulkan --example small

#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use std::rc::Rc;
use trognon_vulkan::{Device, Launch, Plan, glsl};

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
        let given: [(&str, &[f32]); 3] = [
            ("streams", &streams),
            ("weights", &weights),
            ("scale", &scale),
        ];

        let sizes = Streams {
            rows: tokens as u32,
            width: WIDTH as u32,
            streams: 3,
        };
        let program = sizes.both();
        let mut plans: Vec<(String, Plan)> = ways_with(&program, device.features())
            .iter()
            .map(|way| {
                let kernel = ready(&device, &program, way);
                (
                    format!("{} kernels", way.len()),
                    kernel.plan(&device, &given, REPEATS),
                )
            })
            .collect();

        let code = glsl::words(&glsl::compile(BY_HAND).unwrap());
        let kernel = Rc::new(device.pipeline(&code, 4, 0).unwrap());
        let result = halves(&device, &vec![f32::NAN; tokens * WIDTH]);
        let buffers = [
            halves(&device, &streams),
            singles(&device, &weights),
            halves(&device, &scale),
            result,
        ];
        let launch = Launch {
            pipeline: &kernel,
            buffers: &buffers,
            constants: &[],
            groups: [tokens as u32, 1, 1],
        };
        plans.push((
            "by hand".to_string(),
            device.plan(&[launch; REPEATS]).unwrap(),
        ));

        let mut times = vec![vec![]; plans.len()];
        for _ in 0..RUNS {
            for (times, (_, plan)) in times.iter_mut().zip(&plans) {
                times.push(plan.run().unwrap().as_secs_f64() * 1e6 / REPEATS as f64);
            }
        }
        println!("{tokens} tokens");
        for (times, (name, _)) in times.iter_mut().zip(&plans) {
            times.sort_by(f64::total_cmp);
            let [low, middle, high] = [RUNS / 10, RUNS / 2, RUNS * 9 / 10].map(|i| times[i]);
            println!("  {name:9} {middle:8.2} µs  ({low:.2} to {high:.2})");
        }
    }
}
