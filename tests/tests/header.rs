//! Random use of the C header, right and wrong (ADR 0051, ADR 0053, ADR 0055).

use std::{
    collections::HashMap,
    ffi::{c_int, c_void},
    process::Command,
    ptr::{null, null_mut},
    sync::{
        Mutex, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};
use trognon::kernel_selection::basic_operations::parts::{Store, store};
use trognon_user_program::{Format, Id, One, Program, Set, Step, Two};
use trognon_reference::run::{Failure, Reference};
use trognon_tests::{
    Random,
    author::{PATIENCE, asked, given, numbers, shown, written},
    header::*,
    machines, say,
};

/// A run that has not ended after this time never will: the programs are small.
const NEVER: Duration = Duration::from_secs(20);
/// Programs that were wrong once. 2670 copies a table that grows, and reads it where nothing was written.
const MET: [u64; 1] = [2670];
/// The limit of memory holds for the whole process, so the tests that run programs go one after the other.
static ALONE: Mutex<()> = Mutex::new(());
/// What is in the memory of a result before a run writes there.
const UNTOUCHED: u8 = 0xA5;

fn set_of(set: Set) -> c_int {
    match set {
        Set::Real(Format::Real4) => 0,
        Set::Real(Format::Real8) => 1,
        Set::Real(Format::Real16) => 2,
        Set::Real(Format::Real32) => 3,
        Set::Natural => 4,
        Set::Real(Format::Bfloat16) => 5,
    }
}

/// The steps as C reads them. Those in `constants` never change, and their numbers are there.
fn steps(p: &Program, constants: &HashMap<Id, Vec<u8>>, random: &mut Random, copies: bool) -> Vec<trognon_tests::header::Step> {
    let of = |id: Id| {
        let mut s = trognon_tests::header::Step { what: 0, number: 0.0, a: 0, b: 0, c: 0, set: 0, next: -1, count: 0, all: [0; 8], copy: 0, numbers: null() };
        let mut all: &[Id] = &[];
        match p.step(id) {
            Step::Number(x) => s.number = *x,
            Step::AtMost(n) => (s.what, s.number) = (1, *n as f64),
            Step::Runs => s.what = 2,
            Step::Index { limit } => (s.what, s.a) = (3, limit.0 as c_int),
            Step::SizeOf { index } => (s.what, s.a) = (4, index.0 as c_int),
            Step::One(what, a) => {
                s.what = 5 + [One::Exp, One::Log, One::Sin, One::Cos, One::Floor].iter().position(|x| x == what).unwrap() as c_int;
                s.a = a.0 as c_int;
            }
            Step::Two(what, a, b) => {
                s.what = 10 + [Two::Add, Two::Subtract, Two::Multiply, Two::Divide, Two::Less, Two::Equal].iter().position(|x| x == what).unwrap() as c_int;
                (s.a, s.b) = (a.0 as c_int, b.0 as c_int);
            }
            Step::If { condition, yes, no } => (s.what, s.a, s.b, s.c) = (16, condition.0 as c_int, yes.0 as c_int, no.0 as c_int),
            Step::Before { index, start, next } => (s.what, s.a, s.b, s.next) = (17, index.0 as c_int, start.0 as c_int, next.unwrap().0 as c_int),
            Step::Last { before } => (s.what, s.a) = (18, before.0 as c_int),
            Step::At { table, places } => {
                (s.what, s.a) = (19, table.0 as c_int);
                all = places;
            }
            Step::ForAll { value, indices } => {
                (s.what, s.a) = (20, value.0 as c_int);
                all = indices;
            }
            Step::Given { set, sizes } | Step::Constant { set, sizes, .. } => {
                (s.what, s.set) = (21, set_of(*set));
                all = sizes;
                if let Some(numbers) = constants.get(&id) {
                    (s.what, s.numbers) = (22, numbers.as_ptr().cast());
                }
            }
            Step::Replace { table, by, places } => {
                (s.what, s.a, s.b) = (23, table.0 as c_int, by.0 as c_int);
                all = places;
            }
            Step::Copy { .. } => unreachable!("the author writes none"),
        }
        s.count = all.len() as c_int;
        all.iter().zip(&mut s.all).for_each(|(x, to)| *to = x.0 as c_int);
        s
    };
    let mut all: Vec<_> = p.ids().map(of).collect();
    for s in all.iter_mut().filter(|s| copies && s.what >= 20) {
        s.copy = random.below(3) as c_int;
    }
    all
}

extern "C" fn done(error: Error, to: *mut c_void) {
    // The test keeps the sender until every run is gone, so a second call is seen too. The one that receives can free it
    // while this still sends, so this sends with its own.
    let to = unsafe { &*to.cast::<Sender<(c_int, String)>>() }.clone();
    let _ = to.send((error.code, error.text()));
}

struct Started {
    run: *mut Run,
    room: Vec<u8>,
    ended: Receiver<(c_int, String)>,
    sender: Box<Sender<(c_int, String)>>,
}

#[test]
fn programs_written_with_the_header_are_right() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    // The library takes the first kind of hardware that it finds, in the same order as here.
    let Some((_, hardware)) = machines().into_iter().next() else { return };
    let (first, count) = asked();
    let device = unsafe { trognon_open_device(0) };
    let mut wrong = vec![];
    let (mut right, mut errors, mut undecided) = (0, 0, 0);
    for seed in (first..first + count).chain(MET) {
        let Some((p, wanted, size, tables)) = written(seed) else { continue };
        let mut random = Random(seed + 1);
        let bytes = |set, count, random: &mut Random| given(random, set, count);
        // One program in three has a table that never changes.
        let mut constants = HashMap::new();
        let mut fixed = HashMap::new();
        if seed % 3 == 0 {
            let Step::Given { set, .. } = p.step(tables[1]) else { unreachable!("the author keeps what is given") };
            let (here, there) = bytes(*set, 9, &mut random);
            constants.insert(tables[1], here);
            fixed.insert(tables[1], there);
        }
        let n = p.steps().len();
        let (mut x, mut original) = (vec![Let(null()); n], vec![Let(null()); n]);
        let program = unsafe { trognon_begin() };
        let all = steps(&p, &constants, &mut random, seed % 2 == 0);
        let error = unsafe {
            test_write(all.as_ptr(), n as c_int, device, x.as_mut_ptr(), original.as_mut_ptr());
            trognon_end(program)
        };
        // The header says that they are not read any more.
        constants.values_mut().for_each(|x| x.fill(0xFF));
        if error.code != NO_ERROR {
            wrong.push(format!("program {seed} is refused: {} {}", error.code, error.text()));
            unsafe { trognon_free_program(program) };
            continue;
        }
        let kind = match store(&p, wanted) {
            Store::Natural => 4,
            Store::Wide => 3,
            Store::Real(format) => set_of(Set::Real(format)),
        };
        let mut reference = Reference::new(&p, hardware, PATIENCE, HashMap::new());
        // Three runs start without waiting for each other.
        let (mut runs, mut expected) = (vec![], vec![]);
        for _ in 0..3 {
            let n = 1 + random.below(4);
            let mut there = HashMap::from([(size, vec![n as f64])]);
            there.extend(fixed.iter().map(|(&id, x)| (id, x.clone())));
            let run = unsafe { trognon_new_run(program) };
            let mut here = vec![];
            for &id in tables.iter().filter(|id| !constants.contains_key(id)) {
                let Step::Given { set, sizes } = p.step(id) else { unreachable!("the author keeps what is given") };
                let (bytes, numbers) = bytes(*set, if sizes.len() == 2 { 9 } else { n as usize }, &mut random);
                here.push((id, bytes));
                there.insert(id, numbers);
            }
            // Nothing is asked of the reference after a run that fails.
            if expected.last().is_none_or(Result::is_ok) {
                expected.push(reference.run(&there, &[wanted]));
            }
            let count = expected.last().and_then(|x| x.as_ref().ok()).map_or(0, |x| x[0].numbers.len());
            // Room that no result needs, to see a run that writes too far.
            let mut room = vec![UNTOUCHED; (count * 4 + 64).max(1 << 16)];
            let (to, ended) = channel();
            let sender = Box::new(to);
            unsafe {
                trognon_read_from(run, original[size.at()], (&raw const n).cast());
                here.iter().for_each(|(id, bytes)| trognon_read_from(run, original[id.at()], bytes.as_ptr().cast()));
                test_write_to(run, x[wanted.at()], kind, room.as_mut_ptr().cast());
                let before = random.below(2) == 0;
                let data = (&raw const *sender).cast_mut().cast();
                if before {
                    trognon_callback_when_done(run, done, data);
                }
                let error = trognon_start(run);
                // What is given was copied.
                here.iter_mut().for_each(|x| x.1.fill(0xFF));
                if error.code != NO_ERROR {
                    wrong.push(format!("program {seed} does not start: {} {}", error.code, error.text()));
                    let _ = sender.send((error.code, error.text()));
                } else if !before {
                    trognon_callback_when_done(run, done, data);
                }
            }
            runs.push(Started { run, room, ended, sender });
        }
        // The program can go before its runs, and a run before it is done.
        let is_early = random.below(2) == 0;
        if is_early {
            unsafe { trognon_free_program(program) };
        }
        for started in &mut runs {
            if random.below(2) == 0 {
                unsafe { trognon_free_run(started.run) };
                started.run = null_mut();
            }
        }
        for (k, started) in runs.iter().enumerate() {
            let Ok((code, message)) = started.ended.recv_timeout(NEVER) else {
                // Its thread can still write in this memory, so nothing after it could be trusted.
                panic!("program {seed}, run {k} never ends");
            };
            let Some(expected) = expected.get(k) else { continue };
            match expected {
                Ok(expected) if code == NO_ERROR => {
                    let expected = &expected[0];
                    let count = expected.numbers.len();
                    let is_wide = store(&p, wanted) == Store::Wide;
                    let length = if is_wide { count * 4 } else { (count as u64 * store(&p, wanted).bits()).div_ceil(8) as usize };
                    let found = if is_wide { started.room[..length].chunks(4).map(|x| f32::from_le_bytes(x.try_into().unwrap()) as f64).collect() } else { numbers(&p, wanted, &started.room[..length]) };
                    // A wide number that 32 bits do not hold is rounded, which the reference does not know.
                    let is_rounded = |i: usize| is_wide && (shown(&expected.numbers[i]) as f32) as f64 != shown(&expected.numbers[i]);
                    let bad = (0..count).find(|&i| !is_rounded(i) && !expected.accepts(i, found[i]));
                    if bad.is_some() || started.room[length..].iter().any(|&x| x != UNTOUCHED) {
                        wrong.push(format!("program {seed}, run {k}: {bad:?} {found:?} instead of {:?}", expected.numbers.iter().map(shown).collect::<Vec<_>>()));
                    }
                    right += count;
                }
                Err(Failure::Outside(_)) if code == OUTSIDE && !message.is_empty() => errors += 1,
                Err(Failure::Undecided(_) | Failure::TooDeep(_)) => undecided += 1,
                _ => wrong.push(format!("program {seed}, run {k}: the reference says {:?}, the library {code} {message}", expected.as_ref().map(|x| x[0].numbers.len()))),
            }
        }
        for started in runs {
            unsafe { trognon_free_run(started.run) };
            if started.ended.try_recv().is_ok() {
                wrong.push(format!("program {seed}: a run ends twice"));
            }
            drop(started.sender);
        }
        if !is_early {
            unsafe { trognon_free_program(program) };
        }
    }
    unsafe { trognon_free_device(device) };
    say(&format!("through the header: {right} numbers are right, {errors} runs fail as they have to, {undecided} undecided"));
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
    assert!(count < 1000 || right > 500 && errors > 5, "the programs are not varied enough: {right} numbers, {errors} errors");
}

