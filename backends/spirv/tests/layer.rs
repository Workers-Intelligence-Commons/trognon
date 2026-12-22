//! A whole layer of a recent model, written as one program: the one of Mistral 5 Nano with
//! linear attention, then its dense block. It is compared with the references of its operations,
//! one after the other in 64 bits.

mod common;
use common::*;
use std::collections::BTreeMap;
use trognon_gen::{program::Program, schedule::Kind};
use trognon_spec::{
    dot::dot_reference,
    formula::formula_reference,
    linear_attention::{Correction, Token, linear_attention_reference},
    rms_norm::rms_norm_reference,
};
use trognon_vulkan::{Device, half, known::Known, runner::Runner, workshop::Workshop};

struct Sizes {
    tokens: usize,
    width: usize,
    heads: usize,
    key: usize,
    hidden: usize,
}

const CORRECTIONS: usize = 3;
const VALUE: usize = 64;

impl Sizes {
    fn text(&self) -> String {
        let Sizes {
            tokens,
            width,
            heads,
            key,
            hidden,
        } = *self;
        let (queries, keys) = (heads * key, heads * key * CORRECTIONS);
        let (values, out) = (heads * VALUE * CORRECTIONS, heads * VALUE);
        let strengths = heads * CORRECTIONS;
        let mut text = String::from("trognon program 1\n");
        let mut give = |name: &str, kind: &str, row: usize, rows: usize| {
            text += &format!("give {name} {kind} {row} x {rows}\n");
        };
        for stream in 1..=3 {
            give(&format!("stream_{stream}"), "half", width, tokens);
            for number in [
                "read",
                "kept",
                "written",
                "read_dense",
                "kept_dense",
                "written_dense",
            ] {
                give(&format!("{number}_{stream}"), "single", 1, 1);
            }
        }
        for (name, terms, columns) in [
            ("to_queries", width, queries),
            ("to_keys", width, keys),
            ("to_values", width, values),
            ("to_gate", width, out),
            ("to_rates", width, heads + strengths),
            ("to_width", out, width),
            ("to_hidden", width, hidden),
            ("from_hidden", hidden, width),
        ] {
            give(name, "half", 16, columns / 16 * terms);
        }
        for (name, columns) in [("queries", queries), ("keys", keys), ("values", values)] {
            give(&format!("taps_{name}"), "half", columns, 4);
            give(&format!("before_{name}"), "half", columns, 3);
        }
        for (name, columns) in [
            ("scale", width),
            ("scale_queries", queries),
            ("scale_keys", keys),
            ("scale_heads", out),
            ("scale_dense", width),
        ] {
            give(name, "half", columns, 1);
        }
        give("rate", "single", heads, 1);
        give("bias", "single", heads, 1);
        give("state", "single", key, heads * VALUE);
        let mut line = |line: String| text += &(line + "\n");
        let read = |of: &str, by: &str| {
            let read = |s: usize| format!("{by}_{s} * {of}_{s}");
            format!("{} + {} + {}", read(1), read(2), read(3))
        };
        line(format!(
            "normed = rms_norm({}, scale, floor = 0.00001)",
            read("stream", "read")
        ));
        for name in ["queries", "keys", "values"] {
            line(format!(
                "near_{name}, before_{name} = short_convolution(matrix_product(normed, to_{name}), taps_{name}, before_{name})"
            ));
        }
        for name in ["queries", "keys"] {
            // The same as a division by the length of each vector.
            line(format!(
                "{name} = rms_norm(near_{name} / (1 + exp(-near_{name})), scale_{name}, groups = {}, floor = 0.00000001)",
                if name == "keys" {
                    heads * CORRECTIONS
                } else {
                    heads
                }
            ));
        }
        line("values = near_values / (1 + exp(-near_values))".into());
        line("rates = matrix_product(normed, to_rates)".into());
        line(format!("fading = rates[0 to {heads}] + bias"));
        line("keep = single(exp(-exp(rate) * (max(fading, 0) + log(1 + exp(-max(fading, -fading))))))".into());
        line(format!(
            "strength = single(1 / (1 + exp(-rates[{heads} to {}])))",
            heads + strengths
        ));
        line(
            "attended, state = linear_attention(queries, keys, values, keep, strength, state)"
                .into(),
        );
        line("gate = matrix_product(normed, to_gate)".into());
        line(format!(
            "opened = rms_norm(attended * (gate / (1 + exp(-gate))), scale_heads, groups = {heads}, floor = 0.00001)"
        ));
        line("update = matrix_product(opened, to_width)".into());
        for s in 1..=3 {
            line(format!(
                "middle_{s} = kept_{s} * stream_{s} + written_{s} * update"
            ));
        }
        line(format!(
            "wide = matrix_product(rms_norm({}, scale_dense, floor = 0.00001), to_hidden)",
            read("middle", "read_dense")
        ));
        line("bent = max(0, 16 * tanh(wide / 16))".into());
        line("update_dense = matrix_product(bent * bent, from_hidden)".into());
        for s in 1..=3 {
            line(format!(
                "want stream_{s} = kept_dense_{s} * middle_{s} + written_dense_{s} * update_dense"
            ));
        }
        text
    }

