//! Three programs like the layers of Mistral 5 Nano, a recent model, with random numbers. One does
//! linear attention then a dense block, one does attention on chosen tokens, and one does a block of
//! experts. A small model holds them all in one program. They are compared with the references of
//! their operations, calculated one after the other in 64 bits.
//!
//! There are also two small layers of another model, Qwen4 MoE, a small whole model of it, and a
//! small whole model of DeepSeek V4.1 Flash. For these, the references are compared with the results
//! of the official code, and Trognon is compared with the references.

mod common;
use common::reference::{code_of, following, reference};
use common::*;
use std::collections::BTreeMap;
use trognon_gen::{
    program::{Program, View},
    schedule::Kind,
};
use trognon_vulkan::{glsl, half, known::Known, runner::Runner, workshop::Workshop};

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
            give(name, "half", terms, columns);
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
        .map(|(name, terms, columns)| format!("give {name} half {terms} x {columns}\n"))
        .concat();
        let matrices_read = tokens * count;
        let wants: String = (1..=3)
            .map(|s| format!("want stream_{s} = kept_{s} * stream_{s} + written_{s} * update\n"))
            .collect();
        format!(
            "trognon program 1
{streams}{matrices}
give bias single {experts} x 1
give all whole 1 x {tokens} below {}
give scale half {width} x 1
give scale_small half {small} x 1
give scale_dense half {width} x 1
normed = rms_norm({}, scale, floor = 0.00001)
notes = single(1 / (1 + exp(-matrix_product(normed, to_notes))))
chosen = choose(single(notes + bias), all, count = {count})
share = single(3.16 * notes[chosen] / sum(notes[chosen]))
narrow = matrix_product(normed, to_small)
inside = matrix_product(narrow[rows repeated {count}], first[rows chosen by {hidden}], matrices = {matrices_read})
bent = max(0, 16 * tanh(inside / 16))
found = mix(matrix_product(bent * bent, second[rows chosen by {small}], matrices = {matrices_read}), share)
from_experts = matrix_product(rms_norm(found, scale_small, floor = 0.00001), from_small)
wide = matrix_product(rms_norm({}, scale_dense, floor = 0.00001), to_hidden)
bent_dense = max(0, 16 * tanh(wide / 16))
update = from_experts + matrix_product(bent_dense * bent_dense, from_hidden)
{wants}",
            experts + 1,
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
                "all" => vec![self.experts as f32; count],
                name if name.starts_with("scale") => vec![1.0; count],
                name if name.starts_with("stream") => random.halves(count, 1.0),
                name if name.starts_with("written") => vec![0.5; count],
                _ => vec![0.899_902_34; count],
            }
        };
        program.given.iter().map(&mut numbers).collect()
    }
}

/// Attention where each token searches the ones it reads, among all that came before it and itself.
struct Chosen {
    tokens: usize,
    width: usize,
    heads: usize,
    key: usize,
    /// How many tokens the memory can hold, and how many are read at most.
    places: usize,
    count: usize,
}

/// The heads of the search, and the numbers in each of their keys.
const SEARCH: (usize, usize) = (4, 128);

impl Chosen {
    /// The tokens that are in the memory before the program runs.
    fn before(&self) -> usize {
        self.places - self.tokens - 1
    }

