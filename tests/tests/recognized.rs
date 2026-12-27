//! A kernel is found in the maths that a person wrote, whatever the way they wrote it (ADR 0060).

use std::collections::HashMap;
use trognon::runtime::assembler::{
    description::{self, Description, Values},
    parts,
};
use trognon::runtime::ir::{
    place::{More, Placed, Search, Wanted},
    rules::rules,
};
use trognon::runtime::plan::kernels::{Known, MOST};
use trognon_program::{Format, Id, One, Program, Set, Step, Two, Writing};
use trognon_reference::run::{Given, Reference};
use trognon_tests::{
    Random,
    author::{PATIENCE, shown},
    kernels::Float,
    products::{PRODUCTS, end, product, sum, times},
    shared_out,
};

const REAL: Set = Set::Real(Format::Real32);

/// What Trognon knows of a kernel, from its description alone.
fn known(name: &str) -> Known {
    let text = std::fs::read_to_string(format!("{}/descriptions/{name}/description.toml", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Known::new(Description::read(&text, name).unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"))
}

/// How many ways this kernel can give this value.
fn fits(kernel: &Known, program: &Program, value: Id, free: &[Id]) -> usize {
    fits_all(kernel, program, &[(value, free)]).1
}
/// In how many ways the kernel is equal to these values together, and how many of them have their tables. In each of those, the description of
/// the kernel, calculated by the reference, gives the values of the program.
fn fits_all(kernel: &Known, program: &Program, values: &[(Id, &[Id])]) -> (usize, usize) {
    let wanted = || values.iter().map(|x| Wanted { value: x.0, along: x.1 }).collect();
    let mut search = Search::new(program, wanted(), &rules(), MOST);
    let mut more = More::new(program);
    let (mut found, mut count) = (vec![], 0);
    for guide in &kernel.guides {
        count += search.fits(guide).len();
        found.extend(kernel.with(|of| search.places(of, guide, &mut more)));
    }
    let program = more.writing.end().unwrap_or_else(|x| panic!("{x:?}"));
    println!("{}: {count} fits, {} with their tables", kernel.of.kernel, found.len());
    for placed in &found {
        judge(kernel, &program, values, placed);
    }
    (count, found.len())
}

/// Numbers for each table that the run gives. The naturals are places, so they stay under every size.
fn invented(p: &Program, sizes: &HashMap<Id, f64>) -> Given {
    let mut random = Random(7);
    let mut given: Given = sizes.iter().map(|(id, x)| (*id, vec![*x])).collect();
    for id in p.ids() {
        if let Step::Given { set, sizes: all } = p.step(id) {
            let count: f64 = all.iter().map(|x| if let Step::Number(x) = p.step(*x) { *x } else { sizes[x] }).product();
            let number = |random: &mut Random| if *set == Set::Natural { random.below(2) as f64 } else { random.below(33) as f64 / 16.0 - 1.0 };
            given.insert(id, (0..count as u64).map(|_| number(&mut random)).collect());
        }
    }
    given
}

fn judge(kernel: &Known, p: &Program, values: &[(Id, &[Id])], placed: &Placed) {
    let what = &kernel.what;
    let sizes = p.ids().filter_map(|id| if let Step::AtMost(x) = p.step(id) { Some((id, *x as f64)) } else { None }).collect();
    let given = invented(p, &sizes);
    // In 32 bits, so that the limit of the reference is far larger than what the rounding of a table to an f64 changes.
    let tables = |p: &Program, given: &Given, wanted: &[Id]| Reference::new(p, &Float, PATIENCE, HashMap::new()).run(given, wanted).unwrap_or_else(|x| panic!("{}: {x:?} in {placed:?}", kernel.of.kernel));
    let run = |p: &Program, given: &Given, wanted: &[Id]| -> Vec<Vec<f64>> { tables(p, given, wanted).iter().map(|x| x.numbers.iter().map(shown).collect()).collect() };
    let number = |id: Id| parts::size(p, id, &sizes.iter().map(|(id, x)| (*id, *x as u32)).collect()).expect("the sizes are given") as u64;
    assert!(placed.same.iter().all(|(a, b)| number(*a) == number(*b)), "{}: the sizes of this program are not those of the kernel", kernel.of.kernel);
    let mine: Values = what.sizes.iter().filter_map(|(name, id)| Some((name.clone(), number(*placed.sizes.get(id)?)))).collect();
    let all = kernel.of.accepted(&mine).into_iter().next().unwrap_or_else(|| panic!("{} refuses {mine:?}", kernel.of.kernel));
    assert!(mine.iter().all(|(name, x)| all[name] == *x));
    for (size, table) in &placed.at_least {
        let all = given.get(table).cloned().unwrap_or_else(|| run(p, &given, &[*table]).remove(0));
        assert!(all.iter().all(|x| *x <= number(*size) as f64), "{}: a size is too small", kernel.of.kernel);
    }
    let mut theirs: Given = what.sizes.iter().map(|(name, id)| (*id, vec![all[name] as f64])).collect();
    for id in what.tables.values() {
        let table = placed.tables[id];
        theirs.insert(*id, given.get(&table).cloned().unwrap_or_else(|| run(p, &given, &[table]).remove(0)));
    }
    theirs.insert(what.asked.0, vec![1.0]);
    theirs.insert(what.asked.1, vec![0.0; what.each.len()]);
    for ((value, along), gives) in values.iter().zip(&what.results) {
        let table = p.ids().find(|x| matches!(p.step(*x), Step::ForAll { value: v, indices } if v == value && indices == along)).expect("the program ends with it");
        let right = tables(p, &given, &[table]).remove(0);
        let wanted: Vec<Id> = [gives.all].into_iter().chain(gives.at.iter().copied()).collect();
        let found = run(&what.program, &theirs, &wanted);
        let long: Vec<u64> = kernel.of.tables[&gives.table].sizes.iter().map(|x| description::value(x, &all).unwrap()).collect();
        assert_eq!(found[0].len(), right.numbers.len(), "{}: {}", kernel.of.kernel, gives.table);
        for k in 0..found[0].len() {
            let rank = found[1..].iter().zip(&long).fold(0, |all, (at, size)| all * size + at[k] as u64) as usize;
            assert!(right.accepts(rank, found[0][k]), "{}: {} at {rank} is {} and the program gives {}", kernel.of.kernel, gives.table, found[0][k], shown(&right.numbers[rank]));
        }
    }
}

/// The same program with one detail that is another one: an operation, the side of a number, an index or where a sum starts. None
/// when this detail cannot change.
fn changed(p: &Program, which: usize, random: &mut Random) -> Option<(Program, HashMap<Id, Id>)> {
    let mut w = Writing::new();
    let mut all: HashMap<Id, Id> = HashMap::new();
    let limits: Vec<(Id, Id)> = p.ids().filter_map(|x| if let Step::Index { limit } = p.step(x) { Some((x, *limit)) } else { None }).collect();
    let mut is_changed = false;
    for id in p.ids() {
        let is_here = id.at() == which;
        let new = match p.step(id) {
            Step::Number(x) if is_here && *x == 0.0 => w.number(1.0),
            Step::Number(x) => w.number(*x),
            Step::Given { set, sizes } => w.given(*set, &sizes.iter().map(|x| all[x]).collect::<Vec<_>>()),
            Step::Index { limit } => w.within(all[limit]),
            Step::Before { index, start, .. } => w.before(all[index], all[start]),
            Step::Last { before } => {
                let Step::Before { next: Some(next), .. } = p.step(*before) else { unreachable!("the program is right") };
                w.next(all[before], all[next]);
                w.last(all[before])
            }
            Step::One(what, a) => {
                let what = if is_here { [One::Exp, One::Sin, One::Cos, One::Floor][random.below(4) as usize] } else { *what };
                w.one(what, all[a])
            }
            Step::Two(what, a, b) if is_here => {
                let other = [Two::Add, Two::Subtract, Two::Multiply, Two::Less][random.below(4) as usize];
                if random.below(2) == 0 { w.two(*what, all[b], all[a]) } else { w.two(other, all[a], all[b]) }
            }
            Step::Two(what, a, b) => w.two(*what, all[a], all[b]),
            Step::If { condition, yes, no } if is_here => w.choose(all[condition], all[no], all[yes]),
            Step::If { condition, yes, no } => w.choose(all[condition], all[yes], all[no]),
            Step::At { table, places } => {
                let mut places: Vec<Id> = places.iter().map(|x| all[x]).collect();
                if is_here {
                    // An index that is already used where this number is, so that the program stays right.
                    let known: Vec<Id> = limits.iter().filter(|x| p.known(id).free.contains(&x.0)).map(|x| all[&x.0]).collect();
                    let (k, to) = (random.below(places.len() as u32) as usize, random.below(known.len().max(1) as u32) as usize);
                    places[k] = *known.get(to)?;
                }
                w.read(all[table], &places)
            }
            Step::ForAll { value, indices } => w.for_all(all[value], &indices.iter().map(|x| all[x]).collect::<Vec<_>>()),
            _ => return None,
        };
        is_changed |= is_here && !matches!(p.step(id), Step::Given { .. } | Step::Index { .. } | Step::Before { .. } | Step::Last { .. } | Step::ForAll { .. }) && !matches!(p.step(id), Step::Number(x) if *x != 0.0);
        all.insert(id, new);
    }
    is_changed.then_some(())?;
    // A program that lost an index, or that is wrong, says nothing of the kernel.
    Some((w.end().ok()?, all))
}

/// Whatever detail changes, a kernel takes the place of a part only when it gives the numbers of this part: the reference compares
/// both each time.
#[test]
fn a_program_with_one_detail_changed_keeps_its_meaning() {
    let mut programs: Vec<(&str, Program, Id, [Id; 2])> = (0..PRODUCTS.len()).map(|way| product(way, [5.0, 5.0])).map(|(p, value, free)| ("matrix_product", p, value, free)).collect();
    let ((p, value, free), (q, other, ends)) = (norm(|t, _| t), attention(false));
    programs.extend([("rms_norm", p, value, free), ("attention", q, other, ends)]);
    let all: Vec<(usize, usize)> = programs.iter().enumerate().flat_map(|(k, x)| (0..x.1.steps().len()).map(move |which| (k, which))).collect();
    let ends = shared_out(0..all.len() as u64, |n| {
        let (k, which) = all[n as usize];
        let (kernel, p, value, free) = &programs[k];
        let (kernel, mut random) = (known(kernel), Random(n + 11));
        let (mut tried, mut found) = (0, 0);
        for _ in 0..3 {
            let Some((new, all)) = changed(p, which, &mut random) else { continue };
            let free = free.map(|x| all[&x]);
            if new.known(all[value]).free.iter().any(|x| !free.contains(x)) {
                continue;
            }
            // A change can make a program that the reference refuses, such as one with a length below 0.
            let table = new.ids().find(|x| matches!(new.step(*x), Step::ForAll { value: v, indices } if *v == all[value] && *indices == free));
            let given = invented(&new, &HashMap::new());
            if table.is_none_or(|x| Reference::new(&new, &Float, PATIENCE, HashMap::new()).run(&given, &[x]).is_err()) {
                continue;
            }
            tried += 1;
            found += (fits(&kernel, &new, all[value], &free) > 0) as usize;
        }
        (tried, found)
    });
    let (tried, found) = ends.iter().fold((0, 0), |all, x| (all.0 + x.0, all.1 + x.1));
    println!("{tried} programs with one detail changed, and a kernel gives {found} of them");
    // Some changes keep the meaning or only change a table that the kernel reads, and the others do not.
    assert!(found > 0 && found < tried, "{found} of {tried}");
}

/// There are more equal ways to write this sum than anything can hold, so the search stops before it saw them all.
#[test]
fn a_program_with_too_many_equal_ways_ends() {
    let mut w = Writing::new();
    let size = w.number(5.0);
    let [a, b] = [(); 2].map(|_| w.given(REAL, &[size, size]));
    let [i, j, k] = [(); 3].map(|_| w.within(size));
    let mut value = sum(&mut w, k, |w| {
        let (x, y) = (w.read(a, &[i, k]), w.read(b, &[j, k]));
        times(w, x, y)
    });
    for n in 0..60 {
        let place = w.number((n % 5) as f64);
        let (x, y) = (w.read(a, &[i, place]), w.read(b, &[j, place]));
        let more = if n % 3 == 0 { times(&mut w, x, y) } else { w.two(Two::Add, y, x) };
        value = w.two(Two::Add, more, value);
    }
    let program = end(w, value, &[i, j]);
    for kernel in ["matrix_product", "attention", "rms_norm", "choose"] {
        fits(&known(kernel), &program, value, &[i, j]);
    }
}

#[test]
fn a_matrix_product_is_found_however_it_is_written() {
    let kernel = known("matrix_product");
    for (way, (name, _)) in PRODUCTS.iter().enumerate() {
        let (program, value, free) = product(way, [6.0, 5.0]);
        let (equal, placed) = fits_all(&kernel, &program, &[(value, &free)]);
        assert!(equal > 0, "not found: {name}");
        // The kernel would need a table of 1 ÷ exp(b), and nobody wrote it (ADR 0060).
        assert_eq!(placed > 0, *name != "divided by an exponential", "{name}");
    }
}

/// Each of them turns over k with the same two tables, and is no sum of products, wherever the tables of the kernel sit.
#[test]
fn what_is_not_a_matrix_product_is_not_taken_for_one() {
    let kernel = known("matrix_product");
    let others: [(&str, f64, fn(&mut Writing, Id, Id, Id) -> Id); 4] = [
        ("the largest", 0.0, |w, before, x, y| {
            let x = times(w, x, y);
            let is_larger = w.two(Two::Less, before, x);
            w.choose(is_larger, x, before)
        }),
        ("a product of products", 1.0, |w, before, x, y| {
            let x = times(w, x, y);
            times(w, before, x)
        }),
        ("a sum that fades", 0.0, |w, before, x, y| {
            let before = times(w, before, x);
            w.two(Two::Add, before, y)
        }),
        ("a sum that starts at 1", 1.0, |w, before, x, y| {
            let x = times(w, x, y);
            w.two(Two::Add, before, x)
        }),
    ];
    for (name, start, next) in others {
        let mut w = Writing::new();
        let size = w.number(6.0);
        let [a, b] = [(); 2].map(|_| w.given(REAL, &[size, size]));
        let [i, j, k] = [(); 3].map(|_| w.within(size));
        let start = w.number(start);
        let before = w.before(k, start);
        let (x, y) = (w.read(a, &[i, k]), w.read(b, &[j, k]));
        let value = next(&mut w, before, x, y);
        w.next(before, value);
        let value = w.last(before);
        let program = end(w, value, &[i, j]);
        assert_eq!(fits(&kernel, &program, value, &[i, j]), 0, "{name}");
    }
}

/// x(t, n) ÷ √(the mean of the squares of a row + 1/1024) × scale(n). `row` gives the row of the second factor.
fn norm(row: fn(Id, Id) -> Id) -> (Program, Id, [Id; 2]) {
    let mut w = Writing::new();
    let size = w.number(6.0);
    let (x, scale) = (w.given(REAL, &[size, size]), w.given(REAL, &[size]));
    let [t, n, m] = [(); 3].map(|_| w.within(size));
    let squares = sum(&mut w, m, |w| {
        let (a, b) = (w.read(x, &[t, m]), w.read(x, &[row(t, m), m]));
        times(w, a, b)
    });
    let mean = w.two(Two::Divide, squares, size);
    let small = w.number(1.0 / 1024.0);
    let all = w.two(Two::Add, mean, small);
    let (log, half) = (w.one(One::Log, all), w.number(0.5));
    let log = times(&mut w, half, log);
    let root = w.one(One::Exp, log);
    let (read, scale) = (w.read(x, &[t, n]), w.read(scale, &[n]));
    let value = w.two(Two::Divide, read, root);
    let value = times(&mut w, value, scale);
    (end(w, value, &[t, n]), value, [t, n])
}

#[test]
fn a_norm_is_found_and_not_one_that_mixes_rows() {
    let kernel = known("rms_norm");
    let (program, value, free) = norm(|t, _| t);
    assert!(fits(&kernel, &program, value, &free) > 0);
    let (program, value, free) = norm(|_, m| m);
    assert_eq!(fits(&kernel, &program, value, &free), 0);
}

/// Σ over s < limit(t) of exp(score(t, s)) v(s, j) ÷ Σ over s < `other` of exp(score(t, s)), with score(t, s) = Σ q(t, i) k(s, i).
fn attention(has_other_limit: bool) -> (Program, Id, [Id; 2]) {
    let mut w = Writing::new();
    let size = w.number(6.0);
    let [q, k, v] = [(); 3].map(|_| w.given(REAL, &[size, size]));
    let [t, j] = [(); 2].map(|_| w.within(size));
    let one = w.number(1.0);
    let limit = w.two(Two::Add, t, one);
    let weight = |w: &mut Writing, s: Id| {
        let i = w.within(size);
        let score = sum(w, i, |w| {
            let (a, b) = (w.read(q, &[t, i]), w.read(k, &[s, i]));
            times(w, a, b)
        });
        w.one(One::Exp, score)
    };
    let s = w.within(limit);
    let above = sum(&mut w, s, |w| {
        let (a, b) = (weight(w, s), w.read(v, &[s, j]));
        times(w, a, b)
    });
    let l = w.within(if has_other_limit { size } else { limit });
    let below = sum(&mut w, l, |w| weight(w, l));
    let value = w.two(Two::Divide, above, below);
    (end(w, value, &[t, j]), value, [t, j])
}

/// The kernel takes the largest score away from all of them, and the person did not.
#[test]
fn attention_is_found_and_not_with_two_limits() {
    let kernel = known("attention");
    let (program, value, free) = attention(false);
    assert!(fits(&kernel, &program, value, &free) > 0);
    let (program, value, free) = attention(true);
    assert_eq!(fits(&kernel, &program, value, &free), 0);
}

/// Each row is a sum over the rows before it, where the first ones come from what an earlier run kept. The second value is
/// what is kept for the next run, from the table `kept` or from another one.
fn convolution(goes_back: bool, keeps_another: bool) -> usize {
    let kernel = known("short_convolution");
    let mut w = Writing::new();
    let (tokens, width, three, taps) = (w.at_most(6), w.number(5.0), w.number(3.0), w.number(4.0));
    let (x, weight) = (w.given(REAL, &[tokens, width]), w.given(REAL, &[taps, width]));
    let [kept, other] = [(); 2].map(|_| w.given(REAL, &[three, width]));
    let [t, c, k, j] = [tokens, width, taps, three].map(|x| w.within(x));
    let row = |w: &mut Writing, kept: Id, place: Id| {
        let is_before = w.two(Two::Less, place, three);
        let here = w.two(Two::Subtract, place, three);
        let (a, b) = (w.read(kept, &[place, c]), w.read(x, &[here, c]));
        w.choose(is_before, a, b)
    };
    let value = sum(&mut w, k, |w| {
        let place = w.two(if goes_back { Two::Subtract } else { Two::Add }, t, k);
        let (a, b) = (w.read(weight, &[k, c]), row(w, kept, place));
        times(w, a, b)
    });
    let place = w.two(Two::Add, tokens, j);
    let next = row(&mut w, if keeps_another { other } else { kept }, place);
    w.for_all(value, &[t, c]);
    w.for_all(next, &[j, c]);
    let program = w.end().unwrap_or_else(|x| panic!("{x:?}"));
    fits_all(&kernel, &program, &[(value, &[t, c]), (next, &[j, c])]).1
}

#[test]
fn a_convolution_is_found_with_what_it_keeps() {
    assert!(convolution(false, false) > 0);
    assert_eq!(convolution(true, false), 0, "it goes back");
    assert_eq!(convolution(false, true), 0, "it keeps another table");
}

/// The places of the 3 largest numbers of each row, or of the 3 smallest. The person writes the order as a rank under 3.
fn places_of(are_smallest: bool) -> usize {
    let kernel = known("choose");
    let mut w = Writing::new();
    let (size, three, zero) = (w.number(6.0), w.number(3.0), w.number(0.0));
    let x = w.given(REAL, &[size, size]);
    let [t, j, p, g] = [size, three, size, size].map(|x| w.within(x));
    let is_chosen = |w: &mut Writing, e: Id| {
        let f = w.within(size);
        let rank = sum(w, f, |w| {
            let (a, b) = (w.read(x, &[t, e]), w.read(x, &[t, f]));
            let (is_same, is_first) = (w.two(Two::Equal, a, b), w.two(Two::Less, f, e));
            let is_less = if are_smallest { w.two(Two::Less, b, a) } else { w.two(Two::Less, a, b) };
            w.choose(is_same, is_first, is_less)
        });
        w.two(Two::Less, rank, three)
    };
    let value = sum(&mut w, p, |w| {
        let before = sum(w, g, |w| {
            let (is_before, is_chosen) = (w.two(Two::Less, g, p), is_chosen(w, g));
            w.choose(is_before, is_chosen, zero)
        });
        let (is_this, is_chosen) = (w.two(Two::Equal, before, j), is_chosen(w, p));
        let place = w.choose(is_this, p, zero);
        w.choose(is_chosen, place, zero)
    });
    let program = end(w, value, &[t, j]);
    fits(&kernel, &program, value, &[t, j])
}

#[test]
fn the_places_of_the_largest_are_found() {
    assert!(places_of(false) > 0);
    assert_eq!(places_of(true), 0, "the smallest");
}

/// A state of values by keys fades at each token, then turns twice over corrections. Each one takes away what the state
/// already knows of the key. `is_late` reads the state before the token, and `is_faded` corrects with the state as it was
/// before these corrections.
fn linear_attention(is_late: bool, is_faded: bool) -> usize {
    let kernel = known("linear_attention");
    let mut w = Writing::new();
    let (tokens, size, two) = (w.at_most(6), w.number(5.0), w.number(2.0));
    let q = w.given(REAL, &[tokens, size, size]);
    let [k, v] = [(); 2].map(|_| w.given(REAL, &[tokens, size, two, size]));
    let (keep, strength, old) = (w.given(REAL, &[tokens, size]), w.given(REAL, &[tokens, size, two]), w.given(REAL, &[size, size, size]));
    let [t, h, y, z] = [tokens, size, size, size].map(|x| w.within(x));
    // The state of the head h after this many tokens, at the value y and the key z.
    let state = |w: &mut Writing, count: Id| {
        let (n, c, b) = (w.within(count), w.within(two), w.within(size));
        let start = w.read(old, &[h, y, z]);
        let before = w.before(n, start);
        let kept = w.read(keep, &[n, h]);
        let faded = times(w, kept, before);
        let state = w.before(c, faded);
        let known = sum(w, b, |w| {
            let all = w.for_all(if is_faded { before } else { state }, &[y, z]);
            let (a, b) = (w.read(all, &[y, b]), w.read(k, &[n, h, c, b]));
            times(w, a, b)
        });
        let (value, strength, key) = (w.read(v, &[n, h, c, y]), w.read(strength, &[n, h, c]), w.read(k, &[n, h, c, z]));
        let missing = w.two(Two::Subtract, value, known);
        let missing = times(w, strength, missing);
        let more = times(w, missing, key);
        let next = w.two(Two::Add, state, more);
        w.next(state, next);
        let next = w.last(state);
        w.next(before, next);
        w.last(before)
    };
    let one = w.number(1.0);
    let count = if is_late { t } else { w.two(Two::Add, t, one) };
    let (now, last) = (state(&mut w, count), state(&mut w, tokens));
    let answer = sum(&mut w, z, |w| {
        let query = w.read(q, &[t, h, z]);
        times(w, now, query)
    });
    w.for_all(answer, &[t, h, y]);
    w.for_all(last, &[h, y, z]);
    let program = w.end().unwrap_or_else(|x| panic!("{x:?}"));
    fits_all(&kernel, &program, &[(answer, &[t, h, y]), (last, &[h, y, z])]).1
}

#[test]
fn a_linear_attention_is_found_with_its_state() {
    assert!(linear_attention(false, false) > 0);
    assert_eq!(linear_attention(true, false), 0, "late by one token");
    assert_eq!(linear_attention(false, true), 0, "each correction starts from the same state");
}
