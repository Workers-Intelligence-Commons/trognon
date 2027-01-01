//! Whole models written with only the header give the results of their official code (ADR 0050).
//!
//! `tests/models` holds small models with random weights: `NAME.names` says how the numbers of `NAME.given` are shared
//! out, and `NAME.wanted` holds what the official code gives. The reference judges twice: the results of the official
//! code, so that the program is the right model, then those of the hardware.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::{CStr, c_char, c_int, c_void},
    fs,
    sync::Arc,
};
use trognon::hardware::backend::Backend;
use trognon::hardware::remembered_choices::Cache;
use trognon::kernel_selection::fastest_plan::cases::ASKED;
use trognon::kernel_selection::fastest_plan::planner::Given;
use trognon::hardware::run::Sequential;
use trognon_user_program::{Id, Program, Set, Step};
use trognon_reference::{
    limit::Hardware,
    run::{Patience, Reference},
};
use trognon_tests::{
    Random,
    author::{numbers, shown},
    header::{self, Let},
    machines, shared_out,
};

const PATIENCE: Patience = Patience { bits: 2048, depth: 60_000 };
/// How the text is cut: how many tokens are given together, and up to which token.
const CUTS: [(&[usize], usize); 2] = [(&[16], usize::MAX), (&[5, 1, 7], 26)];
/// The tokens whose exact results are calculated for the whole model. The last ones read more blocks than are chosen.
const EXACT: (&[usize], usize) = (&[16, 8], 24);
const MOST_TOKENS: usize = 16;

/// The numbers of one name: how many there are in a row, and those of each run one after the other.
struct Numbers {
    row: usize,
    all: Vec<f32>,
}
impl Numbers {
    fn at(&self, row: usize, place: usize) -> f32 {
        assert!(place < self.row);
        self.all[row * self.row + place]
    }
}
struct Files {
    by_name: HashMap<String, Numbers>,
    wanted: Vec<f32>,
}
impl Files {
    /// Each line of the names is `name kind row x rows`, with `each run` at its end when each run has its own numbers.
    fn read(path: &str) -> Files {
        let read = |end: &str| fs::read(format!("tests/models/{path}.{end}")).unwrap_or_else(|x| panic!("{path}.{end}: {x}"));
        let names = String::from_utf8(read("names")).unwrap();
        let given = read("given");
        let lines: Vec<(&str, &str, usize, usize, bool)> = names
            .lines()
            .map(|line| {
                let x: Vec<&str> = line.split_whitespace().collect();
                (x[0], x[1], x[2].parse().unwrap(), x[4].parse().unwrap(), x.len() > 5)
            })
            .collect();
        let mut by_name: HashMap<String, Numbers> = HashMap::new();
        let (mut from, mut is_first) = (0, true);
        while from < given.len() {
            for &(name, kind, row, rows, _) in lines.iter().filter(|x| x.4 || is_first) {
                let bits = match kind {
                    "eighth" => 4,
                    "quarter" => 8,
                    "half" => 16,
                    _ => 32,
                };
                let bytes = &given[from..from + (row * rows * bits).div_ceil(8)];
                from += bytes.len();
                // The programs begin by themselves with what they keep, and these zeros are nothing else.
                if bits < 16 {
                    assert!(bytes.iter().all(|x| *x == 0), "{name} is not empty");
                    continue;
                }
                let size = bits / 8;
                let new = bytes.chunks_exact(size).map(|x| match kind {
                    "half" => half(u16::from_le_bytes(x.try_into().unwrap())),
                    "single" => f32::from_le_bytes(x.try_into().unwrap()),
                    "whole" => i32::from_le_bytes(x.try_into().unwrap()) as f32,
                    _ => panic!("{name} is {kind}"),
                });
                by_name.entry(name.to_owned()).or_insert(Numbers { row, all: vec![] }).all.extend(new);
            }
            is_first = false;
        }
        assert_eq!(from, given.len());
        let wanted = read("wanted").chunks_exact(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())).collect();
        Files { by_name, wanted }
    }
    fn get(&self, name: &str) -> &Numbers {
        self.by_name.get(name).unwrap_or_else(|| panic!("there are no numbers named {name}"))
    }
}
fn half(x: u16) -> f32 {
    let (sign, power, digits) = (if x >> 15 == 0 { 1.0 } else { -1.0 }, (x >> 10 & 31) as i32, (x & 1023) as f32);
    sign * if power == 0 { digits * 2f32.powi(-24) } else { (digits + 1024.0) * 2f32.powi(power - 25) }
}

