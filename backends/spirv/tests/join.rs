//! When Trognon must not join two operations, although their pieces match.
//! These tests need no graphics card.

mod common;
use common::{FLOOR, Layer, Streams, ways};
use trognon_gen::assembly::{Composition, Kind::*, Step};
use trognon_gen::graph::{Graph, Id, Operation::*};

const ROWS: u32 = 4;

fn row_value(graph: &mut Graph, name: &str) -> Id {
    graph.value(name, Half4, 256, ROWS)
}

fn mix(graph: &mut Graph, streams: Id, result: Id) {
    let weights = graph.value(&format!("weights{result}"), Single, 1, ROWS);
    graph.operations.push(Mix {
        streams,
        weights,
        result,
    });
}

fn norm(graph: &mut Graph, input: Id, result: Id) {
    let scale = graph.value(&format!("scale{result}"), Half4, 256, 1);
    graph.operations.push(RmsNorm {
        input,
        scale,
        floor: FLOOR.to_string(),
        result,
    });
}

/// The numbers of kernels of each way, the smallest first.
fn kernels(graph: &Graph) -> Vec<usize> {
    let mut kernels: Vec<_> = ways(graph).iter().map(|w| w.len()).collect();
    kernels.sort();
    kernels
}

/// Three values: the input, what passes between the two operations, and the result.
fn chain() -> (Graph, [Id; 3]) {
    let mut graph = Graph::default();
    let values = ["x", "between", "y"].map(|name| row_value(&mut graph, name));
    mix(&mut graph, values[0], values[1]);
    norm(&mut graph, values[1], values[2]);
    graph.results = vec![values[2]];
    (graph, values)
}

#[test]
fn a_value_that_only_passes_can_be_joined() {
    assert_eq!(kernels(&chain().0), [1, 2]);
}

#[test]
fn a_value_that_the_program_reads_goes_to_memory() {
    let (mut graph, [_, between, _]) = chain();
    graph.results.push(between);
    assert_eq!(kernels(&graph), [2]);
}

#[test]
fn a_value_used_twice_goes_to_memory() {
    let (mut graph, [_, between, _]) = chain();
    let other = row_value(&mut graph, "other");
    norm(&mut graph, between, other);
    graph.results.push(other);
    assert_eq!(kernels(&graph), [3]);
}

/// Joined, a group would write over rows that another group has not read yet.
#[test]
fn a_result_written_over_the_input_keeps_the_operations_apart() {
    let mut graph = Graph::default();
    let [x, between] = ["x", "between"].map(|name| row_value(&mut graph, name));
    mix(&mut graph, x, between);
    norm(&mut graph, between, x);
    graph.results = vec![x];
    assert_eq!(kernels(&graph), [2]);
}

/// The input changes between the two operations: joined, both must run before the change.
#[test]
fn a_joined_kernel_runs_before_its_input_changes() {
    let mut graph = Graph::default();
    let [x, z, between, y] = ["x", "z", "between", "y"].map(|name| row_value(&mut graph, name));
    mix(&mut graph, x, between);
    mix(&mut graph, z, x);
    norm(&mut graph, between, y);
    graph.results = vec![x, y];
    let ways = ways(&graph);
    let joined = ways.iter().find(|w| w.len() == 2).unwrap();
    assert_eq!((joined[0].bricks.len(), joined[1].bricks.len()), (2, 1));
    // Apart, the first mix still comes before the change of what it reads.
    let apart = ways.iter().find(|w| w.len() == 3).unwrap();
    let at = |name: &str| apart.iter().position(|c| c.bricks[0].name == name).unwrap();
    assert!(at("mix_0") < at("mix_1"));
}

/// The threads of a group must wait for a block to be written before they read it, and for
/// everyone to be done with it before the next one takes its place. A card whose threads
/// advance together gives the right results without it, so only the composition can tell.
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
fn a_written_composition_reads_back_the_same() {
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
    for graph in [layer.both(), streams.three()] {
        for composition in ways(&graph).iter().flatten() {
            let text = composition.to_string();
            assert_eq!(
                Composition::parse(&text).as_ref(),
                Ok(composition),
                "{text}"
            );
        }
    }
}
