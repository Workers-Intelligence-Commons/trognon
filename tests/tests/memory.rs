//! What Trognon takes on the hardware stays under the limit, and the results do not depend on it (ADR 0054, ADR 0062).

use std::{collections::HashMap, sync::Arc};
use trognon::runtime::plan::{
    room::{Counted, Share},
    sequential::{Given, Sequential, Stop},
};
use trognon_program::{Format, Id, One, Program, Set, Two, Writing};
use trognon_reference::run::Reference;
use trognon_tests::{LONGEST, Random, author::PATIENCE, bytes, machines, say};

const LAYERS: usize = 6;
const N: usize = 64;

/// A row of numbers goes through several matrices that never change, and is added to what the run before left.
fn layers() -> (Program, Vec<Id>, Id, Id) {
    let mut w = Writing::new();
    let n = w.number(N as f64);
    let x = w.given(Set::Real(Format::Real32), &[n]);
    let (runs, zero) = (w.runs(), w.number(0.0));
    let run = w.within(runs);
    let kept = w.before(run, zero);
    let (mut now, mut matrices) = (x, vec![]);
    for _ in 0..LAYERS {
        let matrix = w.constant(Set::Real(Format::Real32), &[n, n]);
        let (i, j) = (w.within(n), w.within(n));
        let (a, b) = (w.read(matrix, &[i, j]), w.read(now, &[j]));
        let product = w.two(Two::Multiply, a, b);
        let before = w.before(j, zero);
        let next = w.two(Two::Add, before, product);
        w.next(before, next);
        let total = w.last(before);
        let value = w.one(One::Sin, total);
        now = w.for_all(value, &[i]);
        matrices.push(matrix);
    }
    let i = w.within(n);
    let (old, new) = (w.read(kept, &[i]), w.read(now, &[i]));
    let total = w.two(Two::Add, old, new);
    let result = w.for_all(total, &[i]);
    w.next(kept, result);
    (w.end().unwrap(), matrices, x, result)
}

#[test]
fn a_program_larger_than_the_memory_gives_the_same_results() {
    let (p, matrices, x, result) = layers();
    let mut random = Random(5);
    let numbers: Vec<Vec<f32>> = matrices.iter().map(|_| (0..N * N).map(|_| random.real() / 8.0).collect()).collect();
    let constants: HashMap<Id, &[u8]> = matrices.iter().copied().zip(numbers.iter().map(|x| bytes(x))).collect();
    let inputs: Vec<Vec<f32>> = (0..3).map(|_| (0..N).map(|_| random.real()).collect()).collect();
    let one = (N * N * 4) as u64;
    let given = |k: usize| Given { tables: HashMap::from([(x, bytes(&inputs[k]).to_vec())]), ..Given::default() };
    for (k, (on, _)) in machines().into_iter().enumerate() {
        let share = Arc::new(Share::default());
        let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(on, share.clone())), LONGEST, &constants).unwrap();
        assert!(share.used() >= LAYERS as u64 * one, "all the matrices fit");
        let wanted: Vec<_> = (0..3).map(|k| machine.run(&given(k), &[result]).unwrap()).collect();
        drop(machine);
        assert_eq!(share.used(), 0, "a program that goes away gives its memory back");

        // The limit is there from the start, and leaves room for some matrices only.
        for matrices in [4, 2] {
            let share = Arc::new(Share::default());
            share.set_limit(matrices * one);
            let on = machines().into_iter().nth(k).unwrap().0;
            let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(on, share.clone())), LONGEST, &constants).unwrap();
            assert_eq!(share.used(), matrices * one);
            for k in 0..3 {
                assert!(machine.run(&given(k), &[result]).unwrap() == wanted[k], "run {k} with room for {matrices} matrices");
                assert!(share.used() <= matrices * one);
            }
        }

        // The limit changes between the runs. A run without room changes nothing, and the next ones go on.
        let share = Arc::new(Share::default());
        let on = machines().into_iter().nth(k).unwrap().0;
        let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(on, share.clone())), LONGEST, &constants).unwrap();
        assert!(machine.run(&given(0), &[result]).unwrap() == wanted[0]);
        // What a run makes is always on the hardware, so one byte less than the result is not enough.
        share.set_limit((N * 4) as u64 - 1);
        assert_eq!(machine.run(&given(1), &[result]).unwrap_err(), Stop::NoRoom);
        share.set_limit(3 * one);
        assert!(machine.run(&given(1), &[result]).unwrap() == wanted[1]);
        assert!(share.used() <= 3 * one);
        share.set_limit(u64::MAX);
        assert!(machine.run(&given(2), &[result]).unwrap() == wanted[2]);
        assert!(share.used() >= LAYERS as u64 * one, "the matrices come back when there is room again");
        drop(machine);

        // With room for one matrix, the hardware can read the others from the memory of the processor, when the system gives it.
        // Then the result is right, and otherwise the run has no room. A run that succeeds is counted, so this has its own program.
        let share = Arc::new(Share::default());
        let on = machines().into_iter().nth(k).unwrap().0;
        let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(on, share.clone())), LONGEST, &constants).unwrap();
        assert!(machine.run(&given(0), &[result]).unwrap() == wanted[0]);
        share.set_limit(one);
        let found = machine.run(&given(1), &[result]);
        assert!(found == Err(Stop::NoRoom) || found.as_ref() == Ok(&wanted[1]));
        assert!(share.used() <= one || found.is_err());
    }
}