    /// Numbers of the sizes that a trained model has.
    fn numbers(&self, program: &Program, random: &mut Random) -> Vec<Vec<f32>> {
        let of = |name: &str| {
            let value = &program.values[program.named(name).unwrap()];
            (value.row as usize, (value.row * value.rows) as usize)
        };
        let mut numbers = |id: &usize| {
            let name = &program.values[*id].name[..];
            let (row, count) = of(name);
            let terms = match name {
                "to_width" => self.heads * VALUE,
                "from_hidden" => self.hidden,
                _ => self.width,
            };
            match name {
                "scale_queries" => vec![1.0 / self.key as f32; count],
                "scale_keys" => vec![(self.key as f32).sqrt().recip(); count],
                _ if name.starts_with("scale") => {
                    random.halves(count, 0.2).iter().map(|x| x + 1.0).collect()
                }
                _ if name.starts_with("read") || name.starts_with("kept") => vec![0.9; count],
                _ if name.starts_with("written") => vec![0.5; count],
                "state" => vec![0.0; count],
                _ if name.starts_with("to_") || name == "from_hidden" => {
                    random.halves(count, (3.0 / terms as f32).sqrt())
                }
                _ if name.starts_with("taps") => (0..count)
                    .map(|i| if i / row == 3 { 1.0 } else { 0.25 })
                    .collect(),
                _ => random.halves(count, 1.0),
            }
        };
        program
            .given
            .iter()
            .map(&mut numbers)
            .collect::<Vec<Vec<f32>>>()
            .into_iter()
            .map(|v| v.iter().map(|x| half::to(half::from(*x))).collect())
            .collect()
    }
}