    fn text(&self) -> String {
        let Chosen {
            tokens,
            width,
            heads,
            key,
            places,
            count,
        } = *self;
        let (search_heads, search_key) = SEARCH;
        let mut text = String::from("trognon program 1\n");
        for s in 1..=3 {
            text += &format!("give stream_{s} half {width} x {tokens}\n");
            for number in ["read", "kept", "written"] {
                text += &format!("give {number}_{s} single 1 x 1\n");
            }
        }
        for (name, terms, columns) in [
            ("to_queries", width, heads * key),
            ("to_key", width, key),
            ("to_value", width, key),
            ("to_width", heads * key, width),
            ("to_search", width, search_heads * search_key),
            // The key of the search, then one weight for each head, and nothing in the rest.
            ("to_found", width, search_key + 16),
            ("search_keys", search_key, places),
        ] {
            text += &format!("give {name} half {terms} x {columns}\n");
        }
        for (name, row) in [
            ("scale", width),
            ("search_scale", width),
            ("search_bias", width),
            ("key_scale", search_key),
            ("key_bias", search_key),
        ] {
            text += &format!("give {name} half {row} x 1\n");
        }
        text + &format!(
            "give keys half {key} x {places}
give values half {key} x {places}
give search_heads whole {search_heads} x {tokens} below {search_heads}
give places whole {tokens} x 1 below {places}
give filled whole 1 x {tokens} below {}
normed = rms_norm(read_1 * stream_1 + read_2 * stream_2 + read_3 * stream_3, scale, floor = 0.00001)
centered = normed - sum(normed) / {width}
searched = rms_norm(centered, search_scale, floor = 0.000001) + search_bias
search = matrix_product(searched[rows repeated {search_heads}], to_search[rows search_heads by {search_key}], matrices = {})
found = matrix_product(normed, to_found)
found_centered = found[0 to {search_key}] - sum(found[0 to {search_key}]) / {search_key}
found_key = found_centered / sqrt(sum(found_centered * found_centered) / {search_key} + 0.000001) * key_scale + key_bias
search_keys[rows places] = found_key
weights = single(found[{search_key} to {}] / {})
scores = mix(max(0, matrix_product(search, search_keys)), weights)
chosen = choose(single(scores), filled, count = {count})
keys[rows places] = matrix_product(normed, to_key)
values[rows places] = matrix_product(normed, to_value)
queries = matrix_product(normed, to_queries) / {}
attended = attention(queries, keys[rows chosen], values[rows chosen], filled, sets = {tokens})
update = matrix_product(attended, to_width)
want stream_1 = kept_1 * stream_1 + written_1 * update
want stream_2 = kept_2 * stream_2 + written_2 * update
want stream_3 = kept_3 * stream_3 + written_3 * update
",
            places + 1,
            search_heads * tokens,
            search_key + search_heads,
            ((search_heads * search_key) as f64).sqrt(),
            (key as f64).sqrt(),
        )
    }

    fn numbers(&self, program: &Program, random: &mut Random) -> Vec<Vec<f32>> {
        let mut numbers = |id: &usize| {
            let value = &program.values[*id];
            let count = (value.row * value.rows) as usize;
            match &value.name[..] {
                "to_width" => random.halves(count, (3.0 / (self.heads * self.key) as f32).sqrt()),
                name if name.starts_with("to_") => {
                    random.halves(count, (3.0 / self.width as f32).sqrt())
                }
                "search_bias" | "key_bias" => random.halves(count, 0.1),
                name if name.ends_with("scale") => vec![1.0; count],
                "search_heads" => (0..count).map(|i| (i % SEARCH.0) as f32).collect(),
                "places" => (0..count).map(|i| (self.before() + i) as f32).collect(),
                "filled" => (1..=count).map(|i| (self.before() + i) as f32).collect(),
                name if name.starts_with("written") => vec![0.5; count],
                name if name.starts_with("read") || name.starts_with("kept") => {
                    vec![0.899_902_34; count]
                }
                _ => random.halves(count, 1.0),
            }
        };
        program.given.iter().map(&mut numbers).collect()
    }
}

/// A small model with every kind of layer, from the numbers of its tokens to the next token.
struct Model {
    tokens: usize,
    width: usize,
    vocabulary: usize,
}

impl Model {
    /// The text of each layer, which reads the streams and gives them back, and its numbers.
    fn layers(&self, random: &mut Random) -> Vec<(String, Vec<Vec<f32>>)> {
        let (tokens, width) = (self.tokens, self.width);
        let linear = Sizes {
            tokens,
            width,
            heads: 4,
            key: 64,
            hidden: 1024,
        };
        let experts = Experts {
            tokens,
            width,
            small: 256,
            hidden: 512,
            experts: 16,
            count: 5,
        };
        let chosen = Chosen {
            tokens,
            width,
            heads: 4,
            key: 64,
            places: 256,
            count: 48,
        };
        let read = |text: &str| Known::own().read(text).unwrap();
        let (l, e, c) = (linear.text(), experts.text(), chosen.text());
        let numbers = [
            linear.numbers(&read(&l), random),
            experts.numbers(&read(&e), random),
            chosen.numbers(&read(&c), random),
            experts.numbers(&read(&e), random),
        ];
        [l, e.clone(), c, e].into_iter().zip(numbers).collect()
    }

