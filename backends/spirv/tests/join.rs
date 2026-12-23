//! When Trognon must not join two operations, although their pieces match.
//! These tests need no graphics card.

mod common;
use common::{Layer, Streams, program, ways};
use trognon_gen::{
    kernel::Kernel,
    program::Program,
    schedule::{Schedule, Step},
};
use trognon_vulkan::{glsl, known::Known};

/// A program on these values, each of 4 rows of 512 numbers.
fn rows(given: &[&str], lines: &str) -> Program {
    let given: String = given
        .iter()
        .map(|name| format!("give {name} half 512 x 4\n"))
        .collect();
    program(&format!(
        "{given}give weight single 1 x 4\ngive scale half 512 x 1\ngive single_row half 512 x 1\n{lines}"
    ))
}

/// The numbers of kernels of each way, the smallest first.
fn kernels(program: &Program) -> Vec<usize> {
    let mut kernels: Vec<_> = ways(program).iter().map(|w| w.len()).collect();
    kernels.sort();
    kernels
}

#[test]
fn a_value_that_only_passes_can_be_joined() {
    assert_eq!(
        kernels(&rows(
            &["x"],
            "between = mix(x, weight)\nwant y = rms_norm(between, scale, floor = 0.1)"
        )),
        [1, 2]
    );
}

/// What a model writes around its heavy operations goes in their kernel.
#[test]
fn formulas_are_joined_like_kernels() {
    let program = rows(
        &["x", "gate"],
        "opened = x * (gate / (1 + exp(-gate)))\nwant y = rms_norm(opened, scale, floor = 0.1) * 2 + x",
    );
    assert_eq!(kernels(&program), [1, 2, 2, 3]);
}

/// One row serves for all the others, so no group could have it from the kernel before.
#[test]
fn a_value_that_serves_for_every_row_goes_to_memory() {
    let lines = "one = scale * 2\nwant y = x * one";
    assert_eq!(kernels(&rows(&["x"], lines)), [2]);
}

#[test]
fn a_value_that_the_program_wants_goes_to_memory() {
    assert_eq!(
        kernels(&rows(
            &["x"],
            "want between = mix(x, weight)\nwant y = rms_norm(between, scale, floor = 0.1)"
        )),
        [2]
    );
}

#[test]
fn a_value_used_twice_goes_to_memory() {
    let program = rows(
        &["x"],
        "between = mix(x, weight)\nwant y = rms_norm(between, scale, floor = 0.1)\nwant other = rms_norm(between, scale, floor = 0.1)",
    );
    assert_eq!(kernels(&program), [3]);
}

/// Joined, a group would write over rows that another group has not read yet.
#[test]
fn a_result_written_over_the_input_keeps_the_operations_apart() {
    assert_eq!(
        kernels(&rows(
            &["x"],
            "between = mix(x, weight)\nwant x = rms_norm(between, scale, floor = 0.1)"
        )),
        [2]
    );
}

/// The input changes between the two operations: joined, both must run before the change.
#[test]
fn a_joined_kernel_runs_before_its_input_changes() {
    let program = rows(
        &["x", "z"],
        "between = mix(x, weight)\nwant x = mix(z, weight)\nwant y = rms_norm(between, scale, floor = 0.1)",
    );
    let ways = ways(&program);
    let joined = ways.iter().find(|w| w.len() == 2).unwrap();
    assert_eq!((joined[0].kernels.len(), joined[1].kernels.len()), (2, 1));
    // Apart, the first mix still comes before the change of what it reads.
    let apart = ways.iter().find(|w| w.len() == 3).unwrap();
    let at = |name: &str| {
        apart
            .iter()
            .position(|c| c.kernels[0].name == name)
            .unwrap()
    };
    assert!(at("mix_0") < at("mix_1"));
}

/// The threads of a group must wait for a block to be written before they read it, and for
/// everyone to be done with it before the next one takes its place. A card whose threads
/// advance together gives the right results without it, so only the schedule can tell.
#[test]
fn a_block_kept_by_the_group_is_waited_for_on_both_sides() {
    let layer = Layer {
        tokens: 64,
        terms: 16,
        heads: 2,
        key: 64,
        corrections: 1,
    };
    let ways = ways(&layer.both());
    let joined: Vec<_> = ways.iter().filter(|w| w.len() == 1).collect();
    assert!(!joined.is_empty());
    for way in joined {
        let blocks = way[0].steps.iter().find_map(|step| match step {
            Step::Each { steps, .. } => Some(steps),
            _ => None,
        });
        let blocks = blocks.unwrap();
        assert!(
            matches!(
                blocks[..],
                [Step::Each { .. }, Step::Wait, Step::Each { .. }, Step::Wait]
            ),
            "{blocks:?}"
        );
    }
}

