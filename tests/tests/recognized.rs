//! A kernel is found in the maths that a person wrote, whatever the way they wrote it (ADR 0060).

use std::collections::HashMap;
use trognon::runtime::assembler::{
    description::{self, Description, Values},
    parts,
};
use trognon::runtime::ir::{
    guide::Guide,
    place::{Asked, More, Placed, Search, Wanted},
    rules::rules,
};
use trognon::runtime::plan::kernels::{Known, MOST};
use trognon_program::{Format, Id, One, Program, Set, Step, Two, Writing};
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
    let wanted = || values.iter().map(|x| Wanted { value: x.0, along: x.1, has_any_order: false }).collect();
    let mut search = Search::new(program, wanted(), &rules(), trognon::runtime::ir::guide::Guide::reach(&kernel.guides, MOST));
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
kernel = "chosen_rows"
before = [
    ["size", "tokens"],
    ["size", "rows"],
    ["size", "terms"],
    ["size", "right_rows"],
    ["take", "left", "real_32", "tokens", "terms"],
    ["take", "row", "natural", "tokens", "rows"],
    ["take", "right", "real_32", "right_rows", "terms"],
    ["give", "result", "real_32", "tokens", "rows"],
    ["own", "sum", "real"],
    ["groups", "across", "rows"],
    ["groups", "down", "tokens"],
    ["threads", "thread", 1],
]
does = [
    ["place", "read", "row", "down", "across"],
    ["zero", "number", 0],
    ["store", "sum", "zero"],
    ["repeat", "n", 0, "terms", 1],
    ["x", "read", "left", "down", "n"],
    ["y", "read", "right", "place", "n"],
    ["old", "load", "sum"],
    ["new", "multiply_add", "x", "y", "old"],
    ["store", "sum", "new"],
    ["end"],
    ["mine", "load", "sum"],
    ["write", "result", "down", "across", "mine"],
]
what = [
    ["each", "t", "tokens"],
    ["each", "r", "rows"],
    ["place", "read", "row", "t", "r"],
    ["recursion", "all", "n", "terms"],
    ["zero", "number", 0],
    ["first", "all", "zero"],
    ["so_far", "before", "all"],
    ["x", "read", "left", "t", "n"],
    ["y", "read", "right", "place", "n"],
    ["xy", "multiply", "x", "y"],
    ["sum", "add", "so_far", "xy"],
    ["next", "all", "sum"],
    ["end"],
    ["total", "last", "all"],
    ["write", "result", "t", "r", "total"],
]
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
    let mut search = Search::new(&p, vec![Wanted { value, along: &along, has_any_order: false }], &rules(), trognon::runtime::ir::guide::Guide::reach(&kernel.guides, MOST));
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
kernel = "total_of_lines"
before = [
    ["size", "rows"],
    ["size", "terms"],
    ["take", "input", "real_32", "rows", "terms"],
    ["give", "result", "real_32", "rows"],
    ["own", "sum", "real"],
    ["groups", "row", "rows"],
    ["threads", "thread", 1],
]
does = [
    ["zero", "number", 0],
    ["store", "sum", "zero"],
    ["repeat", "n", 0, "terms", 1],
    ["x", "read", "input", "row", "n"],
    ["old", "load", "sum"],
    ["new", "add", "old", "x"],
    ["store", "sum", "new"],
    ["end"],
    ["mine", "load", "sum"],
    ["write", "result", "row", "mine"],
]
what = [
    ["each", "r", "rows"],
    ["recursion", "all", "n", "terms"],
    ["zero", "number", 0],
    ["first", "all", "zero"],
    ["so_far", "before", "all"],
    ["x", "read", "input", "r", "n"],
    ["sum", "add", "so_far", "x"],
    ["next", "all", "sum"],
    ["end"],
    ["total", "last", "all"],
    ["write", "result", "r", "total"],
]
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
kernel = "what_is_missed"
before = [
    ["size", "tokens"],
    ["size", "heads"],
    ["take", "keys", "real_32", "tokens", 4],
    ["take", "values", "real_32", "tokens", "heads"],
    ["take", "old", "real_32", "heads", 4],
    ["give", "result", "real_32", "tokens", "heads"],
    ["own", "state", "real", 4],
    ["own", "known", "real"],
    ["groups", "head", "heads"],
    ["threads", "thread", 1],
]
does = [
    ["zero", "number", 0],
    ["repeat", "a", 0, 4, 1],
    ["begin", "read", "old", "head", "a"],
    ["store", "state", "a", "begin"],
    ["end"],
    ["repeat", "token", 0, "tokens", 1],
    ["store", "known", "zero"],
    ["repeat", "b", 0, 4, 1],
    ["x", "load", "state", "b"],
    ["y", "read", "keys", "token", "b"],
    ["before_it", "load", "known"],
    ["with_it", "multiply_add", "x", "y", "before_it"],
    ["store", "known", "with_it"],
    ["end"],
    ["all", "load", "known"],
    ["value", "read", "values", "token", "head"],
    ["missing", "subtract", "value", "all"],
    ["write", "result", "token", "head", "missing"],
    ["repeat", "c", 0, 4, 1],
    ["was", "load", "state", "c"],
    ["key", "read", "keys", "token", "c"],
    ["now", "multiply_add", "missing", "key", "was"],
    ["store", "state", "c", "now"],
    ["end"],
    ["end"],
]
what = [
    ["each", "n", "tokens"],
    ["each", "h", "heads"],
    ["zero", "number", 0],
    ["recursion", "s", "t", "n", "i", 4],
    ["begin", "read", "old", "h", "i"],
    ["first", "s", "begin"],
    ["recursion", "known", "j", 4],
    ["first", "known", "zero"],
    ["known_before", "before", "known"],
    ["there", "before", "s", "j"],
    ["key_there", "read", "keys", "t", "j"],
    ["product", "multiply", "there", "key_there"],
    ["known_next", "add", "known_before", "product"],
    ["next", "known", "known_next"],
    ["end"],
    ["all", "last", "known"],
    ["value", "read", "values", "t", "h"],
    ["missing", "subtract", "value", "all"],
    ["key", "read", "keys", "t", "i"],
    ["more", "multiply", "missing", "key"],
    ["was", "before", "s", "i"],
    ["now", "add", "was", "more"],
    ["next", "s", "now"],
    ["end"],
    ["recursion", "known_now", "k", 4],
    ["first", "known_now", "zero"],
    ["now_before", "before", "known_now"],
    ["there_now", "last", "s", "k"],
    ["key_now", "read", "keys", "n", "k"],
    ["product_now", "multiply", "there_now", "key_now"],
    ["now_next", "add", "now_before", "product_now"],
    ["next", "known_now", "now_next"],
    ["end"],
    ["all_now", "last", "known_now"],
    ["value_now", "read", "values", "n", "h"],
    ["result_now", "subtract", "value_now", "all_now"],
    ["write", "result", "n", "h", "result_now"],
]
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
kernel = "only_the_chosen"
before = [
    ["size", "rows"],
    ["take", "x", "real_32", "rows"],
    ["take", "is_chosen", "natural", "rows"],
    ["give", "result", "real_32", "rows"],
    ["groups", "row", "rows"],
    ["threads", "thread", 1],
]
does = [
    ["here", "read", "x", "row"],
    ["chosen", "read", "is_chosen", "row"],
    ["lowest", "minus_infinity"],
    ["is", "less", 0, "chosen"],
    ["value", "choose", "is", "here", "lowest"],
    ["write", "result", "row", "value"],
]
what = [
    ["each", "r", "rows"],
    ["here", "read", "x", "r"],
    ["chosen", "read", "is_chosen", "r"],
    ["lowest", "minus_infinity"],
    ["value", "choose", "chosen", "here", "lowest"],
    ["write", "result", "r", "value"],
]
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