    /// The layers one after the other in one program, with the numbers of each given value. The
    /// names of a layer start with its place, and its streams come from the layer before.
    fn text(&self, random: &mut Random) -> (String, BTreeMap<String, Vec<f32>>) {
        let Model {
            tokens,
            width,
            vocabulary,
        } = *self;
        let mut given = BTreeMap::new();
        let mut text = format!(
            "trognon program 1
give table half {width} x {vocabulary}
give tokens whole 1 x {tokens} below {vocabulary}
"
        );
        let mut lines = String::from("start = table[rows tokens]\n");
        for (i, (layer, numbers)) in self.layers(random).into_iter().enumerate() {
            let program = Known::own().read(&layer).unwrap();
            for (id, numbers) in program.given.iter().zip(numbers) {
                given.insert(format!("l{i}_{}", program.values[*id].name), numbers);
            }
            let named = |line: &str, streams: usize| -> String {
                let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
                let mut out = String::new();
                for word in line.split_inclusive(|c| !is_name(c)) {
                    let name = word.trim_end_matches(|c| !is_name(c));
                    let layer = if name.starts_with("stream_") {
                        streams
                    } else {
                        i
                    };
                    if program.named(name).is_some() && !name.is_empty() {
                        out += &format!("l{layer}_");
                    }
                    out += word;
                }
                out
            };
            for line in layer.lines().skip(1) {
                if line.is_empty() || line.starts_with("give stream_") {
                    continue;
                }
                if let Some(rest) = line.strip_prefix("give ") {
                    text += &format!("give {}\n", named(rest, i));
                } else {
                    let line = line.strip_prefix("want ").unwrap_or(line);
                    let (made, from) = line.split_once(" = ").unwrap();
                    lines += &format!("{} = {}\n", named(made, i + 1), named(from, i));
                }
            }
        }
        given.retain(|name, _| !name.contains("_stream_"));
        given.insert("table".into(), random.halves(width * vocabulary, 1.0));
        let any = |_| (random.share() * vocabulary as f32).floor();
        given.insert("tokens".into(), (0..tokens).map(any).collect());
        given.insert("scale".into(), vec![1.0; width]);
        let to_scores = random.halves(width * vocabulary, (3.0 / width as f32).sqrt());
        given.insert("to_scores".into(), to_scores);
        given.insert("all".into(), vec![vocabulary as f32; tokens]);
        text += &format!(
            "give scale half {width} x 1
give to_scores half {width} x {vocabulary}
give all whole 1 x {tokens} below {}
",
            vocabulary + 1
        );
        let last = "l4_stream_1 + l4_stream_2 + l4_stream_3";
        lines += &format!(
            "want scores = matrix_product(rms_norm({last}, scale, floor = 0.00001), to_scores)
want next = choose(single(scores), all, count = 1)
"
        );
        // Every stream starts as the row of its token.
        for s in 1..=3 {
            lines = lines.replace(&format!("l0_stream_{s}"), "start");
        }
        (text + &lines, given)
    }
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
        Kind::Whole => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b) as f64)
            .collect(),
        Kind::Single => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b) as f64)
            .collect(),
        kind if kind.is_code() => decoded(kind, bytes),
        _ => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| half::to(u16::from_le_bytes(*b)) as f64)
            .collect(),
    }
}