/// A table has more numbers than 32 bits count, and what is read after the first 2³² of them is right.
#[test]
fn a_table_of_more_numbers_than_32_bits_count_is_read_everywhere() {
    const COUNT: u64 = (1 << 32) + 64;
    // From the last numbers that 32 bits reach to the end of the table.
    const FROM: u64 = COUNT - 128;
    let mut w = Writing::new();
    let (n, from, most) = (w.number(COUNT as f64), w.number(FROM as f64), w.number(128.0));
    let x = w.given(Set::Real(Format::Real4), &[n]);
    let i = w.within(most);
    let place = w.two(Two::Add, from, i);
    let number = w.read(x, &[place]);
    let result = w.for_all(number, &[i]);
    let p = w.end().unwrap();
    for (on, _) in machines() {
        // The table, then a copy of it on the way there.
        if on.free_bytes() < COUNT + COUNT / 4 || on.largest_memory() < COUNT / 2 {
            say(&format!("NOT TESTED: a table of more numbers than 32 bits count, because {:?} has no room for it", on.facts()));
            continue;
        }
        let mut numbers = vec![0u8; COUNT as usize / 2];
        // The codes of 0, 1, 2 and 4, in an order that does not come back after 2³² places.
        let code = |place: u64| [0u8, 2, 4, 6][((place - FROM) * 7 % 13 % 4) as usize];
        for place in FROM..COUNT {
            numbers[place as usize / 2] |= code(place) << (place % 2 * 4);
        }
        let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
        let found = machine.run(&Given { tables: HashMap::from([(x, numbers)]), ..Given::default() }, &[result]).unwrap();
        // A number of 4 bits becomes one of 16 bits.
        let wanted: Vec<u8> = (FROM..COUNT).flat_map(|place| [0u16, 0x3C00, 0x4000, 0x4400][code(place) as usize / 2].to_le_bytes()).collect();
        assert!(found[0] == wanted);
    }
}

/// When the tables that make a program fast do not fit, it runs without them (ADR 0062).
#[test]
fn a_program_runs_without_the_tables_that_do_not_fit() {
    const LARGE: usize = 128;
    let mut w = Writing::new();
    let n = w.number(LARGE as f64);
    let x = w.given(Set::Real(Format::Real32), &[n]);
    // A large table that each result reads twice, so it has a table of its own as long as there is room.
    let (a, b) = (w.within(n), w.within(n));
    let (left, right) = (w.read(x, &[a]), w.read(x, &[b]));
    let product = w.two(Two::Multiply, left, right);
    let value = w.one(One::Sin, product);
    let table = w.for_all(value, &[a, b]);
    let (i, j) = (w.within(n), w.within(n));
    let (across, along) = (w.read(table, &[i, j]), w.read(table, &[j, i]));
    let both = w.two(Two::Add, across, along);
    let zero = w.number(0.0);
    let before = w.before(j, zero);
    let next = w.two(Two::Add, before, both);
    w.next(before, next);
    let total = w.last(before);
    let result = w.for_all(total, &[i]);
    let p = w.end().unwrap();
    let numbers: Vec<f32> = (0..LARGE).map(|k| k as f32 / 64.0).collect();
    let given = Given { tables: HashMap::from([(x, bytes(&numbers).to_vec())]), ..Given::default() };
    for (k, (_, hardware)) in machines().into_iter().enumerate() {
        let run = |limit: u64| {
            let share = Arc::new(Share::default());
            share.set_limit(limit);
            let on = machines().into_iter().nth(k).unwrap().0;
            let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(on, share.clone())), LONGEST, &HashMap::new()).unwrap();
            machine.run(&given, &[result])
        };
        let found = run((LARGE * LARGE) as u64).expect("a plan without the large table fits");
        let exact = HashMap::from([(x, numbers.iter().map(|&x| x as f64).collect())]);
        let wanted = Reference::new(&p, hardware, PATIENCE, HashMap::new()).run(&exact, &[result]).unwrap().remove(0);
        for (i, found) in found[0].chunks_exact(4).enumerate() {
            let found = f32::from_le_bytes(found.try_into().unwrap()) as f64;
            assert!(wanted.accepts(i, found), "{i}: {found}, and an error of {:e} is allowed", wanted.errors[i].error);
        }
        assert_eq!(run(64).unwrap_err(), Stop::NoRoom, "no plan fits in less than what goes in");
    }
}

