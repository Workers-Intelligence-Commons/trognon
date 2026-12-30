//! What the description of a kernel says that it calculates is what it is meant to calculate, and a description with a mistake
//! is refused with its line (ADR 0072). Nothing here runs a kernel.

use std::collections::{BTreeMap, HashMap};
use trognon::kernel_selection::assembler::description::{Description, value};
use trognon_user_program::{Format, Id, Set, Step};
use trognon_reference::{
    limit::{Error, Hardware, What},
    run::Reference,
};
use trognon_tests::{
    Random,
    author::{PATIENCE, given, shown},
    kernels::{Agreed, Reaching, agree},
    shared_out,
};

/// Calculates in 32 bits. No hardware runs here, so this only says how far a number can be from the exact one.
struct Float;
impl Hardware for Float {
    fn error(&self, _: What, format: Format, _: f64) -> Error {
        Error { relative: 2f64.powi(1 - format.digits() as i32), absolute: 2f64.powi(-149) }
    }
}

/// The numbers of a table, one row after the other, and its sizes.
type Numbers = (Vec<usize>, Vec<f64>);

fn at(x: &Numbers, places: &[usize]) -> f64 {
    assert!(places.iter().zip(&x.0).all(|(place, size)| place < size), "{places:?} is outside of {:?}", x.0);
    x.1[places.iter().zip(&x.0).fold(0, |all, (place, size)| all * size + place)]
}

fn text(kernel: &str) -> String {
    let file = format!("descriptions/{kernel}/description.toml");
    std::fs::read_to_string(&file).unwrap_or_else(|x| panic!("{file}: {x}"))
}

/// Calculates what the description says, with these sizes and random tables, and compares each number with `right`. It is
/// given the table, the places and the tables that go in.
fn check(kernel: &str, sizes: &[(&str, u32)], also: &[(&str, Vec<f64>)], right: impl Fn(&str, &[usize], &BTreeMap<String, Numbers>) -> f64) {
    let read = Description::read(&text(kernel), kernel).unwrap_or_else(|x| panic!("{x}"));
    let known = sizes.iter().map(|x| (x.0.to_owned(), x.1 as u64)).collect();
    let accepted = read.accepted(&known);
    let values = accepted.first().unwrap_or_else(|| panic!("{kernel} refuses these sizes"));
    let what = read.what(64).unwrap();
    let p = &what.program;
    let mut random = Random(7);
    let mut there: HashMap<Id, Vec<f64>> = what.sizes.iter().map(|(name, &id)| (id, vec![values[name] as f64])).chain([(what.asked.0, vec![0.0]), (what.asked.1, vec![])]).collect();
    let mut tables = BTreeMap::new();
    for (name, &id) in &what.tables {
        let Step::Given { set, .. } = p.step(id) else { unreachable!("a table is given") };
        let sizes: Vec<usize> = read.tables[name].sizes.iter().map(|x| value(x, values).unwrap() as usize).collect();
        let numbers = also.iter().find(|x| x.0 == name).map_or_else(|| given(&mut random, Set::clone(set), sizes.iter().product()).1, |x| x.1.clone());
        there.insert(id, numbers.clone());
        tables.insert(name.clone(), (sizes, numbers));
    }
    let mut compared = 0;
    for result in &what.results {
        let wanted: Vec<Id> = [result.all].into_iter().chain(result.at.iter().copied()).collect();
        let found = Reference::new(p, &Float, PATIENCE, HashMap::new()).run(&there, &wanted).unwrap();
        for k in 0..found[0].numbers.len() {
            let places: Vec<usize> = found[1..].iter().map(|x| shown(&x.numbers[k]) as usize).collect();
            let expected = right(&result.table, &places, &tables);
            assert!(found[0].accepts(k, expected), "{kernel}, {} at {places:?}: {} and not {expected}", result.table, shown(&found[0].numbers[k]));
            compared += 1;
        }
    }
    assert!(compared > 0, "{kernel} gives nothing");
}