/// A calculation that stores each value between two operations in the format of the program is
/// right, but its result is a little different from the exact one after a whole layer. The
/// difference of Trognon must be at most twice as large.
fn follows_the_references(
    name: &str,
    text: &str,
    given: impl Fn(&Program, &mut Random) -> Vec<Vec<f32>>,
    features: &[&str],
    largest: f64,
) {
    let folder = std::env::temp_dir().join(format!(
        "trognon-test-{}-{}-{}",
        std::process::id(),
        name.replace(' ', "-"),
        features.concat()
    ));
    let mut random = Random(12);
    let device = card_with(features);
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
        let mut read = vec![0; (value.row * value.rows * value.kind.bits()).div_ceil(8) as usize];
        runner.read(i, &mut read);
        let far = distance(&exact[*id], &numbers(value.kind, &read));
        let accepted = 2.0 * distance(&exact[*id], &rounded[*id]);
        assert!(
            far <= accepted,
            "{} {name}: {far:e} for {accepted:e}",
            value.name
        );
        assert!(accepted < largest, "{}: {accepted}", value.name);
        told.insert(value.name.clone(), format!("{far:.1e} of {accepted:.1e}"));
    }
    eprintln!("{name} with {features:?}: {told:?}");
    let _ = std::fs::remove_dir_all(folder);
}

/// The most that rounding may move the result of a layer, or of a small whole model. With more,
/// a test would accept anything.
const LAYER: f64 = 0.01;

/// The same for the numbers that are read to calculate a code or to make a choice. The references go
/// on from each code of Trognon, so fewer rounding errors add up before the next one.
const BEFORE_A_CODE: f64 = 0.003;
const ALL: &[&str] = &glsl::FEATURES;
const NO_MATRICES: &[&str] = &[glsl::TEAMS, glsl::HALVES];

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
    follows_the_references(&name, &sizes.text(), given, features, LAYER);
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
    follows_the_references(&name, &sizes.text(), given, features, LAYER);
}

fn chosen_tokens_follow(tokens: usize, features: &[&str]) {
    let sizes = Chosen {
        tokens,
        width: 512,
        heads: 4,
        key: 64,
        places: 256,
        count: 48,
    };
    let given = |program: &Program, random: &mut Random| sizes.numbers(program, random);
    let name = format!("chosen tokens of {tokens}");
    follows_the_references(&name, &sizes.text(), given, features, LAYER);
}

#[test]
fn chosen_tokens_follow_the_references_for_one_token() {
    chosen_tokens_follow(1, ALL);
}

#[test]
fn chosen_tokens_follow_the_references_without_matrix_instructions() {
    chosen_tokens_follow(16, NO_MATRICES);
}

#[test]
fn experts_follow_the_references_for_one_token() {
    experts_follow(1, ALL);
}

#[test]
fn experts_follow_the_references_without_matrix_instructions() {
    experts_follow(16, NO_MATRICES);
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
    layer_follows(16, NO_MATRICES);
}

fn model_follows(tokens: usize, features: &[&str]) {
    let model = Model {
        tokens,
        width: 512,
        vocabulary: 4800,
    };
    let (text, given) = model.text(&mut Random(20));
    let given = |program: &Program, _: &mut Random| {
        let named = |id: &usize| given[&program.values[*id].name].clone();
        program.given.iter().map(named).collect()
    };
    follows_the_references(
        &format!("model of {tokens}"),
        &text,
        given,
        features,
        4.0 * LAYER,
    );
}

#[test]
fn a_whole_model_follows_the_references() {
    model_follows(1, ALL);
}

#[test]
fn a_whole_model_follows_the_references_for_several_tokens() {
    model_follows(16, ALL);
}

/// The same program with matrices of small numbers. Those of the experts have 4 bits
/// and the others 8.
fn with_small_matrices(text: &str) -> String {
    let small = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        let ["give", name, "half", row, "x", rows] = words[..] else {
            return format!("{line}\n");
        };
        let kind = match name {
            "first" | "second" => "eighth",
            _ if name.starts_with("to_") || name.starts_with("from_") => "quarter",
            _ => return format!("{line}\n"),
        };
        let powers = row.parse::<u32>().unwrap() / 32;
        format!(
            "give {name}_powers power {powers} x {rows}\ngive {name} {kind} {row} x {rows} scaled by {name}_powers\n"
        )
    };
    text.lines().map(small).collect()
}

/// The largest difference accepted between the references and the official code, as a share of the
/// size of the result. The official results are stored in 32 bits, and the official code of Qwen4 MoE
/// also calculates some numbers in 32 bits.
const SAME: f64 = 1e-6;