/// The program by the references. `stored` is what becomes of a number between two operations.
fn reference(
    program: &Program,
    given: &[Vec<f32>],
    stored: impl Fn(Kind, f64) -> f64,
) -> Vec<Vec<f64>> {
    let mut all: Vec<Vec<f64>> = vec![vec![]; program.values.len()];
    for (id, numbers) in program.given.iter().zip(given) {
        all[*id] = wide(numbers);
    }
    for applied in &program.operations {
        let value = |port: usize| &all[applied.values[port]];
        let row = |port: usize| program.values[applied.values[port]].row as usize;
        let rows = |port: usize| -> Vec<Vec<f64>> {
            value(port).chunks(row(port)).map(<[f64]>::to_vec).collect()
        };
        let size = |name: &str| -> usize { applied.sizes[name].parse().unwrap() };
        let made: Vec<Vec<f64>> = match &applied.operation.name[..] {
            "formula" => {
                let (formula, firsts) = applied.operation.formula.as_ref().unwrap();
                let formula = formula.with(&|n| n.parse::<f64>().unwrap());
                let result = &program.values[*applied.values.last().unwrap()];
                let numbers = (0..result.row * result.rows).map(|i| {
                    let (at_row, column) = ((i / result.row) as usize, i % result.row);
                    let numbers = (0..firsts.len()).map(|p| {
                        let id = applied.values[p];
                        let one = |size: u32, at: usize| if size == 1 { 0 } else { at };
                        let width = applied.operation.ports[p].row.size(&applied.sizes).unwrap();
                        let column = firsts[p] as usize + one(width, column as usize);
                        all[id][one(program.values[id].rows, at_row) * row(p) + column]
                    });
                    formula_reference(&formula, &numbers.collect()).unwrap()
                });
                vec![numbers.collect()]
            }
            "matrix_product" => {
                let terms = row(0);
                let packed = value(1);
                let columns: Vec<Vec<f64>> = (0..size("columns"))
                    .map(|c| {
                        (0..terms)
                            .map(|t| packed[(c / 16 * terms + t) * 16 + c % 16])
                            .collect()
                    })
                    .collect();
                vec![
                    rows(0)
                        .iter()
                        .flat_map(|a| {
                            columns
                                .iter()
                                .map(|b| dot_reference(a, b))
                                .collect::<Vec<_>>()
                        })
                        .collect(),
                ]
            }
            "rms_norm" => {
                let (group, floor) = (size("group"), applied.sizes["floor"].parse().unwrap());
                let scale: Vec<Vec<f64>> = value(1).chunks(group).map(<[f64]>::to_vec).collect();
                let groups = value(0).chunks(group).enumerate();
                vec![
                    groups
                        .flat_map(|(i, x)| {
                            rms_norm_reference(&x.to_vec(), &scale[i % scale.len()], floor)
                        })
                        .collect(),
                ]
            }
            "short_convolution" => {
                let (input, weights, before) = (rows(0), rows(1), rows(2));
                let all = [&before[..], &input[..]].concat();
                let column = |rows: &[Vec<f64>], c: usize| -> Vec<f64> {
                    rows.iter().map(|r| r[c]).collect()
                };
                let result = (0..input.len()).flat_map(|r| {
                    let near = &all[r..][..weights.len()];
                    (0..row(0))
                        .map(|c| dot_reference(&column(&weights, c), &column(near, c)))
                        .collect::<Vec<_>>()
                });
                vec![all[input.len()..].concat(), result.collect()]
            }
            "linear_attention" => {
                let (queries, keys, values, keep, strength) =
                    (rows(0), rows(1), rows(2), rows(3), rows(4));
                let (key, corrections) = (row(5), size("corrections"));
                let mut results = vec![vec![0.0; size("states")]; queries.len()];
                let mut states = vec![];
                for (s, state) in rows(5).into_iter().enumerate() {
                    let (head, value) = (s / VALUE, s % VALUE);
                    let tokens = (0..queries.len()).map(|t| Token {
                        query: queries[t][head * key..][..key].to_vec(),
                        keep: keep[t][head],
                        corrections: (head * corrections..(head + 1) * corrections)
                            .map(|c| Correction {
                                key: keys[t][c * key..][..key].to_vec(),
                                value: values[t][c * VALUE + value],
                                strength: strength[t][c],
                            })
                            .collect(),
                    });
                    let (result, state) = linear_attention_reference(state, &tokens.collect());
                    results
                        .iter_mut()
                        .zip(result)
                        .for_each(|(row, r)| row[s] = r);
                    states.extend(state);
                }
                vec![states, results.concat()]
            }
            other => panic!("no reference for {other}"),
        };
        for (id, made) in applied.writes().into_iter().zip(made) {
            let kind = program.values[id].kind;
            all[id] = made.into_iter().map(|x| stored(kind, x)).collect();
        }
    }
    all
}

/// How far two results are, as a share of the size of the first.
fn distance(right: &[f64], other: &[f64]) -> f64 {
    assert_eq!(right.len(), other.len());
    let length = |x: &mut dyn Iterator<Item = f64>| x.map(|x| x * x).sum::<f64>().sqrt();
    let far = length(&mut right.iter().zip(other).map(|(a, b)| a - b));
    far / length(&mut right.iter().copied())
}

fn bytes(kind: Kind, numbers: &[f32]) -> Vec<u8> {
    match kind {
        Kind::Single => numbers.iter().flat_map(|x| x.to_le_bytes()).collect(),
        _ => numbers
            .iter()
            .flat_map(|x| half::from(*x).to_le_bytes())
            .collect(),
    }
}

fn numbers(kind: Kind, bytes: &[u8]) -> Vec<f64> {
    match kind {
        Kind::Single => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b) as f64)
            .collect(),
        _ => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| half::to(u16::from_le_bytes(*b)) as f64)
            .collect(),
    }
}