#[test]
fn a_run_without_room_fails_and_the_next_one_is_right() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    if machines().is_empty() {
        return;
    }
    unsafe {
        let device = trognon_open_device(0);
        let program = trognon_begin();
        let i = trognon_in_(trognon_number(5.0));
        let x = trognon_given_(3, 1, &trognon_number(5.0));
        let twice = trognon_add_(trognon_at_(x, 1, &i), trognon_at_(x, 1, &i));
        let y = trognon_for_all_(twice, 1, &i);
        assert_eq!(trognon_end(program).code, NO_ERROR);
        let run = || {
            let (from, mut to) = ([1f32, 2.0, 3.0, 4.0, 5.0], [0f32; 5]);
            let run = trognon_new_run(program);
            trognon_read_from(run, x, from.as_ptr().cast());
            trognon_write_to_(run, y, 3, to.as_mut_ptr().cast());
            let mut code = trognon_start(run).code;
            if code == NO_ERROR {
                let (sender, ended) = channel::<(c_int, String)>();
                trognon_callback_when_done(run, done, (&raw const sender).cast_mut().cast());
                code = ended.recv_timeout(NEVER).expect("a run that has started ends").0;
            }
            trognon_free_run(run);
            (code, to)
        };
        let right = (NO_ERROR, [2.0, 4.0, 6.0, 8.0, 10.0]);
        trognon_limit_memory(device, 1);
        assert_eq!(run().0, NO_ROOM);
        trognon_limit_memory(device, u64::MAX);
        assert_eq!(run(), right);
        trognon_limit_memory(device, 1);
        let third = run();
        assert!(third.0 == NO_ROOM || third == right, "{third:?}");
        trognon_limit_memory(device, u64::MAX);
        assert_eq!(run(), right);
        trognon_free_program(program);
        trognon_free_device(device);
    }
}