/// Whether these are the places of the largest scores. A place can also be chosen instead of another
/// one when their scores are almost equal, because a rounding error can then change the choice.
fn is_good_choice(scores: &[f64], chosen: &[f64]) -> bool {
    let count = chosen.len().min(scores.len());
    let (places, rest) = chosen.split_at(count);
    let is_ordered = places.windows(2).all(|two| two[0] < two[1]);
    let is_inside = places.iter().all(|x| *x < scores.len() as f64);
    if !is_ordered || !is_inside || rest.iter().any(|x| *x != 0.0) {
        return false;
    }
    let mut left = (0..scores.len()).filter(|p| !places.contains(&(*p as f64)));
    let score_of = |place: &f64| scores[*place as usize];
    left.all(|p| {
        let almost = |x: f64| BEFORE_A_CODE * x.abs().max(scores[p].abs());
        (places.iter().map(score_of)).all(|x| scores[p] <= x + almost(x))
    })
}

#[test]
fn a_wrong_choice_is_refused() {
    let scores = [5.0, 1.0, 4.0, 3.99, -2.0];
    for (chosen, is_good) in [
        ([0.0, 2.0], true),
        ([0.0, 3.0], true),
        ([0.0, 1.0], false),
        ([2.0, 3.0], false),
        ([2.0, 0.0], false),
        ([0.0, 0.0], false),
        ([0.0, 5.0], false),
    ] {
        assert_eq!(is_good_choice(&scores, &chosen), is_good, "{chosen:?}");
    }
    // With fewer scores than asked, all are chosen, then zeros follow.
    assert!(is_good_choice(&scores[..1], &[0.0, 0.0]));
    assert!(!is_good_choice(&scores[..1], &[0.0, 1.0]));
    assert!(is_good_choice(&[], &[0.0, 0.0]));
}

/// Several values put together. Each one is divided by its size, so that it counts as much as the
/// others.
#[derive(Default)]
struct Together {
    wanted: Vec<f64>,
    rounded: Vec<f64>,
    got: Vec<f64>,
}

impl Together {
    fn add(&mut self, wanted: &[f64], rounded: &[f64], got: &[f64]) {
        let size = wanted.iter().map(|x| x * x).sum::<f64>().sqrt();
        if size > 0.0 {
            let of = |x: &[f64]| x.iter().map(|x| x / size).collect::<Vec<_>>();
            self.wanted.extend(of(wanted));
            self.rounded.extend(of(rounded));
            self.got.extend(of(got));
        }
    }
}