/// The constants of a program, which have to stay in memory until it ends.
#[derive(Default)]
struct Constants(Vec<(Let, Box<[f32]>)>);
impl Constants {
    fn add(&mut self, sizes: &[usize], numbers: Vec<f32>) -> Let {
        assert_eq!(sizes.iter().product::<usize>(), numbers.len());
        let numbers = numbers.into_boxed_slice();
        let sizes: Vec<Let> = sizes.iter().map(|x| unsafe { header::trognon_number(*x as f64) }).collect();
        const REAL_32: c_int = 3;
        let x = unsafe { header::trognon_constant_(REAL_32, numbers.as_ptr().cast(), sizes.len() as c_int, sizes.as_ptr()) };
        self.0.push((x, numbers));
        x
    }
}

/// What the program of a model gives, and what its runs need.
struct Model {
    p: Program,
    wanted: Id,
    /// The tables that each run gives, with the names of their numbers.
    tables: Vec<(&'static str, Id)>,
    constants: Vec<(Id, Box<[f32]>)>,
    files: Files,
    /// The numbers of a row of the result.
    width: usize,
    /// How many numbers of each table are judged in each run.
    judged: u64,
}

impl Model {
    fn new(files: Files, width: usize, judged: u64, write: impl FnOnce(&Files, &mut Constants) -> (Let, Vec<(&'static str, Let)>)) -> Model {
        let mut constants = Constants::default();
        unsafe {
            let program = header::trognon_begin();
            let (result, tables) = write(&files, &mut constants);
            let error = header::trognon_end(program);
            assert!(error.code == header::NO_ERROR, "Trognon refuses the model: {}", error.text());
            let id = |x: Let| trognon::understood(program.cast(), x.0).unwrap();
            let (p, wanted) = id(result);
            let tables = tables.into_iter().map(|(name, x)| (name, id(x).1)).collect();
            let constants = constants.0.into_iter().map(|(x, numbers)| (id(x).1, numbers)).collect();
            header::trognon_free_program(program);
            Model { p, wanted, tables, constants, files, width, judged }
        }
    }

    /// Cuts the text, and gives each run its tokens.
    fn runs(&self, (together, end): (&[usize], usize)) -> Vec<(Given, HashMap<Id, Vec<f64>>, usize)> {
        let length = end.min(self.files.wanted.len() / self.width);
        let count = self.p.ids().find(|&id| matches!(self.p.step(id), Step::AtMost(_))).unwrap();
        let (mut all, mut done) = (vec![], 0);
        for tokens in together.iter().cycle() {
            let tokens = (*tokens).min(length - done);
            let mut here = Given::default();
            let mut there = HashMap::from([(count, vec![tokens as f64])]);
            here.sizes.insert(count, tokens as u32);
            for &(name, id) in &self.tables {
                let from = self.files.get(name);
                let part = &from.all[done * from.row..(done + tokens) * from.row];
                let is_natural = matches!(self.p.step(id), Step::Given { set: Set::Natural, .. });
                here.tables.insert(id, part.iter().flat_map(|x| if is_natural { (*x as u32).to_le_bytes() } else { x.to_le_bytes() }).collect());
                there.insert(id, part.iter().map(|x| *x as f64).collect());
            }
            all.push((here, there, done));
            done += tokens;
            if done == length {
                return all;
            }
        }
        unreachable!("the text ends")
    }

    fn check(&self) {
        let numbers: HashMap<Id, Vec<f64>> = self.constants.iter().map(|(id, x)| (*id, x.iter().map(|x| *x as f64).collect())).collect();
        let bytes: HashMap<Id, &[u8]> = self.constants.iter().map(|(id, x)| (*id, trognon_tests::bytes(&x[..]))).collect();
        if machines().is_empty() {
            return;
        }
        // The plan found for the first cut serves for the others, as in software that starts again.
        let file = std::env::temp_dir().join(format!("trognon-official-{}-{}", std::process::id(), self.p.steps().len()));
        let cache = Arc::new(Cache::new(|warning| panic!("{warning}")));
        cache.set(Some(file.clone()));
        std::thread::scope(|scope| {
            let exact = scope.spawn(|| self.exact(&numbers));
            let mut given = vec![];
            for (k, cut) in CUTS.into_iter().enumerate() {
                for ((on, hardware), (alone, _)) in machines().into_iter().zip(machines()) {
                    let result = self.judge(cut, on, alone, hardware, &numbers, &bytes, &cache);
                    given.extend((k == 0).then_some(result));
                }
            }
            let exact = exact.join().unwrap_or_else(|x| std::panic::resume_unwind(x));
            let official: Vec<f64> = self.files.wanted.iter().map(|x| *x as f64).collect();
            for given in given {
                self.compare(&exact, &official, &given);
            }
        });
        fs::remove_file(file).expect("the plans were kept in a file");
    }

    /// The results of the program for the first tokens, nearly exact: the reference calculates each table from those before
    /// it, and only these tables are rounded, to 64 bits. The hardware rounds every step to 32 bits.
    fn exact(&self, numbers: &HashMap<Id, Vec<f64>>) -> Vec<f64> {
        let mut reference = Reference::new(&self.p, machines()[0].1, PATIENCE, numbers.clone());
        let (mut all, mut texts) = (vec![], vec![]);
        for (_, there, done) in self.runs(EXACT) {
            texts = self.texts(&there, &texts);
            for id in self.tables() {
                let fail = |x| format!("token {done}, {}: the reference cannot answer: {x:?}", self.line(id));
                let sizes = reference.sizes(&there, &[id]).map_err(fail).unwrap().remove(0);
                let count = sizes.iter().product::<u64>();
                let found = shared_out(0..count.div_ceil(ASKED), |k| {
                    let places: Vec<Vec<u64>> = (k * ASKED..count.min((k + 1) * ASKED)).map(|x| place(x, &sizes)).collect();
                    let is_there = |at: &Vec<u64>| !self.has_texts(id) || at[1] < texts[at[0] as usize];
                    let asked: Vec<Vec<u64>> = places.iter().filter(|x| is_there(x)).cloned().collect();
                    let mut found = reference.at(&there, id, &asked).map_err(fail).unwrap().numbers.into_iter();
                    places.iter().map(|at| if is_there(at) { shown(&found.next().unwrap()) } else { f64::NAN }).collect::<Vec<_>>()
                });
                let found = found.concat();
                if id == self.wanted {
                    all.extend(&found);
                }
                reference.take(id, sizes, &found);
            }
            reference.follow();
        }
        all
    }

    /// The official code calculated in 64 bits, so its results have to be nearer to the exact ones than those of the
    /// hardware, which calculates in 32 bits. When they are not, the program is another model.
    fn compare(&self, exact: &[f64], official: &[f64], given: &[f64]) {
        let far = |x: &[f64]| exact.iter().zip(x).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
        println!("distance to the exact results: {:e} for the official code, {:e} for the hardware", far(official), far(given));
        assert!(far(official) < far(given), "the results of the official code are those of another model");
    }

    /// How many rows each person has written, once this run is done. One person has a text of its own only when the program
    /// is given whose token each one is.
    fn texts(&self, there: &HashMap<Id, Vec<f64>>, before: &[u64]) -> Vec<u64> {
        let of = |name: &str| self.tables.iter().find(|x| x.0 == name).map_or(&[][..], |x| &there[&x.1]);
        let mut texts = before.to_vec();
        for (&person, &position) in of("person").iter().zip(of("position")) {
            texts.resize(texts.len().max(person as usize + 1), 0);
            texts[person as usize] = texts[person as usize].max(position as u64 + 1);
        }
        texts
    }
    /// Whether a table holds one text for each person.
    fn has_texts(&self, id: Id) -> bool {
        matches!(self.p.step(id), Step::Replace { places, .. } if places.len() == 2)
    }

    /// The tables of the program, and what it keeps for the next run.
    fn tables(&self) -> Vec<Id> {
        let kept = self.p.ids().filter(|&id| self.p.is_along_runs(id)).filter_map(|id| if let Step::Before { next, .. } = self.p.step(id) { *next } else { None });
        let tables = self.p.ids().filter(|&id| matches!(self.p.step(id), Step::ForAll { .. } | Step::Replace { .. }) && self.p.known(id).free.is_empty());
        kept.chain(tables).chain([self.wanted]).collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// Each table has to be right for the tables that the hardware gave before it. What is allowed for the whole model
    /// would accept nearly anything, because it adds the worst errors of every step.
    #[allow(clippy::too_many_arguments)]
    fn judge(&self, cut: (&[usize], usize), on: Box<dyn Backend>, alone: Box<dyn Backend>, hardware: &'static (dyn Hardware + Sync), exact: &HashMap<Id, Vec<f64>>, bytes: &HashMap<Id, &[u8]>, cache: &Arc<Cache>) -> Vec<f64> {
        let new = |on| {
            let mut new = Sequential::new(self.p.clone(), on, trognon_tests::LONGEST, bytes).unwrap();
            new.remember_in(cache.clone());
            new
        };
        let (mut machine, mut alone) = (new(on), new(alone));
        let mut reference = Reference::new(&self.p, hardware, PATIENCE, exact.clone());
        let tables = self.tables();
        let (mut faults, mut judged, mut open) = (BTreeMap::new(), 0, 0);
        let (mut all, mut refused, mut texts) = (vec![], BTreeSet::new(), vec![]);
        for (here, there, done) in self.runs(cut) {
            texts = self.texts(&there, &texts);
            let found = machine.run(&here, &tables).unwrap_or_else(|x| panic!("token {done}: {x:?}"));
            let result = alone.run(&here, &[self.wanted]).unwrap_or_else(|x| panic!("token {done}: {x:?}")).remove(0);
            assert!(result == found[tables.iter().position(|x| *x == self.wanted).unwrap()], "token {done}: the result changes when the other tables are asked too");
            all.extend(numbers(&self.p, self.wanted, &result));
            let mut numbers_of = HashMap::new();
            let sizes = reference.sizes(&there, &tables).unwrap_or_else(|x| panic!("the reference does not find the sizes: {x:?}"));
            for ((&id, found), sizes) in tables.iter().zip(&found).zip(sizes) {
                let numbers = numbers(&self.p, id, found);
                let numbers = if self.has_texts(id) { spread(&numbers, &sizes, &texts) } else { numbers };
                reference.take(id, sizes.clone(), &numbers);
                numbers_of.insert(id, (sizes, numbers));
            }
            let wrong = shared_out(0..tables.len() as u64, |k| {
                let id = tables[k as usize];
                let (sizes, numbers) = &numbers_of[&id];
                let mut random = Random((done as u64) << 32 | k + 1);
                let places: Vec<Vec<u64>> = (0..self.judged.min(numbers.len() as u64)).map(|_| {
                    let mut at: Vec<u64> = sizes.iter().map(|x| random.below(*x as u32) as u64).collect();
                    while self.has_texts(id) && at[1] >= texts[at[0] as usize] {
                        at = sizes.iter().map(|x| random.below(*x as u32) as u64).collect();
                    }
                    at
                }).collect();
                let right = match reference.at(&there, id, &places) {
                    Ok(right) => right,
                    Err(why) => return (0, 0, false, Some(format!("the reference cannot answer: {why:?}"))),
                };
                let there: Vec<f64> = places.iter().map(|at| numbers[at.iter().zip(sizes).fold(0, |all, (at, size)| all * size + at) as usize]).collect();
                // The judge has to refuse a number that comes from another place, or its limits are too large.
                // Where a calculated number is on the edge of a choice, the hardware can choose the other side, so nothing is wrong there.
                let judged = right.errors.iter().filter(|x| x.error.is_finite()).count();
                let refuses = judged > 0 && ((1..there.len()).any(|k| !right.accepts(k, there[k - 1])) || there.windows(2).all(|x| x[0] == x[1]));
                let wrong = places.iter().enumerate().find_map(|(k, at)| {
                    let x = there[k];
                    (!right.accepts(k, x)).then(|| format!("{at:?} is {x:e} and the right number is {:e}, within {:e}", shown(&right.numbers[k]), right.errors[k].error))
                });
                (judged, places.len() - judged, refuses, wrong)
            });
            for (&id, (count, others, refuses, wrong)) in tables.iter().zip(wrong) {
                judged += count;
                open += others;
                refused.extend(refuses.then_some(id));
                if let Some(wrong) = wrong {
                    faults.entry(self.line(id)).or_insert(format!("token {done}, {id:?}: {wrong}"));
                }
            }
            reference.follow();
        }
        println!("{} tables, {judged} numbers judged, {open} on the edge of a choice and not judged, {} lines with a fault", tables.len(), faults.len());
        let blind: Vec<String> = tables.iter().filter(|x| !refused.contains(x)).map(|x| self.line(*x)).collect();
        let blind = if blind.is_empty() { String::new() } else { format!("nothing wrong is refused in {blind:?}\n") };
        assert!(blind.is_empty() && faults.is_empty(), "\n{blind}{}", faults.iter().map(|(line, x)| format!("{line}: {x}")).collect::<Vec<_>>().join("\n"));
        all
    }

    fn line(&self, id: Id) -> String {
        let at = self.p.place(id);
        format!("{}:{}", at.file, at.line)
    }
}

/// The texts of several people follow each other in the memory of the hardware. This puts each one at its place, with NaN
/// where nobody wrote.
fn spread(found: &[f64], sizes: &[u64], texts: &[u64]) -> Vec<f64> {
    let row = sizes[2..].iter().product::<u64>() as usize;
    let mut found = found.chunks(row);
    let places = (0..sizes[0]).flat_map(|person| (0..sizes[1]).map(move |rank| (person, rank)));
    let all = places.flat_map(|(person, rank)| if rank < texts[person as usize] { found.next().unwrap().to_vec() } else { vec![f64::NAN; row] }).collect();
    assert!(found.next().is_none(), "there are more rows than people wrote");
    all
}

/// The place of the number x of a table.
fn place(mut x: u64, sizes: &[u64]) -> Vec<u64> {
    let mut at = vec![0; sizes.len()];
    for (at, size) in at.iter_mut().zip(sizes).rev() {
        (*at, x) = (x % size, x / size);
    }
    at
}

#[repr(C)]
struct Weights {
    numbers: Let,
    format: c_int,
    width: c_int,
}
#[repr(C)]
struct Qwen4Sizes {
    all: [c_int; 25],
    turns: f64,
    floor: f64,
}
type Find = extern "C" fn(*mut c_void, *const c_char, c_int) -> Weights;
unsafe extern "C" {
    fn qwen4_model(sizes: *const Qwen4Sizes, find: Find, from: *mut c_void, tokens: Let, words: Let, features: Let) -> Let;
}

/// The small model with its weights where the file of the real one has them.
extern "C" fn qwen4_weights(from: *mut c_void, name: *const c_char, layer: c_int) -> Weights {
    let (files, constants) = unsafe { &mut *from.cast::<(&Files, &mut Constants)>() };
    let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
    let own = |x: &str| files.get(&if name.starts_with("blk") { format!("l{layer}_{x}") } else { x.to_owned() });
    let stream = |x: &str, s: usize| own(&format!("{x}_{s}"));
    // The file puts first a head of values for each head of keys, then the others. Here those of one head of keys follow
    // each other.
    let head = |h: usize| h % 2 * 2 + h / 2;
    let value = |place: usize| head(place / 32) * 32 + place % 32;
    let mixed = |m: usize| if m < 64 { m } else { 64 + value(m - 64) };
    let read = |x: &str| ["read", "seen"][x.contains("ffn") as usize];
    // The rows, the numbers of a row, and each number.
    let (rows, width, number): (usize, usize, Box<dyn Fn(usize, usize) -> f32>) = match name.trim_start_matches("blk.%d.") {
        "token_embd.weight" => (64, 32, Box::new(|r, n| files.get("table").at(r, n))),
        "output.weight" => (64, 32, Box::new(|r, n| files.get("to_scores").at(r, n))),
        "output_hc_norm.weight" => (1, 128, Box::new(|_, n| stream("last_scale", n / 32).at(0, n % 32))),
        "output_hc_down.weight" => (16, 128, Box::new(|r, n| stream("last_down", n / 32).at(r, n % 32))),
        "output_hc_up.weight" => (128, 16, Box::new(|r, i| stream("last_up", r / 32).at(r % 32, i))),
        x @ ("hc_attn_norm.weight" | "hc_ffn_norm.weight") => (1, 128, Box::new(move |_, n| stream(&format!("{}_scale", read(x)), n / 32).at(0, n % 32))),
        x @ ("hc_attn_down_inject.weight" | "hc_ffn_down_inject.weight") => (20, 128, Box::new(move |r, n| if r < 16 { stream(&format!("{}_down", read(x)), n / 32).at(r, n % 32) } else { stream(&format!("{}_inject", read(x)), n / 32).at(r - 16, n % 32) })),
        x @ ("hc_attn_up.weight" | "hc_ffn_up.weight") => (128, 16, Box::new(move |r, i| stream(&format!("{}_up", read(x)), r / 32).at(r % 32, i))),
        "attn_qkv_gate.weight" => (320, 32, Box::new(|r, n| if r < 192 { own("to_all").at(mixed(r), n) } else { own("to_gate").at(value(r - 192), n) })),
        "ssm_beta_alpha.weight" => (8, 32, Box::new(|r, n| own(["to_strength", "to_fading"][r / 4]).at(head(r % 4), n))),
        "ssm_conv1d.weight" => (192, 4, Box::new(|r, k| own("taps").at(k, mixed(r)))),
        "ssm_dt.bias" => (1, 4, Box::new(|_, h| own("bias").at(0, head(h)))),
        "ssm_a" => (1, 4, Box::new(|_, h| -(own("rate").at(0, head(h)) as f64).exp() as f32)),
        "ssm_norm.weight" => (1, 32, Box::new(|_, n| own("scale_heads").at(0, n))),
        "ssm_out.weight" => (32, 128, Box::new(|r, n| own("to_width").at(r, value(n)))),
        "attn_q.weight" => (256, 32, Box::new(|r, n| own("to_all").at(r, n))),
        "attn_q_norm.weight" => (1, 32, Box::new(|_, n| own("scale_queries").at(0, n))),
        "attn_k.weight" => (64, 32, Box::new(|r, n| own("to_keys").at(r, n))),
        "attn_k_norm.weight" => (1, 32, Box::new(|_, n| own("scale_keys").at(0, n))),
        "attn_v.weight" => (64, 32, Box::new(|r, n| own("to_values").at(r, n))),
        "attn_output.weight" => (32, 128, Box::new(|r, n| stream("to_width", n / 64).at(r, n % 64))),
        "indexer.q_proj.weight" => (128, 32, Box::new(|r, n| own("to_search").at(r, n))),
        "indexer.q_norm.weight" => (1, 32, Box::new(|_, n| own("scale_search").at(0, n))),
        "indexer.k_proj.weight" => (32, 32, Box::new(|r, n| own("to_found").at(r, n))),
        "indexer.k_norm.weight" => (1, 32, Box::new(|_, n| own("scale_found").at(0, n))),
        "ffn_gate_inp.weight" => (8, 32, Box::new(|r, n| own("to_notes").at(r, n))),
        "ffn_gate_exps.weight" => (256, 32, Box::new(|r, n| own("first").at(r / 32 * 64 + r % 32, n))),
        "ffn_up_exps.weight" => (256, 32, Box::new(|r, n| own("first").at(r / 32 * 64 + 32 + r % 32, n))),
        "ffn_down_exps.weight" => (256, 32, Box::new(|r, n| own("second").at(r, n))),
        "ffn_gate_shexp.weight" => (32, 32, Box::new(|r, n| own("shared_gate").at(r, n))),
        "ffn_up_shexp.weight" => (32, 32, Box::new(|r, n| own("shared_up").at(r, n))),
        "ffn_down_shexp.weight" => (32, 32, Box::new(|r, n| own("shared_down").at(r, n))),
        "ffn_gate_inp_shexp.weight" => (1, 32, Box::new(|_, n| own("to_open").at(0, n))),
        "ple_value.weight" => (32, 32, Box::new(|r, n| own("to_value").at(r, n))),
        "ple_key.weight" => (128, 32, Box::new(|r, n| stream("to_key", r / 32).at(r % 32, n))),
        "ple_norm_key.weight" => (1, 128, Box::new(|_, n| stream("key_scale", n / 32).at(0, n % 32))),
        "ple_norm_query.weight" => (1, 128, Box::new(|_, n| stream("query_scale", n / 32).at(0, n % 32))),
        "ple_norm_conv.weight" => (1, 128, Box::new(|_, n| stream("far_scale", n / 32).at(0, n % 32))),
        "ple_conv1d.weight" => (128, 4, Box::new(|r, k| stream("far_taps", r / 32).at(k * 3, r % 32))),
        _ => panic!("the model asks for {name}"),
    };
    let numbers = (0..rows * width).map(|k| number(k / width, k % width)).collect();
    Weights { numbers: constants.add(&[rows, width], numbers), format: 0, width: width as c_int }
}

#[test]
fn qwen4() {
    // Width, streams, small, words, layers, every; taps and linear attention; attention; experts; tables of n-grams.
    let all = [32, 4, 16, 64, 2, 2, 4, 2, 4, 16, 32, 4, 2, 32, 8, 4, 32, 4, 4, 8, 2, 32, 0, 4, 3];
    let sizes = Qwen4Sizes { all, turns: 1e7, floor: 1e-6 };
    let model = Model::new(Files::read("qwen4/model_16"), 64, ASKED, |files, constants| unsafe {
        let tokens = header::trognon_at_most_(MOST_TOKENS as u32);
        let words = header::trognon_given_(4, 1, [tokens].as_ptr());
        let features = header::trognon_given_(3, 2, [tokens, header::trognon_number(32.0)].as_ptr());
        let scores = qwen4_model(&sizes, qwen4_weights, (&mut (files, constants) as *mut (&Files, &mut Constants)).cast(), tokens, words, features);
        (scores, vec![("tokens", words), ("l0_features", features)])
    });
    model.check();
}

type TableOf = extern "C" fn(*mut c_void, *const c_char, c_int) -> Let;
unsafe extern "C" {
    fn smollm2_model(find: TableOf, from: *mut c_void, tokens: Let, token: Let, person: Let, position: Let) -> Let;
    fn deepseek_v41_model(find: TableOf, from: *mut c_void, tokens: Let, token: Let, features: Let) -> Let;
}

/// How fast each pair of numbers turns. The files only hold the cosines and the sines of each token, so the angle of the
/// token 1 says it, and those of far tokens give its last digits.
fn speeds(files: &Files, kind: &str) -> Vec<f32> {
    let (cosines, sines) = (files.get(&format!("cosines_{kind}")), files.get(&format!("sines_{kind}")));
    let turn = 2.0 * std::f64::consts::PI;
    let speed = |k: usize| {
        (0..6).map(|x| 1usize << x).fold(0.0, |speed, token| {
            let angle = (sines.at(token, 25 + 2 * k) as f64).atan2(cosines.at(token, 25 + 2 * k) as f64);
            let left = angle - speed * token as f64;
            speed + (left - turn * (left / turn).round()) / token as f64
        }) as f32
    };
    (0..4).map(speed).collect()
}

extern "C" fn deepseek_v41_weights(from: *mut c_void, name: *const c_char, layer: c_int) -> Let {
    let (files, constants) = unsafe { &mut *from.cast::<(&Files, &mut Constants)>() };
    let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
    let own = |x: &str| files.get(&x.replace("%d", &layer.to_string()));
    let part = |x: &str, k: usize| own(&format!("{x}_{k}"));
    // The sizes and each number. The files turn every matrix: a row there is what comes out of a product.
    let (sizes, number): (Vec<usize>, Box<dyn Fn(usize, usize, usize) -> f32>) = match name {
        "table" => (vec![64, 32], Box::new(|_, a, b| own(name).at(a, b))),
        "powers" => (vec![277], Box::new(|_, _, k| 2f64.powi(k as i32 - 149) as f32)),
        "near_speed" | "far_speed" => {
            let all = speeds(files, &name[..name.len() - 6]);
            (vec![4], Box::new(move |_, _, k| all[k]))
        }
        "to_key" => (vec![4, 32, 32], Box::new(|s, a, b| part(name, s).at(b, a))),
        "query_scale" | "key_scale" => (vec![4, 32], Box::new(|_, s, k| part(name, s).at(0, k))),
        "a%d_fn" | "e%d_fn" => (vec![128, 24], Box::new(|_, n, k| part(name, n / 32).at(k, n % 32))),
        "a%d_scale" | "e%d_scale" => (vec![3], Box::new(|_, _, k| own(name).at(0, k * 4))),
        "sinks_%d" => (vec![4], Box::new(|_, _, h| own(name).at(0, h * 36 + 32))),
        "part_%d" => (vec![64, 64], Box::new(|_, c, k| part(name, k / 32).at(k % 32, c))),
        "to_width_%d" => (vec![64, 32], Box::new(|_, k, n| part(name, k / 32).at(n, k % 32))),
        "gate_%d_of_experts" => (vec![8, 32, 32], Box::new(|e, n, i| own("first_%d_of_experts").at(e * 64 + i, n))),
        "up_%d_of_experts" => (vec![8, 32, 32], Box::new(|e, n, i| own("first_%d_of_experts").at(e * 64 + 32 + i, n))),
        "down_%d_of_experts" => (vec![8, 32, 32], Box::new(|e, i, n| own("second_%d_of_experts").at(e * 32 + n, i))),
        "gate_%d_of_all" => (vec![32, 32], Box::new(|_, n, i| own("first_%d_of_all").at(i, n))),
        "up_%d_of_all" => (vec![32, 32], Box::new(|_, n, i| own("first_%d_of_all").at(32 + i, n))),
        "down_%d_of_all" => (vec![32, 32], Box::new(|_, i, n| own("second_%d_of_all").at(n, i))),
        // The others are a row, or a matrix whose sizes the file says.
        _ => {
            let x = own(name);
            let rows = x.all.len() / x.row;
            if rows == 1 { (vec![x.row], Box::new(move |_, _, k| x.at(0, k))) } else { (vec![x.row, rows], Box::new(move |_, a, b| x.at(b, a))) }
        }
    };
    let last = *sizes.last().unwrap();
    let middle = if sizes.len() > 1 { sizes[sizes.len() - 2] } else { 1 };
    let numbers = (0..sizes.iter().product()).map(|k| number(k / last / middle, k / last % middle, k % last)).collect();
    constants.add(&sizes, numbers)
}

extern "C" fn smollm2_weights(from: *mut c_void, name: *const c_char, layer: c_int) -> Let {
    let (files, constants) = unsafe { &mut *from.cast::<(&Files, &mut Constants)>() };
    let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
    let x = files.by_name.get(name).unwrap_or_else(|| files.get(&format!("{name}_{layer}")));
    let rows = x.all.len() / x.row;
    let sizes = if rows == 1 { vec![x.row] } else { vec![rows, x.row] };
    constants.add(&sizes, x.all.clone())
}

#[test]
fn smollm2() {
    let model = Model::new(Files::read("smollm2/model_16"), 64, ASKED, |files, constants| unsafe {
        let tokens = header::trognon_at_most_(MOST_TOKENS as u32);
        let natural = || header::trognon_given_(4, 1, [tokens].as_ptr());
        let (token, person, position) = (natural(), natural(), natural());
        let scores = smollm2_model(smollm2_weights, (&mut (files, constants) as *mut (&Files, &mut Constants)).cast(), tokens, token, person, position);
        (scores, vec![("tokens", token), ("person", person), ("position", position)])
    });
    model.check();
}

#[test]
fn deepseek_v41() {
    // The reference calculates long for one number of this model, and there are many runs.
    let model = Model::new(Files::read("deepseek_v41/model_16"), 64, ASKED / 8, |files, constants| unsafe {
        let tokens = header::trognon_at_most_(MOST_TOKENS as u32);
        let token = header::trognon_given_(4, 1, [tokens].as_ptr());
        let features = header::trognon_given_(3, 2, [tokens, header::trognon_number(32.0)].as_ptr());
        let scores = deepseek_v41_model(deepseek_v41_weights, (&mut (files, constants) as *mut (&Files, &mut Constants)).cast(), tokens, token, features);
        (scores, vec![("tokens", token), ("features", features)])
    });
    model.check();
}
