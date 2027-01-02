//! What the description of a kernel says that it calculates is what it is meant to calculate, and a description with a mistake
//! is refused with its line (ADR 0075). Nothing here runs a kernel.

use std::collections::{BTreeMap, HashMap};
use trognon::kernel_selection::kernel_descriptions::{Description, sizes::size};
use trognon::hardware::groups::check_needs;
use trognon_user_program::{Format, Id, Set, Step};
use trognon_reference::{
    limit::{Error, Hardware, What},
    run::Reference,
};
use trognon_tests::{
    Random,
    author::{PATIENCE, given, shown},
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
    let file = format!("descriptions/{kernel}/description.lisp");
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
        let sizes: Vec<usize> = read.tables[name].sizes.iter().map(|x| size(x, values).unwrap() as usize).collect();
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
    assert_eq!(accepted.iter().map(|x| (x["height"], x["width"])).collect::<Vec<_>>(), [(1, 16), (1, 64), (1, 256)]);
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

/// The hardware of this project understands what each of them needs, and refuses with its line a word that it does not know.
#[test]
fn the_hardware_reads_what_a_kernel_needs() {
    let refused = |text: &str| check_needs(&Description::read(text, "one").unwrap_or_else(|x| panic!("{x}"))).err();
    for folder in std::fs::read_dir("descriptions").unwrap() {
        let kernel = folder.unwrap().file_name().into_string().unwrap();
        assert_eq!(refused(&text(&kernel)), None, "{kernel}");
    }
    let right = "(kernel\n(setting s 2 4)\n(sizes n)\n(groups n)\n(threads 64)\n(take x real_32 n)\n(give y real_32 (for (i n) (x i))))";
    assert_eq!(refused(right), None);
    for (old, new, line) in [
        ("(groups n)", "(groups n) (bolts 3)", 4),
        ("(groups n)", "(groups)", 4),
        ("(groups n)", "(groups n n n n)", 4),
        ("(groups n)", "(groups m)", 4),
        ("(groups n)", "", 1),
        ("(threads 64)", "", 1),
        ("(threads 64)", "(threads 0)", 5),
        ("(threads 64)", "(threads s)", 5),
        ("(threads 64)", "(threads 64) (threads 32)", 5),
        // The code says how much memory its threads share before any size is known.
        ("(threads 64)", "(threads 64) (shared_bytes n)", 5),
    ] {
        assert_eq!(refused(&right.replace(old, new)).map(|x| x.line), Some(line), "{new}");
    }
}

/// Each of these is refused, on its line.
#[test]
fn a_description_with_a_mistake_is_refused_with_its_line() {
    let right = "(kernel\n(setting s 2 4)\n(sizes n m)\n(accept (< n m))\n(take x real_32 n m)\n(give y real_32\n(for (i n)\n(sum (k m) (x i k)))))";
    Description::read(right, "one").unwrap();
    for (old, new, line) in [
        // Any word that is not an operation of the base.
        ("(x i k)", "(max (x i k) 0)", 8),
        ("(x i k)", "(remainder i k)", 8),
        ("(x i k)", "(< (x i k))", 8),
        ("(x i k)", "(x i)", 8),
        ("(x i k)", "(x i j)", 8),
        ("(x i k)", "x", 8),
        ("(x i k)", "(* s (x i k))", 8),
        ("(x i k)", "(y i)", 8),
        ("(sum (k m) (x i k))", "(sum (i m) (x i i))", 8),
        ("(sum (k m) (x i k))", "(let (z i) (sum (k m) (x i k)))", 8),
        ("(sum (k m) (x i k))", "1", 7),
        ("(for (i n)", "(for (i (exp n))", 7),
        ("(for (i n)", "(for (i s)", 7),
        ("(accept (< n m))", "(accept (< n (log m)))", 4),
        ("(accept (< n m))", "(accept (< n 0.5))", 4),
        ("(accept (< n m))", "(accept (< n x))", 4),
        ("(take x real_32 n m)", "(take x real_31 n m)", 5),
        ("(take x real_32 n m)", "(take x real_32 n m) (take z natural n)", 5),
        ("(setting s 2 4)", "(setting s 2 2)", 2),
        ("(sizes n m)", "(sizes n m n)", 3),
        ("(sizes n m)", "(sizes n m))", 4),
        ("(sizes n m)", "(sizes n m sum)", 3),
    ] {
        assert_eq!(right.matches(old).count(), 1, "{old}");
        let found = Description::read(&right.replace(old, new), "one");
        assert_eq!(found.as_ref().err().map(|x| x.line), Some(line), "{new}: {:?}", found.err());
    }
}

/// Every word of what a kernel calculates in the place of every other one, and every line left out or there twice. The
/// reader has to answer each time, and a refusal names a line of the file.
#[test]
fn a_mistake_never_stops_the_reader() {
    for kernel in ["matrix_product", "short_convolution"] {
        let text = text(kernel);
        let lines: Vec<&str> = text.lines().collect();
        let words: Vec<&str> = {
            let mut all: Vec<&str> = text.split(['(', ')', ' ', '\n']).filter(|x| !x.is_empty()).collect();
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
            // Where each word of the line begins and ends.
            let is_end = |c: char| ['(', ')', ' '].contains(&c);
            let mut from = 0;
            for part in lines[k].split_inclusive(is_end) {
                let old = part.trim_end_matches(is_end);
                for word in words.iter().filter(|x| !old.is_empty() && **x != old) {
                    read(&[&format!("{}{word}{}", &lines[k][..from], &lines[k][from + old.len()..])]);
                }
                from += part.len();
            }
            found
        });
        let [refused, accepted] = [0, 1].map(|k| found.iter().map(|x| x[k]).sum::<u32>());
        println!("{kernel}: {refused} mistakes refused, {accepted} accepted");
    }
}