#[test]
fn a_product_of_matrices() {
    let sizes = [("rows", 6), ("right_rows", 15), ("columns", 5), ("terms", 7), ("together", 2)];
    // Rows that are not a multiple of 4, 16 or 32 leave one height, with each of the three widths.
    let read = Description::read(&text("matrix_product"), "matrix_product").unwrap();
    let accepted = read.accepted(&sizes.iter().map(|x| (x.0.to_owned(), x.1 as u64)).collect());
    assert_eq!(accepted.iter().map(|x| (x["height"], x["width"], x["tiles_across"])).collect::<Vec<_>>(), [(1, 16, 1), (1, 64, 1), (1, 256, 1)]);
    check("matrix_product", &sizes, &[], |_, p, t| (0..7).map(|k| at(&t["left"], &[p[0], k]) * at(&t["right"], &[p[0] / 2 * 5 + p[1], k])).sum());
}

#[test]
fn a_norm_in_parts() {
    check("rms_norm", &[("rows", 3), ("width", 8), ("part", 4)], &[("small", vec![0.5])], |_, p, t| {
        let (row, place) = (p[0], p[1]);
        let mean = (0..4).map(|k| at(&t["input"], &[row, place / 4 * 4 + k]).powi(2)).sum::<f64>() / 4.0;
        at(&t["input"], &[row, place]) / (mean + 0.5).sqrt() * at(&t["scale"], &[place])
    });
}

#[test]
fn a_convolution_with_the_rows_that_it_keeps() {
    check("short_convolution", &[("rows", 2), ("width", 3), ("taps", 4)], &[], |table, p, t| {
        // The rows that were kept, then the new ones.
        let row = |k: usize, c: usize| if k < 3 { at(&t["before"], &[k, c]) } else { at(&t["input"], &[k - 3, c]) };
        if table == "before" { row(2 + p[0], p[1]) } else { (0..4).map(|k| at(&t["weight"], &[k, p[1]]) * row(p[0] + k, p[1])).sum() }
    });
}

#[test]
fn the_places_of_the_largest() {
    check("choose", &[("rows", 3), ("width", 6), ("count_wanted", 2)], &[("among", vec![6.0, 4.0, 9.0])], |_, p, t| {
        let among = (at(&t["among"], &[p[0]]) as usize).min(6);
        let mut order: Vec<usize> = (0..among).collect();
        order.sort_by(|&a, &b| at(&t["input"], &[p[0], b]).total_cmp(&at(&t["input"], &[p[0], a])).then(a.cmp(&b)));
        order.truncate(2);
        order.sort_unstable();
        order[p[1]] as f64
    });
}

