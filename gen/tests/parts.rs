//! How a program is cut in parts, and how the fastest whole is found from their times.

use std::time::Duration;
use trognon_gen::{
    kernel::Kernel,
    operation,
    parts::{Part, fastest, parts},
    program::Program,
};

const KERNELS: [&str; 2] = [
    include_str!("../../backends/spirv/kernels/mix.kernel"),
    include_str!("../../backends/spirv/kernels/rms_norm.kernel"),
];

fn cut(lines: &str) -> (Program, Vec<Part>) {
    let operations = operation::read(&trognon_spec::OPERATIONS).unwrap();
    let given = "give x half 256 x 4\ngive w single 1 x 4\ngive s half 256 x 1\n";
    let program =
        Program::parse(&format!("trognon program 1\n{given}{lines}"), &operations).unwrap();
    let kernels = KERNELS.map(|text| Kernel::parse(text, &operations).unwrap());
    let works = |o| kernels.iter().flat_map(|k| k.works(&program, o)).collect();
    let works: Vec<_> = (0..program.operations.len()).map(works).collect();
    let parts = parts(&program, &works);
    (program, parts)
}

/// `layers` times a mix then a norm, each one on what the one before gives.
fn layers(layers: usize) -> (Program, Vec<Part>) {
    let mut text = String::new();
    let mut value = "x".to_string();
    for layer in 1..=layers {
        let want = if layer == layers { "want " } else { "" };
        text += &format!("{want}y_{layer} = rms_norm(mix({value}, w), s, floor = 0.1)\n");
        value = format!("y_{layer}");
    }
    cut(&text)
}

/// The least time among all the ways to hold each operation once, found by trying them all.
fn by_hand(
    operations: usize,
    parts: &[Part],
    times: &[Option<Duration>],
    done: &mut Vec<usize>,
) -> Option<Duration> {
    let Some(next) = (0..operations).find(|o| !done.contains(o)) else {
        return Some(Duration::ZERO);
    };
    let mut best: Option<Duration> = None;
    for (part, time) in parts.iter().zip(times) {
        let fits =
            part.operations.contains(&next) && !part.operations.iter().any(|o| done.contains(o));
        if let (true, Some(time)) = (fits, time) {
            let length = done.len();
            done.extend(&part.operations);
            let rest = by_hand(operations, parts, times, done);
            done.truncate(length);
            best = [best, rest.map(|r| r + *time)].into_iter().flatten().min();
        }
    }
    best
}

#[test]
fn the_fastest_whole_is_the_best_of_all_the_ways() {
    let (program, parts) = layers(3);
    assert!(parts.iter().any(|p| p.operations.len() > 1));
    let mut seed = 1u64;
    for _ in 0..300 {
        let mut draw = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 40
        };
        // Some parts do not run on this machine.
        let times: Vec<_> = parts
            .iter()
            .map(|_| (draw() % 5 > 0).then(|| Duration::from_nanos(1 + draw() % 1000)))
            .collect();
        let best = by_hand(6, &parts, &times, &mut vec![]);
        let found = fastest(&program, &parts, &times);
        assert_eq!(found.as_ref().map(|f| f.1), best);
        if let Some((chosen, sum)) = found {
            assert_eq!(sum, chosen.iter().map(|p| times[*p].unwrap()).sum());
            // Each operation once and, in a chain, in the order of the program.
            let order: Vec<_> = chosen
                .iter()
                .flat_map(|p| parts[*p].operations.clone())
                .collect();
            assert_eq!(order, [0, 1, 2, 3, 4, 5]);
        }
    }
}

/// The number of ways doubles or more with each layer. The number of parts must not.
#[test]
fn a_long_program_has_few_parts() {
    let count = |n| layers(n).1.len();
    let (ten, twenty, forty) = (count(10), count(20), count(40));
    assert_eq!(forty - twenty, 2 * (twenty - ten));
    let (program, parts) = layers(40);
    let times = vec![Some(Duration::from_nanos(1)); parts.len()];
    assert!(fastest(&program, &parts, &times).is_some());
}

/// Two layers give the same text once their names are gone, so one measurement serves both.
#[test]
fn two_layers_alike_have_the_same_plain_schedule() {
    let (_, parts) = cut("a = mix(x, w)\nwant b = mix(a, w)");
    let of = |operation| {
        let part = parts.iter().find(|p| p.operations == [operation]).unwrap();
        part.schedule.plain()
    };
    let ((first, names), (second, others)) = (of(0), of(1));
    assert_eq!(first, second);
    assert_eq!(
        (names, others),
        (
            vec!["x".into(), "w".into(), "a".into()],
            vec!["a".into(), "w".into(), "b".into()] as Vec<String>
        )
    );
}