/// Writes a program where a sum can be calculated once or for each number, runs it from nothing, and checks its results.
fn sum_and_check() {
    // Far more sums than a graphics card calculates at the same time, so that its table saves time on every one.
    const MOST: u32 = 1 << 16;
    unsafe {
        let program = trognon_begin();
        let size = trognon_at_most_(MOST);
        let (i, j) = (trognon_in_(size), trognon_in_(size));
        let x = trognon_given_(3, 1, &size);
        let before = trognon_before_(j, trognon_number(0.0));
        trognon_next(before, trognon_add_(before, trognon_at_(x, 1, &j)));
        let y = trognon_for_all_(trognon_add_(trognon_last(before), trognon_at_(x, 1, &i)), 1, &i);
        assert_eq!(trognon_end(program).code, NO_ERROR);
        for n in [1u32, 100, MOST] {
            let from: Vec<f32> = (0..n).map(|x| (x % 7) as f32).collect();
            let mut to = vec![0f32; n as usize];
            let run = trognon_new_run(program);
            trognon_read_from(run, size, (&raw const n).cast());
            trognon_read_from(run, x, from.as_ptr().cast());
            trognon_write_to_(run, y, 3, to.as_mut_ptr().cast());
            let (sender, ended) = channel::<(c_int, String)>();
            trognon_callback_when_done(run, done, (&raw const sender).cast_mut().cast());
            assert_eq!(trognon_start(run).code, NO_ERROR);
            let ended = ended.recv_timeout(NEVER).expect("a run that has started ends");
            assert_eq!(ended.0, NO_ERROR, "{}", ended.1);
            trognon_free_run(run);
            // Whole numbers this small are exact in any order.
            let sum: f32 = from.iter().sum();
            assert!(to.iter().zip(&from).all(|(y, x)| *y == sum + x), "with {n} numbers");
        }
        trognon_free_program(program);
    }
}