/// A calculation that stores each value between two operations in the format of the program is
/// right, and is off by some distance after a whole layer. Trognon must not do much worse.
fn follows_the_references(tokens: usize, features: &[&str]) {
    let folder = std::env::temp_dir().join(format!(
        "trognon-test-{}-layer-{tokens}-{}",
        std::process::id(),
        features.len()
    ));
    let mut random = Random(12);
    let sizes = Sizes {
        tokens,
        width: 512,
        heads: 4,
        key: 64,
        hidden: 1024,
    };
    let device = Device::open_with(features).unwrap();
    assert_eq!(device.features(), features);
    let workshop = Workshop::open(device, &folder).unwrap();
    let runner =
        Runner::new(workshop.into(), &sizes.text(), None).unwrap_or_else(|e| panic!("{e:?}"));
    let program = &Known::own().read(&sizes.text()).unwrap();
    let given = sizes.numbers(program, &mut random);
    let kind = |id: &usize| program.values[*id].kind;
    let exact = reference(program, &given, |_, x| x);
    let rounded = reference(program, &given, |kind, x| match kind {
        Kind::Single => x as f32 as f64,
        _ => half::to(half::from(x as f32)) as f64,
    });
    let memory: Vec<Vec<u8>> = program
        .given
        .iter()
        .zip(&given)
        .map(|(id, x)| bytes(kind(id), x))
        .collect();
    let pointers: Vec<Option<&[u8]>> = memory.iter().map(|m| Some(&m[..])).collect();
    runner.run(&pointers).unwrap();
    let mut told = BTreeMap::new();
    for (i, id) in program.results.iter().enumerate() {
        let value = &program.values[*id];
        let mut read = vec![0; (value.row * value.rows * value.kind.bytes()) as usize];
        runner.read(i, &mut read);
        let far = distance(&exact[*id], &numbers(value.kind, &read));
        let accepted = 2.0 * distance(&exact[*id], &rounded[*id]);
        assert!(
            far <= accepted,
            "{} {tokens} tokens: {far:e} for {accepted:e}",
            value.name
        );
        assert!(accepted < 0.01, "{}: {accepted}", value.name);
        told.insert(value.name.clone(), format!("{far:.1e} of {accepted:.1e}"));
    }
    eprintln!("{tokens} tokens with {features:?}: {told:?}");
    let _ = std::fs::remove_dir_all(folder);
}

const ALL: &[&str] = &["matrices", "clusters"];

#[test]
fn a_whole_layer_follows_the_references_for_one_token() {
    follows_the_references(1, ALL);
}

#[test]
fn a_whole_layer_follows_the_references_for_several_tokens() {
    follows_the_references(16, ALL);
}

/// Many cards have no instructions for matrices, and every operation has to run on them too.
#[test]
fn a_whole_layer_follows_the_references_without_matrix_instructions() {
    follows_the_references(16, &["clusters"]);
}

/// The time of the layer at its real size. It takes a minute, and says nothing of what is right.
#[test]
#[ignore = "a measurement"]
fn measure_the_layer() {
    let folder = std::env::var("FOLDER").unwrap_or("trognon-measure-layer".into());
    let folder = std::env::temp_dir().join(folder);
    let tokens = std::env::var("TOKENS").map_or(1, |t| t.parse().unwrap());
    let sizes = Sizes {
        tokens,
        width: 3072,
        heads: 24,
        key: 128,
        hidden: 12288,
    };
    let workshop = Workshop::open(Device::open().unwrap(), &folder).unwrap();
    let program = Known::own().read(&sizes.text()).unwrap();
    let start = std::time::Instant::now();
    let parts =
        trognon_vulkan::glsl::parts(&Known::own(), &program, workshop.device.features()).len();
    eprintln!(
        "{} operations, {parts} parts found in {:?}",
        program.operations.len(),
        start.elapsed()
    );
    let prepared = workshop.prepare(&program).unwrap();
    eprintln!(
        "{} measured in {:?}, {:?} expected, {:?} together",
        prepared.measured,
        start.elapsed(),
        prepared.expected,
        prepared.whole
    );
    for part in &prepared.chosen {
        let names: Vec<_> = prepared.parts[*part]
            .operations
            .iter()
            .map(|o| {
                let made = program.operations[*o].writes();
                format!(
                    "{} -> {}",
                    program.operations[*o].operation.name,
                    program.values[*made.last().unwrap()].name
                )
            })
            .collect();
        eprintln!(
            "{:>10.1?}  {}",
            prepared.times[*part].unwrap(),
            names.join(", ")
        );
    }
}