/// What Trognon writes is a text of the language like any other, so a person can take it,
/// change it and give it back.
#[test]
fn a_written_schedule_reads_back_the_same() {
    let layer = Layer {
        tokens: 64,
        terms: 16,
        heads: 2,
        key: 64,
        corrections: 1,
    };
    let streams = Streams {
        rows: 4,
        width: 512,
        streams: 3,
    };
    let formulas = rows(
        &["x"],
        "want y = -(x - 1) / (2 / x) - (3 - x * (1 + x)) * max(x, -max(x, -single_row))",
    );
    for program in [layer.both(), streams.three(), formulas] {
        for schedule in ways(&program).iter().flatten() {
            let text = schedule.to_string();
            assert_eq!(Schedule::parse(&text).as_ref(), Ok(schedule), "{text}");
        }
    }
}

/// Trognon ignores a new file that nobody added to the list, and nothing else would say so.
#[test]
fn every_operation_and_kernel_in_the_folders_is_known() {
    let texts = |folder: &str| -> Vec<String> {
        let files = std::fs::read_dir(format!("{}/{folder}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        files
            .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
            .collect()
    };
    for text in texts("../../spec/operations") {
        assert!(trognon_spec::OPERATIONS.contains(&&text[..]), "{text}");
    }
    let kernels = texts("kernels");
    assert_eq!(kernels.len(), Known::own().kernels.len());
    for text in kernels {
        let kernel = Kernel::parse(&text, &Known::own().operations).unwrap();
        // A kernel that uses an unknown feature would never run.
        let feature = |u: &String| glsl::FEATURES.iter().any(|f| f == u);
        assert!(kernel.uses.iter().all(feature), "{text}");
        let known = |k: &Kernel| format!("{k:?}") == format!("{kernel:?}");
        assert!(Known::own().kernels.iter().any(known), "{text}");
    }
}

/// The powers of two of small numbers are in the schedule too, before the numbers they scale.
#[test]
fn a_schedule_with_small_numbers_is_read_back_the_same() {
    let program = program(
        "give x half 512 x 4\ngive powers power 16 x 1024\ngive right eighth 512 x 1024 scaled by powers\nwant y = rms_norm(matrix_product(x, right), right_scale, floor = 0.1)"
            .replace("give x", "give right_scale half 1024 x 1\ngive x")
            .as_str(),
    );
    for schedule in ways(&program).concat() {
        let text = schedule.to_string();
        assert_eq!(Schedule::parse(&text).unwrap(), schedule, "{text}");
    }
}

/// A kernel that gives the whole array to an instruction would read the codes of small numbers as
/// if they were numbers of 16 bits.
#[test]
fn small_numbers_only_go_to_kernels_that_read_each_number() {
    let with = |kind: &str| {
        let text = format!(
            "give x half 512 x 16\ngive powers power 16 x 1024\ngive right {kind}\nwant y = matrix_product(x, right)"
        );
        let ways = ways(&program(&text)).concat();
        let sources = ways.iter().map(|s| s.kernels[0].source.clone());
        sources.collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(with("half 512 x 1024").len(), 2);
    let small = with("eighth 512 x 1024 scaled by powers");
    assert_eq!(small.into_iter().collect::<Vec<_>>(), ["matrix_product"]);
}

/// When an operation takes the same value twice, a schedule still describes this value once.
#[test]
fn a_value_read_in_two_places_is_in_a_schedule_once() {
    let program = program(
        "give q half 256 x 3\ngive values half 128 x 3\ngive keep single 2 x 3\ngive state single 128 x 128\nwant y, state = linear_attention(q, q, values, keep, keep, state)",
    );
    for schedule in ways(&program).concat() {
        let mut names: Vec<_> = schedule.values.iter().map(|v| &v.name).collect();
        names.sort();
        assert_eq!(names, ["keep", "q", "state", "values", "y"]);
    }
}