/// What the runs keep for several persons takes the memory of what each one said, and not that of the one who said the most
/// (ADR 0054).
#[test]
fn the_memory_follows_what_each_person_said() {
    let used = |said: [u32; 3], k: usize| {
        let mut w = Writing::new();
        let most = w.at_most(1 << 14);
        let (person, position) = (w.given(Set::Natural, &[most]), w.given(Set::Natural, &[most]));
        let x = w.given(Set::Real(Format::Real32), &[most]);
        let (runs, zero) = (w.runs(), w.number(0.0));
        let run = w.within(runs);
        let old = w.before(run, zero);
        let all = w.replace(old, x, &[person, position]);
        w.next(old, all);
        let t = w.within(most);
        let (who, at) = (w.read(person, &[t]), w.read(position, &[t]));
        let new = w.read(all, &[who, at]);
        let result = w.for_all(new, &[t]);
        let p = w.end().unwrap();
        let share = Arc::new(Share::default());
        let on = Counted::new(machines().into_iter().nth(k).unwrap().0, share.clone());
        let mut machine = Sequential::new(p, Box::new(on), LONGEST, &HashMap::new()).unwrap();
        for (who, &count) in said.iter().enumerate() {
            let numbers: Vec<f32> = (0..count).map(|x| x as f32).collect();
            let tables = HashMap::from([(person, bytes(&vec![who as u32; count as usize]).to_vec()), (position, bytes(&(0..count).collect::<Vec<u32>>()).to_vec()), (x, bytes(&numbers).to_vec())]);
            let found = machine.run(&Given { tables, sizes: HashMap::from([(most, count)]) }, &[result]).unwrap();
            assert!(found[0] == bytes(&numbers));
        }
        share.used()
    };
    for k in 0..machines().len() {
        // As many words in all, said by one person or by the three.
        let (apart, alike) = (used([12_000, 150, 150], k), used([4_100; 3], k));
        assert!(apart <= alike, "{apart} bytes when one person says almost everything, and {alike} when all say as much");
    }
}

/// Runs that keep nothing leave the memory of the hardware as they found it (ADR 0054).
#[test]
fn runs_that_keep_nothing_leave_nothing() {
    const COUNT: usize = 1 << 16;
    let mut w = Writing::new();
    let n = w.number(COUNT as f64);
    let x = w.given(Set::Real(Format::Real32), &[n]);
    let i = w.within(n);
    let number = w.read(x, &[i]);
    let twice = w.two(Two::Add, number, number);
    let result = w.for_all(twice, &[i]);
    let p = w.end().unwrap();
    let given = Given { tables: HashMap::from([(x, bytes(&vec![1f32; COUNT]).to_vec())]), ..Given::default() };
    for ((on, _), (witness, _)) in machines().into_iter().zip(machines()) {
        let mut machine = Sequential::new(p.clone(), on, LONGEST, &HashMap::new()).unwrap();
        let mut runs = |count: usize| {
            (0..count).for_each(|_| assert!(machine.run(&given, &[result]).unwrap()[0] == bytes(&vec![2f32; COUNT])));
            witness.free_bytes()
        };
        // Another program can take memory at the same time, so a loss is looked at again. A real one comes back each time.
        let losses: Vec<u64> = (0..3).map(|_| (runs(3), runs(330))).map(|(before, after)| before.saturating_sub(after)).collect();
        assert!(losses.contains(&0), "each time, memory is lost: {losses:?} bytes");
    }
    // Between two runs that follow each other, empty memory can stay for the next one. It leaves when the program rests.
    for (on, _) in machines() {
        let share = Arc::new(Share::default());
        let mut machine = Sequential::new(p.clone(), Box::new(Counted::new(on, share.clone())), LONGEST, &HashMap::new()).unwrap();
        for _ in 0..3 {
            assert!(machine.run(&given, &[result]).unwrap()[0] == bytes(&vec![2f32; COUNT]));
        }
        machine.rest();
        assert_eq!(share.used(), 0, "a program that rests holds memory that it does not need");
    }
}

/// What one program left empty does not take the room of another one (ADR 0054).
#[test]
fn a_program_that_rests_leaves_its_room_to_the_others() {
    const COUNT: usize = 1 << 16;
    let mut w = Writing::new();
    let n = w.number(COUNT as f64);
    let x = w.given(Set::Real(Format::Real32), &[n]);
    let i = w.within(n);
    let number = w.read(x, &[i]);
    let twice = w.two(Two::Add, number, number);
    let result = w.for_all(twice, &[i]);
    let p = w.end().unwrap();
    let given = Given { tables: HashMap::from([(x, bytes(&vec![1f32; COUNT]).to_vec())]), ..Given::default() };
    for k in 0..machines().len() {
        let share = Arc::new(Share::default());
        let program = || Sequential::new(p.clone(), Box::new(Counted::new(machines().into_iter().nth(k).unwrap().0, share.clone())), LONGEST, &HashMap::new()).unwrap();
        // Room for what goes in and what comes out of one run, and no more.
        share.set_limit(2 * COUNT as u64 * 4);
        let mut first = program();
        assert!(first.run(&given, &[result]).is_ok());
        first.rest();
        let mut second = program();
        for _ in 0..2 {
            assert!(second.run(&given, &[result]).is_ok(), "the first program holds the room of the second one");
            assert!(first.run(&given, &[result]).is_ok(), "the second program holds the room of the first one");
        }
    }
}