/// A small layer or a small whole model, on 64 tokens. The references are compared with the results
/// of the official code, then Trognon is compared with the references. `name` is a folder, then the
/// name of the files in it. The file `official.py` of this folder writes the program, the numbers
/// that it is given and the official results. Each run uses the values that the runs before it have
/// changed.
///
/// A tiny error can change which code is stored or which place is chosen, and then everything after
/// it. So the test judges each code and each choice that the program wants. To judge what comes
/// after, the references go on from the codes and the choices of Trognon.
fn follows_the_official_code(name: &str, features: &[&str]) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let file = |end: &str| std::fs::read(folder.join(format!("{name}.{end}"))).unwrap();
    let text = String::from_utf8(file("program")).unwrap();
    let program = &Known::own().read(&text).unwrap();
    let each_run = text.lines().nth(1).unwrap().trim_start_matches("# ");
    let each_run: Vec<&str> = each_run.split(' ').collect();
    let named = |id: usize| &program.values[id].name[..];
    let size = |id: usize| {
        let value = &program.values[id];
        (value.row * value.rows * value.kind.bits()).div_ceil(8) as usize
    };

    // The bytes given at each run. After the first one, only some values are given again.
    let bytes = file("given");
    let mut left = &bytes[..];
    let mut runs: Vec<Vec<Option<&[u8]>>> = vec![];
    while !left.is_empty() {
        let is_first = runs.is_empty();
        let mut take = |id: &usize| {
            (is_first || each_run.contains(&named(*id)))
                .then(|| left.split_off(..size(*id)).expect("the bytes of a value"))
        };
        runs.push(program.given.iter().map(&mut take).collect());
    }
    // The references are given codes where the numbers have 8 or 4 bits.
    let as_given = |id: usize, all: &[f64]| -> Vec<f32> {
        let kind = program.values[id].kind;
        let one = |x: &f64| match kind.is_code() {
            true => code_of(kind, *x) as f32,
            false => *x as f32,
        };
        all.iter().map(one).collect()
    };
    let wanted = numbers(Kind::Single, &file("wanted"));
    let is_out = |id: &usize| named(*id).starts_with("out_");
    let results = |all: &[Expected]| -> Vec<f64> { all.iter().map(|x| x.result).collect() };
    let out = |all: &[Vec<Expected>]| -> Vec<f64> {
        let outs = program.results.iter().filter(|id| is_out(id));
        outs.flat_map(|id| results(&all[*id])).collect()
    };
    // The codes and the choices that the program wants, but not the values that it changes.
    let is_judged = |id: &usize| {
        let kind = program.values[*id].kind;
        (kind.is_code() || kind == Kind::Whole) && !program.given.contains(id)
    };

    let cache = std::env::temp_dir().join(format!(
        "trognon-test-{}-{}-{}",
        std::process::id(),
        name.replace('/', "-"),
        features.concat()
    ));
    let workshop = Workshop::open(card_with(features), &cache).unwrap();
    let runner = Runner::new(workshop.into(), &text, None).unwrap_or_else(|e| panic!("{e:?}"));
    // The values that each calculation by the references reads at each run.
    let mut kept: [Vec<Vec<f32>>; 3] = [vec![], vec![], vec![]];
    let (mut outs, mut codes) = (Together::default(), Together::default());
    for (run, (given, wanted)) in runs
        .iter()
        .zip(wanted.chunks(wanted.len() / runs.len()))
        .enumerate()
    {
        runner.run(given).unwrap();
        let mut got = BTreeMap::new();
        for (i, id) in program.results.iter().enumerate() {
            let mut read = vec![0; size(*id)];
            runner.read(i, &mut read);
            got.insert(*id, numbers(program.values[*id].kind, &read));
        }
        let seen: BTreeMap<usize, Vec<f64>> = (got.iter())
            .filter(|(id, _)| is_judged(id))
            .map(|(id, x)| (*id, x.clone()))
            .collect();

        // The references alone, then those that go on from the codes and choices of Trognon, then the
        // same when each value is rounded to its format.
        let nothing_seen = BTreeMap::new();
        let ways = [(false, &nothing_seen), (false, &seen), (true, &seen)];
        let mut calculated = vec![];
        for (kept, (is_rounded, seen)) in kept.iter_mut().zip(ways) {
            kept.resize(given.len(), vec![]);
            for ((id, new), kept) in program.given.iter().zip(given).zip(&mut *kept) {
                if let Some(new) = new {
                    *kept = as_given(*id, &numbers(program.values[*id].kind, new));
                }
            }
            let stored = |kind, x| match kind {
                _ if !is_rounded => x,
                Kind::Single => x as f32 as f64,
                Kind::Whole => x,
                _ => half::to(half::from(x as f32)) as f64,
            };
            let all = following(program, kept, stored, BEFORE_A_CODE, seen);
            for (id, kept) in program.given.iter().zip(kept) {
                // A value with powers never changes.
                if program.values[*id].scaled.is_none() {
                    *kept = as_given(*id, &results(&all[*id]));
                }
            }
            calculated.push(all);
        }
        let [alone, exact, rounded] = &calculated[..] else {
            unreachable!()
        };
        let far = distance(wanted, &out(alone));
        assert!(
            far < SAME,
            "{name}, run {run}: the references are {far:e} from the official code"
        );
        for (id, seen) in &seen {
            let value = named(*id);
            if program.values[*id].kind == Kind::Whole {
                let mut operations = program.operations.iter();
                let choice = operations.find(|o| o.writes().contains(id)).unwrap();
                assert_eq!(choice.operation.name, "choose");
                assert!(choice.views.iter().all(View::is_whole));
                let read = |port: usize| results(&exact[choice.values[port]]);
                let (scores, among) = (read(0), read(1));
                let rows = scores.chunks(scores.len() / among.len());
                let chosen = seen.chunks(seen.len() / among.len());
                for (row, ((scores, among), chosen)) in rows.zip(&among).zip(chosen).enumerate() {
                    assert!(
                        is_good_choice(&scores[..*among as usize], chosen),
                        "{name}, run {run}, {value}, row {row}: {chosen:?} among {scores:?}"
                    );
                }
                continue;
            }
            for (i, (got, right)) in seen.iter().zip(&exact[*id]).enumerate() {
                assert!(
                    right.accepts(*got, 0.0),
                    "{name}, run {run}, {value}, number {i}: {got} for {} with {:e}",
                    right.result,
                    right.tolerance
                );
            }
            if matches!(program.values[*id].kind, Kind::Quarter | Kind::Eighth) {
                codes.add(&results(&exact[*id]), &results(&rounded[*id]), seen);
            }
        }
        let wanted = out(exact);
        let outs_of = program.results.iter().filter(|id| is_out(id));
        let got: Vec<f64> = outs_of.flat_map(|id| got[id].clone()).collect();
        let far = distance(&wanted, &got);
        assert!(far < LAYER, "{name}, run {run}: {far:e}");
        outs.add(&wanted, &out(rounded), &got);
    }
    // These limits are for all the runs together. When the numbers of a head are almost zero,
    // `rms_norm` divides them by a very small number, which makes their rounding errors larger. For
    // one token, Trognon can then be further than these limits, even when its kernels are correct.
    for (what, all) in [("results", outs), ("codes", codes)] {
        if all.wanted.is_empty() {
            continue;
        }
        let far = distance(&all.wanted, &all.got);
        let accepted = 2.0 * distance(&all.wanted, &all.rounded);
        eprintln!("{name}, {what}, with {features:?}: {far:.1e} of {accepted:.1e}");
        assert!(far <= accepted, "{name}, {what}: {far:e} for {accepted:e}");
        assert!(what == "codes" || accepted < LAYER, "{name}: {accepted:e}");
    }
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn linear_attention_of_qwen4_follows_the_official_code_for_one_token() {
    follows_the_official_code("qwen4/linear_1", ALL);
}

