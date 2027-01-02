//! Trognon knows a kernel by its description, and never by its code (ADR 0076). The hardware here is invented, so the time of
//! each code is known.

use std::{borrow::Cow, collections::{HashMap, HashSet}, sync::Arc};
use trognon::kernel_selection::basic_operations::parts::Origin;
use trognon::kernel_selection::fastest_plan::kernels::Compiled;
use trognon::hardware::groups::check_needs;
use trognon::hardware::run::Sequential;
use trognon::kernel_selection::fastest_plan::planner::Ways;
use trognon_user_program::{Id, Program, Step};
use trognon_tests::{LONGEST, invented::{Invented, largest}, products::product, shared_out};

/// A kernel with this code, which nothing can run or read.
fn kernel(code: &'static [u8]) -> Arc<Compiled> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/descriptions/matrix_product/description.lisp")).unwrap();
    Arc::new(Compiled::new("matrix_product", &text, Cow::Borrowed(code)).unwrap_or_else(|x| panic!("{x}")))
}
fn table(p: &Program, value: Id) -> Id {
    p.ids().find(|x| matches!(p.step(*x), Step::ForAll { value: v, .. } if *v == value)).unwrap()
}
/// The place and the settings of each kernel that a plan uses.
fn used(ways: &Ways) -> Vec<(usize, u32)> {
    ways.iter().filter_map(|x| if let Origin::Kernel { rank, setting, .. } = x.1 { Some((rank, setting)) } else { None }).collect()
}

const CODES: [&[u8]; 2] = [b"\x00not a code\xFF\n\r\n", b"another one, that is longer"];

#[test]
fn the_code_of_a_kernel_arrives_as_it_was_compiled() {
    let (p, value, _) = product(0, [48.0, 20.0]);
    let on = Invented::new(1);
    let sent = on.sent.clone();
    let mut machine = Sequential::new(p.clone(), Box::new(on), LONGEST, &HashMap::new()).unwrap();
    machine.use_kernels(&CODES.map(kernel));
    machine.run(&largest(&p), &[table(&p, value)]).unwrap();
    let sent = sent.lock().unwrap();
    assert!(CODES.iter().all(|x| sent.iter().any(|y| x == y)), "a kernel was not tried");
    assert!(sent.iter().all(|x| CODES.contains(&&x[..])), "the hardware received something else than what the author compiled");
}

/// A new kind of hardware can start its kernels in its own way, with words of its own, and the part that chooses does not change
/// (ADR 0075). Here a piece is some rows, and nothing has groups or threads.
#[test]
fn hardware_that_starts_its_kernels_otherwise_runs_them() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/descriptions/matrix_product/description.lisp")).unwrap();
    let own: Vec<&str> = text.lines().map(|x| if x.contains("(groups ") { "  (rows_at_a_time height)" } else { x }).filter(|x| !x.contains("(threads ")).collect();
    let kernel = Arc::new(Compiled::new("matrix_product", &own.join("\n"), Cow::Borrowed(CODES[0])).unwrap_or_else(|x| panic!("{x}")));
    assert!(check_needs(&kernel.known.of).is_err(), "the hardware of the project does not know this word");
    let (p, value, _) = product(0, [48.0, 20.0]);
    let wanted = [table(&p, value)];
    let taken = (0..10).filter(|seed| {
        let mut machine = Sequential::new(p.clone(), Box::new(Invented::new(*seed)), LONGEST, &HashMap::new()).unwrap();
        machine.use_kernels(&[kernel.clone()]);
        machine.run(&largest(&p), &wanted).unwrap();
        !used(&machine.taken()).is_empty()
    });
    assert!(taken.count() > 0, "the kernel never serves");
}

/// Two kernels with one description have the same places and the same settings, and only their times choose between them.
#[test]
fn only_the_times_choose_between_two_kernels_with_one_description() {
    let (p, value, _) = product(0, [48.0, 20.0]);
    let (given, wanted) = (largest(&p), [table(&p, value)]);
    let all = shared_out(0..40, |seed| {
        // The same speeds each time, so only the order of the kernels changes.
        let [one, other] = [[CODES[0], CODES[1]], [CODES[1], CODES[0]]].map(|codes| {
            let on = Invented::new(seed);
            let spent = on.spent.clone();
            let mut machine = Sequential::new(p.clone(), Box::new(on), LONGEST, &HashMap::new()).unwrap();
            machine.use_kernels(&codes.map(kernel));
            let first = machine.choices(&wanted).unwrap();
            let every: Vec<Vec<Origin>> = first.iter().map(|x| machine.origins_of(x.0)).collect();
            machine.run(&given, &wanted).unwrap();
            // The time of the run after the one that measures, and of every plan with one kernel.
            let mut time = |ways: Option<&Ways>| {
                *spent.lock().unwrap() = Default::default();
                let found = if let Some(ways) = ways { machine.run_with(&given, &wanted, ways) } else { machine.run(&given, &wanted) };
                found.ok().map(|_| *spent.lock().unwrap())
            };
            let mine = time(None).unwrap();
            let mut all: Vec<(_, usize, u32)> = vec![];
            let mut ranks = HashSet::new();
            for (k, origin) in every.iter().enumerate().flat_map(|(k, all)| all.iter().map(move |x| (k, *x))) {
                let Origin::Kernel { rank, setting, .. } = origin else { continue };
                ranks.insert(rank);
                let mut ways = first.clone();
                ways[k].1 = origin;
                all.extend(time(Some(&ways)).map(|x| (x, rank, setting)));
            }
            let ranks = ranks.len();
            assert!(ranks > 0 && ranks % 2 == 0, "both kernels do not have the same places: {ranks}");
            assert!(all.iter().all(|x| mine <= x.0), "with the speeds {seed}, {mine:?} is taken and {:?} is faster", all.iter().min());
            (mine, machine.codes_of(&used(&machine.taken())))
        });
        assert_eq!(one, other, "with the speeds {seed}, the order of the kernels changes the choice");
        CODES.map(|code| one.1.iter().any(|x| x == code) as u32)
    });
    let taken = all.iter().fold([0; 2], |all, x| [all[0] + x[0], all[1] + x[1]]);
    println!("the first code serves {} times and the second one {}", taken[0], taken[1]);
    assert!(taken.iter().all(|x| *x > 0), "one kernel never serves: {taken:?}");
}