/// Two values that are written the same way with other tables get the same places from one search as from one search each. The
/// reference judges those that hold.
#[test]
fn a_search_serves_for_every_value_that_is_written_alike() {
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
        let [mine, theirs] = [&first, &second].map(|x| Asked::new(&p, &of(x), reach).key(&p, &of(x)));
        assert!(mine.said == theirs.said, "{is_calculated} {streams} {is_apart}: they are not written alike");
        let mut search = Search::new(&p, of(&first), &rules(), reach);
        let mut fresh = Search::new(&p, of(&second), &rules(), reach);
        // Each one adds its tables to the same program, so the same tables get the same numbers.
        let (mut more, mut other) = (More::new(&p), More::new(&p));
        let guides = || kernels.iter().flat_map(|kernel| kernel.guides.iter().map(move |guide| (kernel, guide)));
        let fits: Vec<_> = guides().map(|x| search.fits(x.1)).collect();
        let search = search.alike(of(&second), Asked::new(&p, &of(&second), reach), &mine, &theirs).expect("the graph has a value that is written this way");
        let mut found = vec![];
        for ((kernel, guide), fits) in guides().zip(fits) {
            let right = kernel.with(|of| fresh.places(of, guide, &mut other));
            let there = kernel.with(|of| search.places_of(fits, of, guide, &mut more));
            assert_eq!(there, right, "{} {is_calculated} {streams} {is_apart}", kernel.of.kernel);
            found.extend(there.into_iter().map(|x| (kernel, x)));
        }
        let p = more.writing.end().unwrap_or_else(|x| panic!("{x:?}"));
        let number = |id: Id| parts::size(&p, id, &Default::default()).expect("every size is a number");
        for (kernel, x) in found.iter().filter(|x| x.1.same.iter().all(|(a, b)| number(*a) == number(*b))) {
            judge(kernel, &p, &[(second.0, &second.1)], x);
            carried += 1;
        }
    }
    println!("{carried} places judged");
    assert!(carried > 0);
}