#[test]
fn linear_attention_of_qwen4_follows_the_official_code_for_several_tokens() {
    follows_the_official_code("qwen4/linear_16", ALL);
}

#[test]
fn attention_of_qwen4_follows_the_official_code_for_one_token() {
    follows_the_official_code("qwen4/chosen_1", ALL);
}

#[test]
fn attention_of_qwen4_follows_the_official_code_for_several_tokens() {
    follows_the_official_code("qwen4/chosen_16", ALL);
}

#[test]
fn a_model_of_qwen4_follows_the_official_code_for_one_token() {
    follows_the_official_code("qwen4/model_1", ALL);
}

#[test]
fn a_model_of_qwen4_follows_the_official_code_for_several_tokens() {
    follows_the_official_code("qwen4/model_16", ALL);
}

#[test]
fn a_model_of_deepseek_v41_follows_the_official_code_for_one_token() {
    follows_the_official_code("deepseek_v41/model_1", ALL);
}

#[test]
fn a_model_of_deepseek_v41_follows_the_official_code_for_several_tokens() {
    follows_the_official_code("deepseek_v41/model_16", ALL);
}

/// The time of the layer at its real size, or of another one with BLOCK=experts or BLOCK=chosen. It
/// has matrices of small numbers with SMALL=1. The measurement says nothing of what is right.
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
    let places = std::env::var("PLACES").map_or(4096, |p| p.parse().unwrap());
    let chosen = Chosen {
        tokens,
        width: 3072,
        heads: 16,
        key: 256,
        places,
        count: 2048,
    };
    let text = match std::env::var("BLOCK").as_deref() {
        Ok("experts") => experts.text(),
        Ok("chosen") => chosen.text(),
        _ => sizes.text(),
    };
    let text = match std::env::var("SMALL") {
        Ok(_) => with_small_matrices(&text),
        _ => text,
    };
    let workshop = Workshop::open(card(), &folder).unwrap();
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
