//! A whole layer of a recent model, written as one program: the one of Mistral 5 Nano with
//! linear attention, then its dense block, and its block of experts. They are compared with the references of its operations,
//! one after the other in 64 bits.

mod common;
use common::*;
use std::collections::BTreeMap;
use trognon_gen::{operation::PLACE, program::Program, schedule::Kind};
use trognon_spec::{
    choice::{choice_reference, sum_reference},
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

/// The block where each token chooses its experts, beside a dense block that serves for all.
struct Experts {
    tokens: usize,
    width: usize,
    small: usize,
    hidden: usize,
    experts: usize,
    count: usize,
}

impl Experts {
    fn text(&self) -> String {
        let Experts {
            tokens,
            width,
            small,
            hidden,
            experts,
            count,
        } = *self;
        let streams: String = (1..=3)
            .map(|s| {
                let numbers = ["read", "read_dense", "kept", "written"];
                let numbers = numbers.map(|n| format!("give {n}_{s} single 1 x 1\n"));
                format!(
                    "give stream_{s} half {width} x {tokens}\n{}",
                    numbers.concat()
                )
            })
            .collect();
        let read = |by: &str| {
            let read = |s: usize| format!("{by}_{s} * stream_{s}");
            format!("{} + {} + {}", read(1), read(2), read(3))
        };
        let matrices: String = [
            ("to_notes", width, experts),
            ("to_small", width, small),
            ("from_small", small, width),
            ("to_hidden", width, hidden),
            ("from_hidden", hidden, width),
            ("first", small, hidden * experts),
            ("second", hidden, small * experts),
        ]
        .map(|(name, terms, columns)| format!("give {name} half 16 x {}\n", terms * columns / 16))
        .concat();
        let wants: String = (1..=3)
            .map(|s| format!("want stream_{s} = kept_{s} * stream_{s} + written_{s} * update\n"))
            .collect();
        format!(
            "trognon program 1
{streams}{matrices}
give bias single {experts} x 1
give scale half {width} x 1
give scale_small half {small} x 1
give scale_dense half {width} x 1
normed = rms_norm({}, scale, floor = 0.00001)
notes = single(1 / (1 + exp(-matrix_product(normed, to_notes))))
chosen = choose(single(notes + bias), count = {count})
share = single(3.16 * notes[chosen] / sum(notes[chosen]))
inside = chosen_product(matrix_product(normed, to_small), first, chosen, columns = {hidden})
bent = max(0, 16 * tanh(inside / 16))
found = mix(chosen_product(bent * bent, second, chosen, columns = {small}), share)
from_experts = matrix_product(rms_norm(found, scale_small, floor = 0.00001), from_small)
wide = matrix_product(rms_norm({}, scale_dense, floor = 0.00001), to_hidden)
bent_dense = max(0, 16 * tanh(wide / 16))
update = from_experts + matrix_product(bent_dense * bent_dense, from_hidden)
{wants}",
            read("read"),
            read("read_dense"),
        )
    }

    fn numbers(&self, program: &Program, random: &mut Random) -> Vec<Vec<f32>> {
        let mut numbers = |id: &usize| {
            let value = &program.values[*id];
            let count = (value.row * value.rows) as usize;
            let mut matrix = |terms: usize| random.halves(count, (3.0 / terms as f32).sqrt());
            match &value.name[..] {
                "to_notes" | "to_small" | "to_hidden" => matrix(self.width),
                "from_small" | "first" => matrix(self.small),
                "from_hidden" | "second" => matrix(self.hidden),
                "bias" => random.halves(count, 0.1),
                name if name.starts_with("scale") => vec![1.0; count],
                name if name.starts_with("stream") => random.halves(count, 1.0),
                name if name.starts_with("written") => vec![0.5; count],
                _ => vec![0.899_902_34; count],
            }
        };
        program.given.iter().map(&mut numbers).collect()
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
            "formula" | "sum" => {
                let own = applied.operation.formula.as_ref().unwrap();
                let firsts = &own.firsts;
                let formula = own.formula.with(&|n| n.parse::<f64>().unwrap());
                let result = &program.values[*applied.values.last().unwrap()];
                let across = own.added.unwrap_or(result.row) as usize;
                let ports = &applied.operation.ports;
                let numbers = (0..across * result.rows as usize).map(|i| {
                    let at_row = i / across;
                    let read = |p: usize, column: Option<usize>| {
                        let id = applied.values[p];
                        let one = |size: u32, at: usize| if size == 1 { 0 } else { at };
                        let width = ports[p].row.size(&applied.sizes).unwrap();
                        let at = column.unwrap_or(firsts[p] as usize + one(width, i % across));
                        all[id][one(program.values[id].rows, at_row) * row(p) + at]
                    };
                    let numbers = (0..firsts.len()).map(|p| {
                        let place = format!("{}{PLACE}", ports[p].name);
                        let place = ports.iter().position(|port| port.name == place);
                        read(p, place.map(|p| read(p, None) as usize))
                    });
                    formula_reference(&formula, &numbers.collect()).unwrap()
                });
                let numbers: Vec<f64> = numbers.collect();
                vec![match own.added {
                    Some(_) => {
                        let rows = numbers.chunks(across);
                        rows.map(|row| sum_reference(&row.to_vec())).collect()
                    }
                    None => numbers,
                }]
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
            "choose" => {
                let places = rows(0).into_iter().flat_map(|x| {
                    let chosen = choice_reference(&x, size("count"));
                    let places = (0..x.len()).filter(move |p| chosen[*p]);
                    places.map(|p| p as f64).collect::<Vec<_>>()
                });
                vec![places.collect()]
            }
            "chosen_product" => {
                let (terms, columns) = (row(0), size("columns"));
                let result = (0..size("results")).flat_map(|r| {
                    let left = value(0)[r / size("serving") * terms..][..terms].to_vec();
                    let matrix = value(2)[r] as usize;
                    let packed = &value(1)[matrix * terms * columns..][..terms * columns];
                    (0..columns)
                        .map(|c| {
                            let column =
                                (0..terms).map(|t| packed[(c / 16 * terms + t) * 16 + c % 16]);
                            dot_reference(&left, &column.collect())
                        })
                        .collect::<Vec<_>>()
                });
                vec![result.collect()]
            }
            "mix" => {
                let count = row(1);
                let result = (0..rows(1).len() * row(0)).map(|i| {
                    let (r, column) = (i / row(0), i % row(0));
                    let terms = (0..count).map(|s| value(0)[(r * count + s) * row(0) + column]);
                    dot_reference(&terms.collect(), &rows(1)[r])
                });
                vec![result.collect()]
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
        Kind::Whole => numbers
            .iter()
            .flat_map(|x| (*x as u32).to_le_bytes())
            .collect(),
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
fn follows_the_references(
    name: &str,
    text: &str,
    given: impl Fn(&Program, &mut Random) -> Vec<Vec<f32>>,
    features: &[&str],
) {
    let folder = std::env::temp_dir().join(format!(
        "trognon-test-{}-{}-{}",
        std::process::id(),
        name.replace(' ', "-"),
        features.len()
    ));
    let mut random = Random(12);
    let device = Device::open_with(features).unwrap();
    assert_eq!(device.features(), features);
    let workshop = Workshop::open(device, &folder).unwrap();
    let runner = Runner::new(workshop.into(), text, None).unwrap_or_else(|e| panic!("{e:?}"));
    let program = &Known::own().read(text).unwrap();
    let given = given(program, &mut random);
    let kind = |id: &usize| program.values[*id].kind;
    let exact = reference(program, &given, |_, x| x);
    let rounded = reference(program, &given, |kind, x| match kind {
        Kind::Single => x as f32 as f64,
        Kind::Whole => x,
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
            "{} {name}: {far:e} for {accepted:e}",
            value.name
        );
        assert!(accepted < 0.01, "{}: {accepted}", value.name);
        told.insert(value.name.clone(), format!("{far:.1e} of {accepted:.1e}"));
    }
    eprintln!("{name} with {features:?}: {told:?}");
    let _ = std::fs::remove_dir_all(folder);
}

const ALL: &[&str] = &["matrices", "clusters"];

fn layer_follows(tokens: usize, features: &[&str]) {
    let sizes = Sizes {
        tokens,
        width: 512,
        heads: 4,
        key: 64,
        hidden: 1024,
    };
    let given = |program: &Program, random: &mut Random| sizes.numbers(program, random);
    let name = format!("layer of {tokens}");
    follows_the_references(&name, &sizes.text(), given, features);
}

fn experts_follow(tokens: usize, features: &[&str]) {
    let sizes = Experts {
        tokens,
        width: 512,
        small: 256,
        hidden: 512,
        experts: 32,
        count: 5,
    };
    let given = |program: &Program, random: &mut Random| sizes.numbers(program, random);
    let name = format!("experts of {tokens}");
    follows_the_references(&name, &sizes.text(), given, features);
}

#[test]
fn experts_follow_the_references_for_one_token() {
    experts_follow(1, ALL);
}

#[test]
fn experts_follow_the_references_without_matrix_instructions() {
    experts_follow(16, &["clusters"]);
}

#[test]
fn a_whole_layer_follows_the_references_for_one_token() {
    layer_follows(1, ALL);
}

#[test]
fn a_whole_layer_follows_the_references_for_several_tokens() {
    layer_follows(16, ALL);
}

/// Many cards have no instructions for matrices, and every operation has to run on them too.
#[test]
fn a_whole_layer_follows_the_references_without_matrix_instructions() {
    layer_follows(16, &["clusters"]);
}

/// The time of the layer at its real size, or of the experts with BLOCK=experts. It takes a minute,
/// and says nothing of what is right.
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
    // Enough experts for a token to choose different ones. All of them would take 6 GB.
    let experts = Experts {
        tokens,
        width: 3072,
        small: 768,
        hidden: 4096,
        experts: 64,
        count: 10,
    };
    let text = match std::env::var("BLOCK").as_deref() {
        Ok("experts") => experts.text(),
        _ => sizes.text(),
    };
    let workshop = Workshop::open(Device::open().unwrap(), &folder).unwrap();
    let program = Known::own().read(&text).unwrap();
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