/// What a kernel calculates and how it does it are written apart, so each one shows the mistakes of the other (ADR 0073).
#[test]
fn both_parts_of_a_description_agree() {
    let mut wrong = vec![];
    for folder in std::fs::read_dir("descriptions").unwrap() {
        let kernel = folder.unwrap().file_name().into_string().unwrap();
        let start = std::time::Instant::now();
        let read = match Description::read(&text(&kernel), &kernel) {
            Ok(x) => x,
            Err(x) => {
                wrong.push(format!("{kernel}: {x}"));
                continue;
            }
        };
        let Agreed { faults, cases } = agree(&read, 0, Reaching::Usual);
        println!("{kernel}: {} cases, {:.1} s", cases.len(), start.elapsed().as_secs_f64());
        wrong.extend(faults.into_iter().map(|x| format!("{kernel}: {x}")));
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

const ADDED_BY_CREWS: &str = r#"
kernel = "added_by_crews"
before = [
    ["size", "tokens"],
    ["size", "rows"],
    ["take", "numbers", "real_32", "rows", 4],
    ["take", "is_chosen", "natural", "tokens", "rows"],
    ["give", "result", "real_32", "tokens"],
    ["shared", "found", "real", 2],
    ["own", "sum", "real"],
    ["groups", "token", "tokens"],
    ["threads", "thread", 8],
]
does = [
    ["zero", "number", 0],
    ["lane", "remainder", "thread", 4],
    ["crew", "quotient", "thread", 4],
    ["store", "sum", "zero"],
    ["repeat", "row", "crew", "rows", 2],
    ["chosen", "read", "is_chosen", "token", "row"],
    ["is_read", "less", 0, "chosen"],
    ["if", "is_read"],
    ["mine", "read", "numbers", "row", "lane"],
    ["all", "add_together_alone", "mine", 4],
    ["before_it", "load", "sum"],
    ["with_it", "add", "before_it", "all"],
    ["store", "sum", "with_it"],
    ["end"],
    ["end"],
    ["is_first", "same", "lane", 0],
    ["if", "is_first"],
    ["of_crew", "load", "sum"],
    ["store", "found", "crew", "of_crew"],
    ["end"],
    ["wait"],
    ["is_one", "same", "thread", 0],
    ["if", "is_one"],
    ["a", "load", "found", 0],
    ["b", "load", "found", 1],
    ["both", "add", "a", "b"],
    ["write", "result", "token", "both"],
    ["end"],
]
what = [
    ["each", "t", "tokens"],
    ["zero", "number", 0],
    ["recursion", "sum", "r", "rows"],
    ["first", "sum", "zero"],
    ["before_it", "before", "sum"],
    ["recursion", "row", "k", 4],
    ["first", "row", "zero"],
    ["so_far", "before", "row"],
    ["x", "read", "numbers", "r", "k"],
    ["more", "add", "so_far", "x"],
    ["next", "row", "more"],
    ["end"],
    ["all", "last", "row"],
    ["chosen", "read", "is_chosen", "t", "r"],
    ["term", "choose", "chosen", "all", "zero"],
    ["with_it", "add", "before_it", "term"],
    ["next", "sum", "with_it"],
    ["end"],
    ["total", "last", "sum"],
    ["write", "result", "t", "total"],
]
"#;

/// Threads that add together alone wait for each other, and not for the rest of their group. When one of them does not come, or
/// when the whole group is awaited, the group never ends.
#[test]
fn a_description_says_which_threads_a_sum_waits_for() {
    let faults = |text: &str| agree(&Description::read(text, "added_by_crews").unwrap_or_else(|x| panic!("{x}")), 0, Reaching::Usual).faults;
    let right = faults(ADDED_BY_CREWS);
    assert!(right.is_empty(), "{}", right.join("\n"));
    for (old, new) in [
        (r#"["is_read", "less", 0, "chosen"],"#, r#"["is_read", "less", "lane", "chosen"],"#),
        (r#"["store", "sum", "with_it"],"#, r#"["store", "sum", "with_it"], ["wait"],"#),
        (r#""add_together_alone""#, r#""add_together""#),
    ] {
        assert_eq!(ADDED_BY_CREWS.matches(old).count(), 1, "{old}");
        let found = faults(&ADDED_BY_CREWS.replace(old, new));
        assert!(found.iter().any(|x| x.contains("the others are awaited")), "{new}: {found:?}");
    }
    // With one crew in each group, nobody is ever elsewhere. Nothing would then show whether the code waits for the whole group.
    let one_crew = [
        (r#"["threads", "thread", 8],"#, r#"["threads", "thread", 4],"#),
        (r#"["repeat", "row", "crew", "rows", 2],"#, r#"["repeat", "row", "crew", "rows", 1],"#),
        (r#"["b", "load", "found", 1],"#, r#"["b", "number", 0],"#),
    ];
    let one_crew = one_crew.iter().fold(ADDED_BY_CREWS.to_owned(), |text, (old, new)| {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text.replace(old, new)
    });
    let found = faults(&one_crew);
    assert!(found.len() == 1 && found[0].contains("leaves a thread elsewhere"), "{found:?}");
    let found = faults(&one_crew.replace("add_together_alone", "add_together"));
    assert!(found.is_empty(), "{found:?}");
}

/// Mistakes that no case shows. The first two need a rare case: a number chosen after the first 64, and −0 beside 0. The
/// third one changes the result only when the exponential of a number is too large for 32 bits.
const NOT_SEEN: [&str; 3] = [
    r#"["x100", "load", "before"],"#,
    r#"["store", "order", 0],"#,
    r#"["x34", "add", "i", "i"],"#,
];

/// Each kernel with one word of how it calculates in the place of another one, chosen at random (ADR 0073).
#[test]
fn a_mistake_in_how_a_kernel_calculates_is_seen() {
    let mut random = Random(3);
    let (mut refused, mut seen, mut left) = (0, 0, vec![]);
    for kernel in ["matrix_product", "short_convolution", "linear_attention", "choose", "mix", "attention", "chosen_lines", "packed_digits", "stretched"] {
        let text = text(kernel);
        let lines: Vec<&str> = text.lines().collect();
        let first = lines.iter().position(|x| *x == "does = [").unwrap() + 1;
        let last = lines.iter().position(|x| *x == "what = [").unwrap() - 1;
        let words: Vec<&str> = lines[first..last].iter().flat_map(|x| x.split('"').skip(1).step_by(2)).collect();
        let mut tried = 0;
        // This one has many settings, so each try is long.
        while tried < if kernel == "matrix_product" { 3 } else { 12 } {
            let k = first + random.below((last - first) as u32) as usize;
            let mut parts: Vec<&str> = lines[k].split('"').collect();
            let j = 1 + 2 * random.below(parts.len() as u32 / 2) as usize;
            let old = std::mem::replace(&mut parts[j], words[random.below(words.len() as u32) as usize]);
            if old == parts[j] {
                continue;
            }
            let new = parts.join("\"");
            let text = [&lines[..k], &[&new], &lines[k + 1..]].concat().join("\n");
            match Description::read(&text, kernel) {
                Err(_) => refused += 1,
                Ok(read) if { tried += 1; agree(&read, 0, Reaching::Usual).faults.is_empty() } => if !NOT_SEEN.contains(&new.trim()) { left.push(format!("{kernel}:{}: {} -> {}", k + 1, lines[k].trim(), new.trim())) },
                Ok(_) => seen += 1,
            }
        }
    }
    println!("{refused} refused by the reader, {seen} by the results");
    assert!(left.is_empty(), "not seen:\n{}", left.join("\n"));
}

/// Every word of what a kernel calculates in the place of every other one, and every line left out or there twice. The
/// reader has to answer each time, and a refusal names a line of the file.
#[test]
fn a_mistake_never_stops_the_reader() {
    for kernel in ["matrix_product", "short_convolution"] {
        let text = text(kernel);
        let lines: Vec<&str> = text.lines().collect();
        let words: Vec<&str> = {
            let mut all: Vec<&str> = text.split(['"', '[', ']', ',', ' ', '\n']).filter(|x| !x.is_empty() && *x != "=").collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        let found = shared_out(0..lines.len() as u64, |k| {
            let k = k as usize;
            let mut found = [0, 0];
            let mut read = |new: &[&str]| match Description::read(&[&lines[..k], new, &lines[k + 1..]].concat().join("\n"), kernel) {
                Ok(_) => found[1] += 1,
                Err(x) => {
                    assert!((1..=lines.len() + 2).contains(&x.line) && !x.why.is_empty(), "{x}");
                    found[0] += 1;
                }
            };
            read(&[]);
            read(&[lines[k], lines[k]]);
            let parts: Vec<&str> = lines[k].split('"').collect();
            for j in (1..parts.len()).step_by(2) {
                for word in words.iter().filter(|x| **x != parts[j]) {
                    let mut parts = parts.clone();
                    parts[j] = word;
                    read(&[&parts.join("\"")]);
                }
            }
            found
        });
        let [refused, accepted] = [0, 1].map(|k| found.iter().map(|x| x[k]).sum::<u32>());
        println!("{kernel}: {refused} mistakes refused, {accepted} accepted");
    }
}