/// The software gives a file, and what is in it can be old, false or damaged. The results stay right, and only a choice
/// made for the same machine, the same library and the same program serves.
#[test]
fn the_kernels_cache_serves_only_where_nothing_changed() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    if machines().is_empty() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("trognon-cache-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("kernels");
    let use_file = |path: &std::path::Path| {
        let path = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        unsafe { trognon_write_kernels_cache(path.as_ptr()) };
    };
    let read = || std::fs::read_to_string(&file).unwrap();
    let entries = |text: &str| text.matches("[kernels]").count();
    // The same lines, with a last line that says that they are whole.
    let checked = |lines: &[String]| {
        let check = trognon::kernel_selection::fastest_plan::fingerprint::fingerprint(lines.iter().map(String::as_bytes));
        format!("[kernels]\n{}\ncheck = {check}\n", lines.join("\n"))
    };

    use_file(&file);
    sum_and_check();
    let right = read();
    assert_eq!(entries(&right), 1);
    let lines: Vec<String> = right.lines().skip(1).filter(|x| !x.starts_with("check = ")).map(str::to_owned).collect();
    assert_eq!(right, checked(&lines));
    // Without its table, the sum is calculated 65536 times more.
    assert!(lines.iter().any(|x| x.starts_with("plan.value.") && x.contains("table")), "{right}");
    sum_and_check();
    assert_eq!(read(), right, "the second start searches again");

    let facts: Vec<usize> = (0..lines.len()).filter(|&k| !lines[k].starts_with("plan.")).collect();
    for name in ["trognon.version", "trognon.content", "gpu.interface", "gpu.model", "gpu.units", "gpu.memory", "gpu.driver", "gpu.abilities", "system.name", "system.version", "processor", "program", "results", "launch.longest"] {
        assert!(facts.iter().any(|&k| lines[k].starts_with(&format!("{name} = "))), "{name} is not in the file");
    }
    for k in facts {
        // Something else is different, or is not there, or nobody knows what it is.
        let (mut other, mut less, mut more) = (lines.clone(), lines.clone(), lines.clone());
        other[k].push('x');
        less.remove(k);
        more.insert(k, "gpu.unknown = 1".into());
        for changed in [other, less, more] {
            let changed = checked(&changed);
            std::fs::write(&file, &changed).unwrap();
            sum_and_check();
            let found = read();
            assert!(entries(&found) == 2 && found.starts_with(&changed), "a choice made elsewhere served, or was lost:\n{found}");
        }
    }

    // Damaged, cut in the middle, or for more memory than there is: it is replaced.
    let false_memory: Vec<String> = lines.iter().map(|x| if x.starts_with("plan.memory.from") { format!("plan.memory.from = {} bytes", u64::MAX - 1) } else { x.clone() }).collect();
    for wrong in [right.replace("plan.value", "plan.valeu"), right[..right.len() / 2].into(), checked(&false_memory), String::new(), "[kernels]".into()] {
        std::fs::write(&file, &wrong).unwrap();
        sum_and_check();
        assert!(entries(&read()) == 1 && !read().contains(&(u64::MAX - 1).to_string()) && !read().contains("valeu"), "{}", read());
    }

    // A choice that is false but whole is slower, and the results are the same.
    let turned: Vec<String> = lines.iter().map(|x| if !x.starts_with("plan.value.") { x.clone() } else if x.contains("table") { x.split(" = ").next().unwrap().to_owned() + " = again" } else { x.split(" = ").next().unwrap().to_owned() + " = table" }).chain(["plan.value.4000000000 = again, table from 7".into()]).collect();
    std::fs::write(&file, checked(&turned)).unwrap();
    sum_and_check();
    assert_eq!(read(), checked(&turned));

    // Nothing is written over what is not such a file, and a path that cannot serve changes nothing.
    std::fs::write(&file, "the only copy of something").unwrap();
    sum_and_check();
    assert_eq!(read(), "the only copy of something");
    for path in [folder.clone(), folder.join("not there").join("kernels")] {
        use_file(&path);
        sum_and_check();
    }
    unsafe { trognon_write_kernels_cache(null()) };
    sum_and_check();
    let left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|x| x.unwrap().file_name()).collect();
    assert_eq!(left, ["kernels"], "something else was left beside the file");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_header_has_the_version_of_the_library() {
    let header = include_str!("../../include/trognon.h");
    let value = |name: &str| header.lines().find_map(|x| x.strip_prefix(&format!("#define {name} "))).unwrap_or_else(|| panic!("{name} is not there")).to_owned();
    let numbers = ["MAJOR", "MINOR", "PATCH"].map(|x| value(&format!("TROGNON_VERSION_{x}")));
    assert_eq!(value("TROGNON_VERSION"), format!("\"{}\"", env!("CARGO_PKG_VERSION")));
    assert_eq!(numbers.join("."), env!("CARGO_PKG_VERSION"));
}

