//! A kernel is found in the maths that a person wrote, whatever the way they wrote it (ADR 0060).

use std::collections::HashMap;
use trognon::kernel_selection::kernel_descriptions::{self, Description, Values};
use trognon::kernel_selection::basic_operations::parts;
use trognon::kernel_selection::matching::guide::Guide;
use trognon::kernel_selection::matching::place::{More, Placed, Search, Searches, Wanted};
use trognon::kernel_selection::matching::rules::rules;
use trognon::kernel_selection::fastest_plan::kernels::{Known, MOST};
use trognon_user_program::{Format, Id, Kind, One, Program, Set, Step, Two, Writing};
use trognon_reference::run::{Failure, Given, Reference};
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
    let text = std::fs::read_to_string(format!("{}/descriptions/{name}/description.lisp", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Known::new(Description::read(&text, name).unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"))
}

/// How many ways this kernel can give this value.
fn fits(kernel: &Known, program: &Program, value: Id, free: &[Id]) -> usize {
    fits_all(kernel, program, &[(value, free)]).1
}
/// In how many ways the kernel is equal to these values together, and how many of them have their tables. In each of those, the description of
/// the kernel, calculated by the reference, gives the values of the program.
fn fits_all(kernel: &Known, program: &Program, values: &[(Id, &[Id])]) -> (usize, usize) {
    let wanted = || values.iter().map(|x| Wanted { value: x.0, along: x.1, has_any_order: false }).collect();
    let mut search = Search::new(program, wanted(), &rules(), trognon::kernel_selection::matching::guide::Guide::reach(&kernel.guides, MOST));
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
        let long: Vec<u64> = kernel.of.tables[&gives.table].sizes.iter().map(|x| kernel_descriptions::sizes::size(x, &all).unwrap()).collect();
        assert_eq!(found[0].len(), right.numbers.len(), "{}: {}", kernel.of.kernel, gives.table);
        for k in 0..found[0].len() {
            let rank = found[1..].iter().zip(&long).fold(0, |all, (at, size)| all * size + at[k] as u64) as usize;
            assert!(right.accepts(rank, found[0][k]), "{}: {} at {rank} is {} and the program gives {}", kernel.of.kernel, gives.table, found[0][k], shown(&right.numbers[rank]));
        }
    }
}

/// The same program, where `other` can write a step in another way: it is given what each step before became. None when the program
/// is then wrong.
fn copied(p: &Program, other: &mut dyn FnMut(&mut Writing, &HashMap<Id, Id>, Id) -> Option<Id>) -> Option<(Program, HashMap<Id, Id>)> {
    let mut w = Writing::new();
    let mut all: HashMap<Id, Id> = HashMap::new();
    for id in p.ids() {
        if let Step::Last { before } = p.step(id) {
            let Step::Before { next: Some(next), .. } = p.step(*before) else { unreachable!("the program is right") };
            w.next(all[before], all[next]);
        }
        let new = match (other(&mut w, &all, id), p.step(id)) {
            (Some(new), _) => new,
            (_, Step::Number(x)) => w.number(*x),
            (_, Step::Given { set, sizes }) => w.given(*set, &sizes.iter().map(|x| all[x]).collect::<Vec<_>>()),
            (_, Step::Index { limit }) => w.within(all[limit]),
            (_, Step::Before { index, start, .. }) => w.before(all[index], all[start]),
            (_, Step::Last { before }) => w.last(all[before]),
            (_, Step::One(what, a)) => w.one(*what, all[a]),
            (_, Step::Two(what, a, b)) => w.two(*what, all[a], all[b]),
            (_, Step::If { condition, yes, no }) => w.choose(all[condition], all[yes], all[no]),
            (_, Step::At { table, places }) => w.read(all[table], &places.iter().map(|x| all[x]).collect::<Vec<_>>()),
            (_, Step::ForAll { value, indices }) => w.for_all(all[value], &indices.iter().map(|x| all[x]).collect::<Vec<_>>()),
            _ => return None,
        };
        all.insert(id, new);
    }
    Some((w.end().ok()?, all))
}

/// The same program with one detail that is another one: an operation, the side of a number, an index or where a sum starts. None
/// when this detail cannot change, and when the program loses an index or is then wrong, because it says nothing of the kernel.
fn changed(p: &Program, which: usize, random: &mut Random) -> Option<(Program, HashMap<Id, Id>)> {
    let indices: Vec<Id> = p.ids().filter(|x| matches!(p.step(*x), Step::Index { .. })).collect();
    let mut is_changed = false;
    let new = copied(p, &mut |w, all, id| {
        if id.at() != which {
            return None;
        }
        let new = match p.step(id) {
            Step::Number(0.0) => w.number(1.0),
            Step::One(_, a) => w.one([One::Exp, One::Sin, One::Cos, One::Floor][random.below(4) as usize], all[a]),
            Step::Two(what, a, b) => {
                let other = [Two::Add, Two::Subtract, Two::Multiply, Two::Less][random.below(4) as usize];
                if random.below(2) == 0 { w.two(*what, all[b], all[a]) } else { w.two(other, all[a], all[b]) }
            }
            Step::If { condition, yes, no } => w.choose(all[condition], all[no], all[yes]),
            Step::At { table, places } => {
                let mut places: Vec<Id> = places.iter().map(|x| all[x]).collect();
                // An index that is already used where this number is, so that the program stays right.
                let known: Vec<Id> = indices.iter().filter(|x| p.known(id).free.contains(x)).map(|x| all[x]).collect();
                let (k, to) = (random.below(places.len() as u32) as usize, random.below(known.len().max(1) as u32) as usize);
                places[k] = *known.get(to)?;
                w.read(all[table], &places)
            }
            _ => return None,
        };
        is_changed = true;
        Some(new)
    });
    new.filter(|_| is_changed)
}

/// The same program with these steps written in another equal way, which a law of the maths gives. None when one of them has no other
/// way here.
fn rewritten(p: &Program, which: &[usize], random: &mut Random) -> Option<(Program, HashMap<Id, Id>)> {
    let mut left = which.len();
    let new = copied(p, &mut |w, all, id| {
        if !which.contains(&id.at()) || !matches!(p.known(id).kind, Kind::Real(_)) {
            return None;
        }
        let way = random.below(4);
        let new = match (p.step(id), way) {
            (Step::Two(what @ (Two::Add | Two::Multiply), a, b), 0 | 1) => w.two(*what, all[b], all[a]),
            (Step::Two(Two::Subtract, a, b), 0 | 1) => {
                let less = w.number(-1.0);
                let b = times(w, less, all[b]);
                w.two(Two::Add, b, all[a])
            }
            (Step::Two(Two::Divide, a, b), 0 | 1) => {
                let one = w.number(1.0);
                let b = w.two(Two::Divide, one, all[b]);
                times(w, b, all[a])
            }
            (Step::One(One::Exp, a), 0 | 1) => {
                let Step::Two(what @ (Two::Add | Two::Subtract), x, y) = p.step(*a) else { return None };
                let (x, y) = (w.one(One::Exp, all[x]), w.one(One::Exp, all[y]));
                w.two(if *what == Two::Add { Two::Multiply } else { Two::Divide }, x, y)
            }
            (Step::Two(..) | Step::One(..) | Step::Last { .. } | Step::At { .. }, _) => {
                let same = match p.step(id) {
                    Step::Two(what, a, b) => w.two(*what, all[a], all[b]),
                    Step::One(what, a) => w.one(*what, all[a]),
                    Step::Last { before } => w.last(all[before]),
                    Step::At { table, places } => w.read(all[table], &places.iter().map(|x| all[x]).collect::<Vec<_>>()),
                    _ => unreachable!("it was just looked at"),
                };
                match way {
                    0 | 2 => {
                        let zero = w.number(0.0);
                        w.two(Two::Add, same, zero)
                    }
                    // Twice, then half.
                    _ => {
                        let (two, half) = (w.number(2.0), w.number(0.5));
                        let twice = times(w, two, same);
                        times(w, twice, half)
                    }
                }
            }
            _ => return None,
        };
        left -= 1;
        Some(new)
    });
    new.filter(|_| left == 0)
}

/// Programs that the kernels fit, with the kernel, the value and its indices.
fn known_programs() -> Vec<(&'static str, Program, Id, [Id; 2])> {
    let mut programs: Vec<_> = (0..PRODUCTS.len()).map(|way| product(way, [5.0, 5.0])).map(|(p, value, free)| ("matrix_product", p, value, free)).collect();
    let ((p, value, free), (q, other, ends)) = (norm(|t, _| t), attention(false));
    programs.extend([("rms_norm", p, value, free), ("attention", q, other, ends)]);
    programs
}

/// Whoever writes the same maths in another way gets the same kernel. With several other ways at once, it can be missed, but only
/// because the search stopped at its limit.
#[test]
fn a_program_rewritten_with_the_laws_finds_its_kernel() {
    let programs = known_programs();
    let ends = shared_out(0..240, |n| {
        let (kernel, p, value, free) = &programs[n as usize % programs.len()];
        let (kernel, mut random) = (known(kernel), Random(n + 5));
        // A kernel can be equal to a part and need a table that nobody wrote.
        let has_tables = fits(&kernel, p, *value, &free[..]) > 0;
        loop {
            let count = 1 + random.below(3);
            let mut which: Vec<usize> = (0..count).map(|_| random.below(p.steps().len() as u32) as usize).collect();
            which.sort_unstable();
            which.dedup();
            let Some((new, all)) = rewritten(p, &which, &mut random) else { continue };
            let along = free.map(|x| all[&x]);
            let (equal, placed) = fits_all(&kernel, &new, &[(all[value], &along)]);
            if equal > 0 && (placed > 0 || !has_tables) {
                return false;
            }
            let wanted = vec![Wanted { value: all[value], along: &along, has_any_order: false }];
            let saw_all = Search::new(&new, wanted, &rules(), Guide::reach(&kernel.guides, MOST)).saw_all;
            assert!(which.len() > 1 && !saw_all, "{} is not found with the steps {which:?} of the program {n} written in another way", kernel.of.kernel);
            return true;
        }
    });
    println!("{} of {} programs lose their kernel at the limit of the search", ends.iter().filter(|x| **x).count(), ends.len());
}

/// A law in one way is used from both sides: the kernel and the program can each have the writing that the other one has not.
#[test]
fn a_kernel_is_found_from_both_sides_of_a_law() {
    type Way = fn(&mut Writing, Id, Id) -> Id;
    let ways: [(&str, [Way; 2]); 4] = [
        ("(exp (+ (x i) (z i)))", [
            |w, x, z| {
                let all = w.two(Two::Add, x, z);
                w.one(One::Exp, all)
            },
            |w, x, z| {
                let (x, z) = (w.one(One::Exp, x), w.one(One::Exp, z));
                times(w, x, z)
            },
        ]),
        ("(exp (- (x i) (z i)))", [
            |w, x, z| {
                let all = w.two(Two::Subtract, x, z);
                w.one(One::Exp, all)
            },
            |w, x, z| {
                let (x, z) = (w.one(One::Exp, x), w.one(One::Exp, z));
                w.two(Two::Divide, x, z)
            },
        ]),
        ("(- (x i) (z i))", [
            |w, x, z| w.two(Two::Subtract, x, z),
            |w, x, z| {
                let less = w.number(-1.0);
                let z = times(w, z, less);
                w.two(Two::Add, z, x)
            },
        ]),
        ("(/ (x i) (z i))", [
            |w, x, z| w.two(Two::Divide, x, z),
            |w, x, z| {
                let one = w.number(1.0);
                let z = w.two(Two::Divide, one, z);
                times(w, z, x)
            },
        ]),
    ];
    for (maths, ways) in ways {
        let text = format!("(kernel (sizes n) (take x real_32 n) (take z real_32 n) (give y real_32 (for (i n) {maths})))");
        let kernel = Known::new(Description::read(&text, "one").unwrap()).unwrap();
        for (k, way) in ways.iter().enumerate() {
            let mut w = Writing::new();
            let n = w.number(5.0);
            let (x, z, i) = (w.given(REAL, &[n]), w.given(REAL, &[n]), w.within(n));
            let (x, z) = (w.read(x, &[i]), w.read(z, &[i]));
            let value = way(&mut w, x, z);
            assert!(fits(&kernel, &end(w, value, &[i]), value, &[i]) > 0, "{maths}, written in the way {k}");
        }
    }
}

/// Whatever detail changes, a kernel takes the place of a part only when it gives the numbers of this part: the reference compares
/// both each time.
#[test]
fn a_program_with_one_detail_changed_keeps_its_meaning() {
    let programs = known_programs();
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

/// y(i, j) = the sum over s, then over n, of a(i, s, n) b(s times something + n, j). With `is_triangle`, n goes up to s only.
fn sum_of_sums(streams: f64, each: f64, turned: bool, is_triangle: bool) -> usize {
    let mut w = Writing::new();
    let [rows, columns, all, streams, each] = [3.0, 2.0, streams * each, streams, each].map(|x| w.number(x));
    let (a, b) = (w.given(REAL, &[rows, streams, each]), w.given(REAL, &[all, columns]));
    let (i, j, s) = (w.within(rows), w.within(columns), w.within(streams));
    let n = w.within(if is_triangle { s } else { each });
    let far = if turned { w.two(Two::Multiply, each, s) } else { w.two(Two::Multiply, s, each) };
    let place = if turned { w.two(Two::Add, n, far) } else { w.two(Two::Add, far, n) };
    let value = sum(&mut w, s, |w| {
        sum(w, n, |w| {
            let (x, y) = (w.read(a, &[i, s, n]), w.read(b, &[place, j]));
            times(w, x, y)
        })
    });
    let p = end(w, value, &[i, j]);
    fits(&known("matrix_product"), &p, value, &[i, j])
}

#[test]
fn a_matrix_product_is_found_when_its_sum_goes_over_two_indices() {
    for (streams, each) in [(4.0, 5.0), (5.0, 4.0), (1.0, 6.0), (6.0, 1.0)] {
        for turned in [false, true] {
            assert!(sum_of_sums(streams, each, turned, false) > 0, "{streams} times {each}, turned: {turned}");
        }
    }
    // It does not have as many terms each time, so no long sum is equal to it.
    assert_eq!(sum_of_sums(4.0, 5.0, false, true), 0);
}

/// Layers that each add over two indices what the one before gave. Gives how many parts a search for the last one looks at.
fn layers_of_sums(count: usize) -> usize {
    let mut w = Writing::new();
    let [rows, streams, each, all] = [3.0, 2.0, 2.0, 4.0].map(|x| w.number(x));
    let mut table = w.given(REAL, &[rows, all]);
    let mut last = None;
    for _ in 0..count {
        let b = w.given(REAL, &[all, all]);
        let (i, j, s, n) = (w.within(rows), w.within(all), w.within(streams), w.within(each));
        let far = w.two(Two::Multiply, s, each);
        let place = w.two(Two::Add, far, n);
        let value = sum(&mut w, s, |w| {
            sum(w, n, |w| {
                let (x, y) = (w.read(table, &[i, place]), w.read(b, &[j, place]));
                times(w, x, y)
            })
        });
        table = w.for_all(value, &[i, j]);
        last = Some((value, [i, j]));
    }
    let program = w.end().unwrap();
    let (value, along) = last.expect("there is a layer");
    let kernel = known("matrix_product");
    Search::new(&program, vec![Wanted { value, along: &along, has_any_order: false }], &rules(), Guide::reach(&kernel.guides, MOST)).parts()
}

/// A program with many sums of sums is prepared too, so what the search looks at does not double with each of them (ADR 0060).
#[test]
fn sums_of_sums_do_not_multiply_what_is_searched() {
    let [few, many] = [6, 12].map(layers_of_sums);
    println!("{few} parts for 6 layers, {many} for 12");
    // The parts of a layer are written for each layer that follows, so twice as many layers are at most four times as many parts.
    assert!(many <= 4 * few, "{few} parts for 6 layers and {many} for 12");
}

/// Every place that this search finds for the kernel.
fn all_places<'a>(search: &mut Search<'a>, kernel: &'a Known, program: &'a Program) -> Vec<Placed> {
    kernel.guides.iter().flat_map(|guide| kernel.with(|of| search.places(of, guide, &mut More::new(program)))).collect()
}

/// A program can have the same maths at many places, with other tables. What is found once serves for all of them, and each place
/// gets what it would get alone. Maths that only look alike share nothing.
#[test]
fn the_same_maths_at_another_place_get_their_own_tables() {
    let mut w = Writing::new();
    let [size, other] = [3.0, 4.0].map(|x| w.number(x));
    let tables: Vec<Id> = (0..4).map(|_| w.given(REAL, &[size, size])).collect();
    let longer = [(); 2].map(|_| w.given(REAL, &[size, other]));
    let [a, b, c, d] = tables[..] else { unreachable!("there are four") };
    let mut values = vec![];
    // The tables of each product, whether the place of the second one is turned, and whether the indices of the result are.
    let products = [([a, b], false, false), ([c, d], false, false), ([b, a], false, false), ([a, a], false, false), ([a, b], true, false), ([a, b], false, true), (longer, false, false)];
    for ([x, y], is_turned, goes_back) in products {
        let (i, j, k) = (w.within(size), w.within(size), w.within(if x == longer[0] { other } else { size }));
        let value = sum(&mut w, k, |w| {
            let (x, y) = (w.read(x, &[i, k]), w.read(y, &if is_turned { [k, j] } else { [j, k] }));
            times(w, x, y)
        });
        let along = if goes_back { [j, i] } else { [i, j] };
        w.for_all(value, &along);
        values.push((value, along));
    }
    let program = w.end().unwrap_or_else(|x| panic!("{x:?}"));
    let (kernel, rules) = (known("matrix_product"), rules());
    let reach = Guide::reach(&kernel.guides, MOST);
    let mut searches = Searches::new(&program, &rules, reach);
    // Once more at the end, when every question is known.
    for (value, along) in values.iter().chain(&values) {
        let wanted = || vec![Wanted { value: *value, along, has_any_order: false }];
        let alone = all_places(&mut Search::new(&program, wanted(), &rules, reach), &kernel, &program);
        assert!(!alone.is_empty() && all_places(searches.of(wanted()).1, &kernel, &program) == alone, "the value {value:?} does not get its own places");
    }
    // With other tables, the maths are the same. One table read twice, a turned table, a turned result and a sum of four terms in place
    // of three are other maths.
    assert_eq!(searches.count(), 5);
}

/// y(i, j) = the sum over s, then over n, of a table that the program calculates with an exponential times one that it is given.
/// The kernel wants the first one with s and n as one index when there is more than one s. Gives how many ways were found,
/// and how many of them calculate the exponential again.
fn with_a_table_that_is_calculated(streams: f64) -> (usize, usize) {
    let mut w = Writing::new();
    let [rows, columns, all, streams, each] = [3.0, 2.0, streams * 5.0, streams, 5.0].map(|x| w.number(x));
    let (a, b) = (w.given(REAL, &[rows, streams, each]), w.given(REAL, &[all, columns]));
    let (i, j, s, n) = (w.within(rows), w.within(columns), w.within(streams), w.within(each));
    let x = w.read(a, &[i, s, n]);
    // Like in a norm, its own sum goes over the same index as the one around it.
    let all_of_row = sum(&mut w, n, |_| x);
    let size = w.one(One::Exp, all_of_row);
    let x = w.two(Two::Divide, x, size);
    let x = w.for_all(x, &[i, s, n]);
    let (far, value) = (w.two(Two::Multiply, s, each), |w: &mut Writing, far: Id| {
        sum(w, s, |w| {
            sum(w, n, |w| {
                let place = w.two(Two::Add, far, n);
                let (x, y) = (w.read(x, &[i, s, n]), w.read(b, &[place, j]));
                times(w, x, y)
            })
        })
    });
    let value = value(&mut w, far);
    let program = end(w, value, &[i, j]);
    let kernel = known("matrix_product");
    let along = [i, j];
    let mut search = Search::new(&program, vec![Wanted { value, along: &along, has_any_order: false }], &rules(), Guide::reach(&kernel.guides, MOST));
    let mut more = More::new(&program);
    let found: Vec<Placed> = kernel.guides.iter().flat_map(|guide| kernel.with(|of| search.places(of, guide, &mut more))).collect();
    let after = more.writing.end().unwrap();
    let is_again = |table: Id| {
        let mut left = vec![table];
        while let Some(id) = left.pop() {
            // What the program calculates itself is calculated once.
            if id == x || (id.at() < program.steps().len() && matches!(after.step(id), Step::Given { .. })) {
                continue;
            }
            if matches!(after.step(id), Step::One(One::Exp, _)) {
                return true;
            }
            left.extend(after.step(id).uses().into_iter().filter(|x| !matches!(after.step(*x), Step::Before { .. })));
        }
        false
    };
    (found.len(), found.iter().filter(|x| x.tables.values().any(|x| is_again(*x))).count())
}

#[test]
fn what_the_program_puts_in_a_table_is_not_calculated_again_for_a_kernel() {
    for streams in [1.0, 4.0] {
        let (found, again) = with_a_table_that_is_calculated(streams);
        assert!(found > 0, "{streams}");
        assert_eq!(again, 0, "{streams}: out of {found}");
    }
}

/// Each row of `left` with the rows of `right` that `row` chooses for it. Its two tables cannot be exchanged.
const CHOSEN_ROWS: &str = r#"
(kernel
  (sizes tokens rows terms right_rows)
  (groups rows tokens)
  (threads 1)
  (take left real_32 tokens terms)
  (take row natural tokens rows)
  (take right real_32 right_rows terms)
  (give result real_32
    (for (t tokens) (r rows)
      (sum (n terms)
        (* (left t n) (right (row t r) n))))))
"#;

/// The tokens and the rows of each way to give the products of every token with every row of `right` with this kernel. The
/// numbers follow each other by token, or by row. Only the ways that hold for these sizes count.
fn chosen_rows(tokens: f64, is_by_row: bool) -> Vec<[f64; 2]> {
    let kernel = Known::new(Description::read(CHOSEN_ROWS, "chosen_rows").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"));
    let mut w = Writing::new();
    let (tokens, rows, terms) = (w.number(tokens), w.number(24.0), w.number(20.0));
    let (left, right) = (w.given(REAL, &[tokens, terms]), w.given(REAL, &[rows, terms]));
    let (t, r, n) = (w.within(tokens), w.within(rows), w.within(terms));
    let value = sum(&mut w, n, |w| {
        let (x, y) = (w.read(left, &[t, n]), w.read(right, &[r, n]));
        times(w, x, y)
    });
    let along = if is_by_row { [r, t] } else { [t, r] };
    let p = end(w, value, &along);
    let mut search = Search::new(&p, vec![Wanted { value, along: &along, has_any_order: false }], &rules(), trognon::kernel_selection::matching::guide::Guide::reach(&kernel.guides, MOST));
    let mut more = More::new(&p);
    let found: Vec<Placed> = kernel.guides.iter().flat_map(|guide| kernel.with(|of| search.places(of, guide, &mut more))).collect();
    let p = more.writing.end().unwrap_or_else(|x| panic!("{x:?}"));
    let number = |id: Id| parts::size(&p, id, &Default::default()).expect("every size is a number");
    let holds = |x: &&Placed| x.same.iter().all(|(a, b)| number(*a) == number(*b));
    found
        .iter()
        .filter(holds)
        .map(|x| {
            judge(&kernel, &p, &[(value, &along)], x);
            ["tokens", "rows"].map(|name| number(x.sizes[&kernel.what.sizes[name]]))
        })
        .collect()
}

/// The sum of each row of any table.
const TOTAL_OF_LINES: &str = r#"
(kernel
  (sizes rows terms)
  (groups rows)
  (threads 1)
  (take input real_32 rows terms)
  (give result real_32
    (for (r rows) (sum (n terms) (input r n)))))
"#;

/// The kernel reads its terms in a table, and the program calculates them: here they are the squares of a norm, for each t and
/// s.
#[test]
fn a_kernel_can_add_what_the_program_calculates() {
    let kernel = Known::new(Description::read(TOTAL_OF_LINES, "total_of_lines").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"));
    let mut w = Writing::new();
    let (tokens, streams, terms) = (w.number(3.0), w.number(4.0), w.number(20.0));
    let x = w.given(REAL, &[tokens, streams, terms]);
    let (t, s, n) = (w.within(tokens), w.within(streams), w.within(terms));
    let x = w.read(x, &[t, s, n]);
    let value = sum(&mut w, n, |w| times(w, x, x));
    let p = end(w, value, &[t, s]);
    let (equal, placed) = fits_all(&kernel, &p, &[(value, &[t, s])]);
    assert!(placed > 0, "{equal} fits");
}

/// The kernel reads which row it takes, so Trognon makes this table. It has as many rows as `right`, and not as many as there
/// are tokens.
#[test]
fn a_table_made_for_a_kernel_goes_as_far_as_its_own_indices() {
    let found = chosen_rows(3.0, false);
    assert!(found.contains(&[3.0, 24.0]), "{found:?}");
}
/// With one token, a table by row then by token is the one by token then by row, so the kernel does every row at once.
#[test]
fn an_index_with_a_single_place_does_not_change_the_order_of_a_table() {
    let found = chosen_rows(1.0, true);
    assert!(found.contains(&[1.0, 24.0]), "{found:?}");
}
#[test]
fn an_index_with_more_places_changes_the_order_of_a_table() {
    let found = chosen_rows(3.0, true);
    assert!(!found.contains(&[3.0, 24.0]), "{found:?}");
}

/// A kernel that reads a table of pages by rows takes the number of each row, and does not look at it. So a page or a line that is
/// not there is a fault of the table of these numbers (ADR 0053), also when the number is the one of another row. When `is_kept`, the
/// program keeps the pages from run to run, and reads each of them.
#[test]
fn a_row_that_is_not_there_is_a_fault_before_a_kernel_reads_it() {
    const PAGES: usize = 3;
    const LINES: usize = 4;
    let kernel = Known::new(Description::read(CHOSEN_ROWS, "chosen_rows").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"));
    for is_kept in [false, true] {
        let mut w = Writing::new();
        let [tokens, pages, lines, terms, zero] = [2.0, PAGES as f64, LINES as f64, 5.0, 0.0].map(|x| w.number(x));
        let (left, new) = (w.given(REAL, &[tokens, terms]), w.given(REAL, &[pages, lines, terms]));
        let [page, line] = [(); 2].map(|_| w.given(Set::Natural, &[tokens, pages]));
        let [t, r, n, k] = [tokens, pages, terms, pages].map(|x| w.within(x));
        let all = if is_kept {
            let runs = w.runs();
            let run = w.within(runs);
            let old = w.before(run, zero);
            let places = w.for_all(k, &[k]);
            let all = w.replace(old, new, &[places]);
            w.next(old, all);
            all
        } else {
            new
        };
        let there = if is_kept { r } else { w.read(page, &[t, r]) };
        let here = w.read(line, &[t, r]);
        let value = sum(&mut w, n, |w| {
            let (x, y) = (w.read(left, &[t, n]), w.read(all, &[there, here, n]));
            times(w, x, y)
        });
        let along = [t, r];
        let p = end(w, value, &along);
        let mut search = Search::new(&p, vec![Wanted { value, along: &along, has_any_order: false }], &rules(), Guide::reach(&kernel.guides, MOST));
        let mut more = More::new(&p);
        let mut found: Vec<Placed> = kernel.guides.iter().flat_map(|guide| kernel.with(|of| search.places(of, guide, &mut more))).collect();
        found.retain(|x| x.tables[&kernel.what.tables["right"]] == all);
        assert!(!found.is_empty(), "the kernel does not read the pages by rows, is kept {is_kept}");
        let p = more.writing.end().unwrap_or_else(|x| panic!("{x:?}"));
        for placed in found {
            let rows = placed.tables[&kernel.what.tables["row"]];
            let run = |pages: [usize; 2 * PAGES], lines: [usize; 2 * PAGES]| {
                let numbers = |x: [usize; 2 * PAGES]| x.map(|x| x as f64).to_vec();
                let given: Given = [(left, vec![1.0; 10]), (new, vec![1.0; PAGES * LINES * 5]), (page, numbers(pages)), (line, numbers(lines))].into();
                Reference::new(&p, &Float, PATIENCE, HashMap::new()).run(&given, &[rows]).map(|x| x[0].numbers.iter().map(shown).collect::<Vec<f64>>())
            };
            let (pages, lines) = ([0, 1, 2, 0, 1, 2], [0, 3, 1, 2, 0, 3]);
            assert_eq!(run(pages, lines), Ok((0..2 * PAGES).map(|k| (pages[k] * LINES + lines[k]) as f64).collect()), "is kept {is_kept}");
            // This number is the one of the first line of the next page.
            let far = run(pages, [LINES, 3, 1, 2, 0, 3]);
            assert!(matches!(far, Err(Failure::Outside(_))), "a line that is not there is accepted, is kept {is_kept}: {far:?}");
            if !is_kept {
                let far = run([PAGES, 1, 2, 0, 1, 2], lines);
                assert!(matches!(far, Err(Failure::Outside(_))), "a page that is not there is accepted: {far:?}");
            }
        }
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

/// What a kernel asks of the length of a table is for the run, and never hides where the kernel fits.
#[test]
fn a_kernel_whose_tables_have_different_lengths_is_found() {
    let text = "(kernel (sizes n a b) (accept (< (- n 1) a)) (accept (= b (+ a 1))) (take x real_32 a) (take z real_32 b) (give y real_32 (for (i n) (- (x i) (z i)))))";
    let kernel = Known::new(Description::read(text, "one").unwrap()).unwrap();
    let mut w = Writing::new();
    let (n, a, b) = (w.number(5.0), w.number(6.0), w.number(7.0));
    let (x, z, i) = (w.given(REAL, &[a]), w.given(REAL, &[b]), w.within(n));
    let (x, z) = (w.read(x, &[i]), w.read(z, &[i]));
    let value = w.two(Two::Subtract, x, z);
    assert!(fits(&kernel, &end(w, value, &[i]), value, &[i]) > 0);
}

/// The person can divide the index too, and the groups then do not have to be whole.
#[test]
fn a_program_that_divides_the_index_finds_the_kernel() {
    let kernel = known("matrix_product");
    let mut w = Writing::new();
    let [rows, together, columns, groups, terms] = [7.0, 3.0, 2.0, 6.0, 5.0].map(|x| w.number(x));
    let (a, b) = (w.given(REAL, &[rows, terms]), w.given(REAL, &[groups, terms]));
    let (r, c, k) = (w.within(rows), w.within(columns), w.within(terms));
    let part = w.two(Two::Divide, r, together);
    let group = w.one(One::Floor, part);
    let first = w.two(Two::Multiply, group, columns);
    let row = w.two(Two::Add, first, c);
    let value = sum(&mut w, k, |w| {
        let (a, b) = (w.read(a, &[r, k]), w.read(b, &[row, k]));
        times(w, a, b)
    });
    assert!(fits(&kernel, &end(w, value, &[r, c]), value, &[r, c]) > 0);
}

/// Each of these kernels shares something between the rows, and the program does not. The kernel does it all the same when one of
/// its sizes is 1, or when two of them are equal.
#[test]
fn a_kernel_is_found_where_its_sizes_are_special() {
    // The value of a program from i, j and k and from its tables.
    type Maths = fn(&mut Writing, [Id; 3], &[Id]) -> Id;
    /// A program has 4 rows i, 3 columns j and 5 terms k. `tables` and `along` say which of them each table and each value has.
    struct Case {
        kernel: &'static str,
        tables: &'static [&'static [usize]],
        along: &'static [&'static [usize]],
        maths: Vec<Maths>,
    }
    let a_times_b_by_row: Maths = |w, [i, _, _], t| {
        let (a, b) = (w.read(t[0], &[i]), w.read(t[1], &[i]));
        times(w, a, b)
    };
    let a_times_b: Maths = |w, [i, j, _], t| {
        let (a, b) = (w.read(t[0], &[i, j]), w.read(t[1], &[i, j]));
        times(w, a, b)
    };
    let sum_of_a_times_b: Maths = |w, [i, _, k], t| sum(w, k, |w| {
        let (a, b) = (w.read(t[0], &[i, k]), w.read(t[1], &[i, k]));
        times(w, a, b)
    });
    let cases = [
        // The width of what it reads is the stride.
        Case {
            kernel: "(sizes n c width stride long) (take f real_32 c width) (take x real_32 long) (give y real_32 (for (i n) (j c) (sum (k width) (* (f j k) (x (+ (* i stride) k))))))",
            tables: &[&[1, 2], &[0, 2]],
            along: &[&[0, 1]],
            maths: vec![|w, [i, j, k], t| sum(w, k, |w| {
                let (a, b) = (w.read(t[0], &[j, k]), w.read(t[1], &[i, k]));
                times(w, a, b)
            })],
        },
        // The index of a sum is divided.
        Case {
            kernel: "(sizes n m t g) (take a real_32 n m) (take b real_32 n g) (give y real_32 (for (i n) (sum (k m) (* (a i k) (b i (floor (/ k t)))))))",
            tables: &[&[0, 2], &[0, 2]],
            along: &[&[0]],
            maths: vec![sum_of_a_times_b],
        },
        // Two indices are divided.
        Case {
            kernel: "(sizes n m t g h) (take a real_32 n m) (take b real_32 g h) (give y real_32 (for (i n) (j m) (* (a i j) (b (floor (/ i t)) (floor (/ j t))))))",
            tables: &[&[0, 1], &[0, 1]],
            along: &[&[0, 1]],
            maths: vec![a_times_b],
        },
        // One index is divided by two sizes.
        Case {
            kernel: "(sizes n s t g h) (take a real_32 n) (take b real_32 g) (take c real_32 h) (give y real_32 (for (i n) (* (* (a i) (b (floor (/ i s)))) (c (floor (/ i t))))))",
            tables: &[&[0], &[0], &[0]],
            along: &[&[0]],
            maths: vec![|w, [i, _, _], t| {
                let two = w.number(2.0);
                let part = w.two(Two::Divide, i, two);
                let group = w.one(One::Floor, part);
                let (a, b, c) = (w.read(t[0], &[i]), w.read(t[1], &[i]), w.read(t[2], &[group]));
                let x = times(w, a, b);
                times(w, x, c)
            }],
        },
        // The index is also a number of the calculation.
        Case {
            kernel: "(sizes n t g) (take a real_32 n) (take b real_32 g) (give y real_32 (for (i n) (* (* (a i) (b (floor (/ i t)))) i)))",
            tables: &[&[0], &[0]],
            along: &[&[0]],
            maths: vec![|w, [i, _, _], t| {
                let (a, b) = (w.read(t[0], &[i]), w.read(t[1], &[i]));
                let x = times(w, a, b);
                times(w, x, i)
            }],
        },
        // A condition looks at the index.
        Case {
            kernel: "(sizes n m t g) (take a real_32 n m) (take b real_32 g m) (give y real_32 (for (i n) (sum (k m) (if (< i k) 0 (* (a i k) (b (floor (/ i t)) k))))))",
            tables: &[&[0, 2], &[0, 2]],
            along: &[&[0]],
            maths: vec![|w, [i, _, k], t| sum(w, k, |w| {
                let (a, b) = (w.read(t[0], &[i, k]), w.read(t[1], &[i, k]));
                let (x, is_after, zero) = (times(w, a, b), w.two(Two::Less, i, k), w.number(0.0));
                w.choose(is_after, zero, x)
            })],
        },
        // A place made of two indices is divided.
        Case {
            kernel: "(sizes n m t g) (take a real_32 n m) (take b real_32 g) (give y real_32 (for (i n) (j m) (* (a i j) (b (floor (/ (+ (* i m) j) t))))))",
            tables: &[&[0, 1], &[0, 1]],
            along: &[&[0, 1]],
            maths: vec![a_times_b],
        },
        // How far the index goes is a number of the kernel.
        Case {
            kernel: "(sizes t g) (take a real_32 4) (take b real_32 g) (give y real_32 (for (i 4) (* (a i) (b (floor (/ i t))))))",
            tables: &[&[0], &[0]],
            along: &[&[0]],
            maths: vec![a_times_b_by_row],
        },
        // Two indices say where a number of the result goes.
        Case {
            kernel: "(sizes n m t g) (take a real_32 m) (take b real_32 g m) (give y real_32 (for ((i n) (j m)) (* (a j) (b (floor (/ i t)) j))))",
            tables: &[&[1], &[0, 1]],
            along: &[&[0, 1]],
            maths: vec![|w, [i, j, _], t| {
                let (a, b) = (w.read(t[0], &[j]), w.read(t[1], &[i, j]));
                times(w, a, b)
            }],
        },
        // Each result divides its own index.
        Case {
            kernel: "(sizes n m t g h) (take a real_32 n) (take b real_32 g) (take c real_32 m) (take d real_32 h) (give y real_32 (for (i n) (* (a i) (b (floor (/ i t)))))) (give z real_32 (for (j m) (+ (c j) (d (floor (/ j t))))))",
            tables: &[&[0], &[0], &[1], &[1]],
            along: &[&[0], &[1]],
            maths: vec![a_times_b_by_row, |w, [_, j, _], t| {
                let (c, d) = (w.read(t[2], &[j]), w.read(t[3], &[j]));
                w.two(Two::Add, c, d)
            }],
        },
    ];
    for Case { kernel: text, tables, along, maths } in cases {
        let kernel = Known::new(Description::read(&format!("(kernel {text})"), "one").unwrap_or_else(|x| panic!("{text}: {x}"))).unwrap_or_else(|x| panic!("{text}: {x}"));
        let mut w = Writing::new();
        let sizes = [4.0, 3.0, 5.0].map(|x| w.number(x));
        let tables: Vec<Id> = tables.iter().map(|x| w.given(REAL, &x.iter().map(|k| sizes[*k]).collect::<Vec<_>>())).collect();
        let at = sizes.map(|x| w.within(x));
        let along: Vec<Vec<Id>> = along.iter().map(|x| x.iter().map(|k| at[*k]).collect()).collect();
        let values: Vec<Id> = maths.iter().map(|x| x(&mut w, at, &tables)).collect();
        for (value, along) in values.iter().zip(&along) {
            w.for_all(*value, along);
        }
        let program = w.end().unwrap_or_else(|x| panic!("{x:?}"));
        let values: Vec<(Id, &[Id])> = values.into_iter().zip(along.iter().map(|x| &x[..])).collect();
        assert!(fits_all(&kernel, &program, &values).1 > 0, "{text}");
    }
}

/// Two results read one table along one index of the kernel, and this index stands for p, q and r. The program can write its results
/// in two orders, and one table then has its numbers in the order of both only for some sizes. The reference judges each place.
#[test]
fn a_table_that_two_results_read_has_one_order() {
    let text = "(kernel (sizes n) (take a real_32 n) (take b real_32 n) (take c real_32 n) (give y real_32 (for (i n) (* (a i) (b i)))) (give z real_32 (for (i n) (+ (c i) (b i)))))";
    let kernel = Known::new(Description::read(text, "two_results").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"));
    // The order of the second result, which can also leave out an index.
    let orders: [&[usize]; 8] = [&[0, 1, 2], &[0, 2, 1], &[1, 0, 2], &[1, 2, 0], &[2, 0, 1], &[2, 1, 0], &[0, 1], &[1, 0]];
    // The indices that the shared table depends on.
    let shared: [&[usize]; 3] = [&[0], &[1], &[0, 1]];
    let sizes = [[2, 4, 1], [1, 4, 2], [2, 2, 2], [4, 1, 2], [2, 3, 1], [1, 1, 4]];
    let found = shared_out(0..(orders.len() * shared.len() * sizes.len()) as u64, |n| {
        let n = n as usize;
        let (order, rest) = (orders[n % orders.len()], n / orders.len());
        let (shared, sizes) = (shared[rest % shared.len()], sizes[rest / shared.len()]);
        let mut w = Writing::new();
        let sizes = sizes.map(|x| w.number(x as f64));
        let at = sizes.map(|x| w.within(x));
        let (mine, along): (Vec<Id>, Vec<Id>) = order.iter().map(|k| (sizes[*k], at[*k])).unzip();
        let (a, c) = (w.given(REAL, &sizes), w.given(REAL, &mine));
        let b = w.given(REAL, &shared.iter().map(|k| sizes[*k]).collect::<Vec<_>>());
        let (a, c, b) = (w.read(a, &at), w.read(c, &along), w.read(b, &shared.iter().map(|k| at[*k]).collect::<Vec<_>>()));
        let (y, z) = (times(&mut w, a, b), w.two(Two::Add, c, b));
        w.for_all(y, &at);
        w.for_all(z, &along);
        let p = w.end().unwrap_or_else(|x| panic!("{x:?}"));
        let values: [(Id, &[Id]); 2] = [(y, &at), (z, &along)];
        let wanted = values.iter().map(|x| Wanted { value: x.0, along: x.1, has_any_order: false }).collect();
        let mut search = Search::new(&p, wanted, &rules(), Guide::reach(&kernel.guides, MOST));
        let mut more = More::new(&p);
        let found: Vec<Placed> = kernel.guides.iter().flat_map(|guide| kernel.with(|of| search.places(of, guide, &mut more))).collect();
        let p = more.writing.end().unwrap_or_else(|x| panic!("{x:?}"));
        let number = |id: Id| parts::size(&p, id, &Default::default()).expect("every size is a number");
        // A run refuses the other ones, because they ask that two sizes are equal.
        let right: Vec<&Placed> = found.iter().filter(|x| x.same.iter().all(|(a, b)| number(*a) == number(*b))).collect();
        right.iter().for_each(|x| judge(&kernel, &p, &values, x));
        (order.len() == 3 && order.is_sorted(), right.len())
    });
    assert!(found.iter().all(|(is_same_order, count)| !is_same_order || *count > 0), "the results have the same order, and the kernel is not found");
    println!("{} places for {} programs with two results", found.iter().map(|x| x.1).sum::<usize>(), found.len());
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

/// What a state of 4 numbers misses of the value of each token, for each head. Each token then corrects the state by what it
/// missed.
const WHAT_IS_MISSED: &str = r#"
(kernel
  (sizes tokens heads)
  (groups heads)
  (threads 1)
  (take keys real_32 tokens 4)
  (take values real_32 tokens heads)
  (take old real_32 heads 4)
  (give result real_32
    (for (n tokens) (h heads)
      (let (after
             (sum (k 4)
               (* ((recursion (t n)
                        (s (for (i 4) (old h i)))
                        (for (i 4)
                          (+ (s i)
                             (* (- (values t h) (sum (j 4) (* (s j) (keys t j))))
                                (keys t i)))))
                      k)
                  (keys n k))))
        (- (values n h) after)))))
"#;

/// What `WHAT_IS_MISSED` gives, with the values in some columns of a larger table. `is_moved` takes the value of the token itself
/// from the next column, and `is_turned` reads the keys of the state in another order than those of the token.
fn what_is_missed(is_moved: bool, is_turned: bool) -> usize {
    let kernel = Known::new(Description::read(WHAT_IS_MISSED, "what_is_missed").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"));
    let mut w = Writing::new();
    let (tokens, heads, four, wide) = (w.at_most(5), w.number(2.0), w.number(4.0), w.number(7.0));
    let (keys, values, old) = (w.given(REAL, &[tokens, four]), w.given(REAL, &[tokens, wide]), w.given(REAL, &[heads, four]));
    let (t, h, i, column, next) = (w.within(tokens), w.within(heads), w.within(four), w.number(3.0), w.number(4.0));
    // What the state misses of the value of a token, and the state after it.
    let missed = |w: &mut Writing, token: Id, state: Id, column: Id| {
        let j = w.within(four);
        let known = sum(w, j, |w| {
            let all = w.for_all(state, &[i]);
            let (a, b) = (w.read(all, &[j]), w.read(keys, &[token, j]));
            times(w, a, b)
        });
        let place = w.two(Two::Add, column, h);
        let value = w.read(values, &[token, place]);
        w.two(Two::Subtract, value, known)
    };
    let start = w.read(old, &[h, i]);
    let state = w.before(t, start);
    let missing = missed(&mut w, t, state, column);
    let three = w.number(3.0);
    let place = if is_turned { w.two(Two::Subtract, three, i) } else { i };
    let key = w.read(keys, &[t, place]);
    let more = times(&mut w, missing, key);
    let after = w.two(Two::Add, state, more);
    w.next(state, after);
    // The state is corrected by the value that is asked for.
    let value = if is_moved { missed(&mut w, t, state, next) } else { missing };
    let program = end(w, value, &[t, h]);
    fits(&kernel, &program, value, &[t, h])
}

/// The kernel reads its tables at the token and at each token before it, and the same sum is at both places.
#[test]
fn a_kernel_that_reads_a_table_at_two_steps_is_found() {
    assert!(what_is_missed(false, false) > 0);
    assert_eq!(what_is_missed(true, false), 0, "the value of the token comes from another column");
    assert_eq!(what_is_missed(false, true), 0, "the state is corrected in another order");
}

const ONLY_THE_CHOSEN: &str = r#"
(kernel
  (sizes rows)
  (groups rows)
  (threads 1)
  (take x real_32 rows)
  (take is_chosen natural rows)
  (give result real_32
    (for (r rows) (if (is_chosen r) (x r) (/ -1 0)))))
"#;

/// A person writes minus infinity as a number or as a division, and the description of a kernel has one word for it.
#[test]
fn minus_infinity_is_found_however_it_is_written() {
    let kernel = Known::new(Description::read(ONLY_THE_CHOSEN, "only_the_chosen").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"));
    let count = |other: fn(&mut Writing) -> Id| {
        let mut w = Writing::new();
        let rows = w.number(6.0);
        let (x, chosen) = (w.given(REAL, &[rows]), w.given(Set::Natural, &[rows]));
        let r = w.within(rows);
        let (number, is_chosen, other) = (w.read(x, &[r]), w.read(chosen, &[r]), other(&mut w));
        let value = w.choose(is_chosen, number, other);
        let program = end(w, value, &[r]);
        fits(&kernel, &program, value, &[r])
    };
    assert!(count(|w| w.number(f64::NEG_INFINITY)) > 0);
    let divided = count(|w| {
        let (less, zero) = (w.number(-1.0), w.number(0.0));
        w.two(Two::Divide, less, zero)
    });
    assert!(divided > 0);
    assert_eq!(count(|w| w.number(f64::INFINITY)), 0, "it is the other infinity");
    assert_eq!(count(|w| w.number(f64::MIN)), 0, "it is a finite number");
}

/// Two values that are written the same way with other tables get as many places, and the reference judges them.
#[test]
fn values_that_are_written_alike_get_right_places() {
    let kernels = [known("matrix_product"), Known::new(Description::read(CHOSEN_ROWS, "chosen_rows").unwrap_or_else(|x| panic!("{x}"))).unwrap_or_else(|x| panic!("{x}"))];
    let mut carried = 0;
    for (is_calculated, streams, is_apart) in [(false, 1.0, false), (true, 1.0, false), (false, 3.0, false), (true, 3.0, false), (true, 1.0, true), (true, 3.0, true)] {
        let mut w = Writing::new();
        let [tokens, rows, width, count, all] = [2.0, 6.0, 4.0, streams, streams * 4.0].map(|x| w.number(x));
        let one = |w: &mut Writing, is_apart: bool| {
            let (x, by) = (w.given(REAL, &[tokens, count, width]), w.given(REAL, &[rows, all]));
            let (n, s, r, t) = (w.within(width), w.within(count), w.within(rows), w.within(tokens));
            let far = times(w, s, width);
            let place = w.two(Two::Add, far, n);
            let y = w.read(by, &[r, place]);
            let mut term = w.read(x, &[t, s, n]);
            if is_calculated {
                let more = times(w, term, term);
                // The same maths, with a table in the middle or without it.
                term = if is_apart {
                    more
                } else {
                    let table = w.for_all(more, &[t, s, n]);
                    w.read(table, &[t, s, n])
                };
            }
            let term = times(w, term, y);
            let inside = sum(w, n, |_| term);
            (sum(w, s, |_| inside), [t, r])
        };
        // The indices of the second one have other numbers, and more steps come before them.
        let first = one(&mut w, is_apart);
        w.given(REAL, &[rows]);
        let second = one(&mut w, false);
        for (value, along) in [first, second] {
            w.for_all(value, &along);
        }
        let p = w.end().unwrap_or_else(|x| panic!("{x:?}"));
        let reach = Guide::reach(kernels.iter().flat_map(|x| &x.guides), MOST);
        fn of(x: &(Id, [Id; 2])) -> Vec<Wanted<'_>> {
            vec![Wanted { value: x.0, along: &x.1, has_any_order: false }]
        }
        let mut more = More::new(&p);
        let [mine, theirs] = [&first, &second].map(|value| {
            let mut search = Search::new(&p, of(value), &rules(), reach);
            let mut found = vec![];
            for kernel in &kernels {
                for guide in &kernel.guides {
                    found.extend(kernel.with(|of| search.places(of, guide, &mut more)).into_iter().map(|x| (value, kernel, x)));
                }
            }
            found
        });
        assert_eq!(mine.len(), theirs.len(), "{is_calculated} {streams} {is_apart}");
        let found: Vec<_> = mine.into_iter().chain(theirs).collect();
        let p = more.writing.end().unwrap_or_else(|x| panic!("{x:?}"));
        let number = |id: Id| parts::size(&p, id, &Default::default()).expect("every size is a number");
        for (value, kernel, x) in found.iter().filter(|x| x.2.same.iter().all(|(a, b)| number(*a) == number(*b))) {
            judge(kernel, &p, &[(value.0, &value.1)], x);
            carried += 1;
        }
    }
    println!("{carried} places judged");
    assert!(carried > 0);
}