#[test]
fn every_function_and_value_of_the_header_is_held() {
    let (header, held) = (include_str!("../../include/trognon.h"), include_str!("../c/interface.c"));
    let code: String = header.lines().filter(|x| !x.starts_with("#define")).map(|x| x.split("//").next().unwrap().to_owned() + "\n").collect();
    let words = |text: &str| -> Vec<String> { text.split(|c: char| !c.is_alphanumeric() && c != '_').map(str::to_owned).collect() };
    let held = words(held);
    let mut seen = 0;
    for (k, _) in code.match_indices('(') {
        let name = words(&code[..k]).pop().unwrap();
        if name.starts_with("trognon_") {
            assert!(held.contains(&name), "c/interface.c does not hold {name} yet");
            seen += 1;
        }
    }
    for name in words(&code).into_iter().filter(|x| x.starts_with("TROGNON_")) {
        assert!(held.contains(&name), "c/interface.c does not hold {name} yet");
        seen += 1;
    }
    assert!(seen > 50, "only {seen} names were read");
}

extern "C" fn ignore(_: Error, _: *mut c_void) {}

/// Calls the functions in any order, with steps of any program, absurd sizes and no program at all.
fn misuse(seed: u64) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    random.bits();
    // Room for any table that is read or written here: at most 3 sizes under 4.
    let numbers = vec![0u8; 1 << 12];
    let mut rooms: Vec<Vec<u8>> = vec![];
    let mut programs: Vec<*mut trognon_tests::header::Program> = vec![];
    let (mut runs, mut lets) = (vec![], vec![Let(null()), Let(7 as *const c_void), Let(usize::MAX as *const c_void)]);
    let device = unsafe { trognon_open_device(random.below(3) as c_int - 1) };
    for _ in 0..20 + random.below(60) {
        let x: [Let; 3] = std::array::from_fn(|_| {
            // Mostly the last ones, so that some programs are right.
            let back = if random.below(4) == 0 { random.below(lets.len() as u32) } else { random.below(lets.len().min(6) as u32) };
            lets[lets.len() - 1 - back as usize]
        });
        let [a, b, c] = x;
        let count = random.below(5) as c_int - 1;
        let count = count.min(3);
        let set = random.below(8) as c_int;
        let number = [0.0, 1.0, 2.0, 3.0, 0.5, -1.0, f64::NAN, f64::INFINITY, 1e300][random.below(9) as usize];
        let of = |all: &[*mut trognon_tests::header::Program], random: &mut Random| if all.is_empty() { null_mut() } else { all[random.below(all.len() as u32) as usize] };
        unsafe {
            let new = match random.below(30) {
                0 | 1 => {
                    programs.push(trognon_begin());
                    None
                }
                2 => {
                    trognon_end(of(&programs, &mut random));
                    None
                }
                3 if !programs.is_empty() => {
                    let program = programs.swap_remove(random.below(programs.len() as u32) as usize);
                    trognon_free_program(program);
                    None
                }
                4..8 => Some(trognon_number(number)),
                8 => Some(trognon_at_most_(random.below(4))),
                9 => Some(trognon_runs()),
                10 | 11 => Some(trognon_add_(a, b)),
                12 => Some(trognon_divide_(a, b)),
                13 => Some(trognon_exp_(a)),
                14 => Some(trognon_if_(a, b, c)),
                15 | 16 => Some(trognon_in_(a)),
                17 => Some(trognon_size_of(a)),
                18 => Some(trognon_before_(a, b)),
                19 => {
                    trognon_next(a, b);
                    None
                }
                20 => Some(trognon_last(a)),
                21 => Some(trognon_at_(a, count, x.as_ptr())),
                22 => Some(trognon_for_all_(a, count, x.as_ptr())),
                23 => Some(trognon_replace_(a, b, count, x.as_ptr())),
                24 => Some(trognon_given_(set, count, x.as_ptr())),
                25 => Some(trognon_constant_(set, if random.below(4) == 0 { null() } else { numbers.as_ptr().cast() }, count, x.as_ptr())),
                26 => Some(trognon_copy(if random.below(2) == 0 { trognon_with_dependencies(a) } else { a }, if random.below(4) == 0 { null_mut() } else { device })),
                27 => {
                    runs.push(trognon_new_run(of(&programs, &mut random)));
                    None
                }
                28 => {
                    trognon_source_location(if random.below(2) == 0 { null() } else { c"here.c".as_ptr() }, random.bits() as c_int, -1);
                    None
                }
                _ => {
                    let run = if runs.is_empty() { null_mut() } else { runs[random.below(runs.len() as u32) as usize] };
                    trognon_read_from(run, a, if random.below(4) == 0 { null() } else { numbers.as_ptr().cast() });
                    rooms.push(vec![0; 1 << 12]);
                    trognon_write_to_(run, b, set, rooms.last_mut().unwrap().as_mut_ptr().cast());
                    trognon_callback_when_done(run, ignore, null_mut());
                    trognon_start(run);
                    None
                }
            };
            lets.extend(new);
        }
    }
    // A run writes in `rooms` until it is done.
    for run in runs {
        unsafe {
            let (to, ended) = channel::<(c_int, String)>();
            let to = Box::new(to);
            if trognon_start(run).code == NO_ERROR {
                trognon_callback_when_done(run, done, (&raw const *to).cast_mut().cast());
                ended.recv_timeout(NEVER).expect("a run that has started ends");
            }
            trognon_free_run(run);
        }
    }
    unsafe {
        programs.into_iter().for_each(|x| trognon_free_program(x));
        trognon_free_device(device);
    }
}

#[test]
fn wrong_use_gives_an_error_and_never_stops_the_software() {
    const HERE: &str = "wrong_use_gives_an_error_and_never_stops_the_software";
    if let Ok(range) = std::env::var("TROGNON_MISUSE") {
        let (first, count) = range.split_once('+').map(|(a, b)| (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap())).unwrap();
        for seed in first..first + count {
            println!("misuse {seed}");
            misuse(seed);
        }
        return;
    }
    // In a process of its own, so that what stops it is seen and names its program.
    let (first, count) = asked();
    let child = Command::new(std::env::current_exe().unwrap()).args([HERE, "--exact", "--nocapture"]).env("TROGNON_MISUSE", format!("{first}+{count}")).output().unwrap();
    let said = String::from_utf8_lossy(&child.stdout);
    let last = said.lines().rfind(|x| x.contains("misuse ")).unwrap_or("nothing").to_owned();
    assert!(child.status.success(), "{last} stops the software: {}\n{}", child.status, String::from_utf8_lossy(&child.stderr).lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
}
