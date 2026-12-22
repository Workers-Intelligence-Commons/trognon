//! What a brick can say of itself, and which operations it then suits.

use trognon_gen::{
    assembly::{Kind::*, MistakeKind::*},
    declare::Declaration,
    graph::{Graph, Operation::Mix},
};

/// The size `count` has the name of a port and of a setting, which keep theirs.
const BRICK: &str = "operation mix
try tile 1 2
size parts = width / (128 * tile)
size all = rows * count

brick any a_source count=count tile=tile
memory streams half4 width x all
memory weights single count x rows
memory result half4 width x rows
any.count(row, s, column) = weights[row * count + s, column]
any.result(row, column) -> result[row, column]
groups row rows part parts
ask r = row
ask c = part * 128
any.piece r, c
gives result[r, c] 1 x 128
";

fn graph(width: u32, rows: u32, all: u32) -> Graph {
    let mut graph = Graph::default();
    let streams = graph.value("a", Half4, width, all);
    let weights = graph.value("b", Single, 3, rows);
    let result = graph.value("c", Half4, width, rows);
    graph.operations = vec![Mix {
        streams,
        weights,
        result,
    }];
    graph
}

#[test]
fn sizes_come_from_the_operation() {
    let works = Declaration::parse(BRICK)
        .unwrap()
        .works(&graph(512, 5, 15), 0)
        .unwrap();
    let sizes: Vec<_> = works
        .iter()
        .map(|w| (w.groups[1].1, w.bricks[0].settings["tile"].as_str()))
        .collect();
    assert_eq!(sizes, [(4, "1"), (2, "2")]);
    assert_eq!(works[0].bricks[0].settings["count"], "3");
    assert_eq!(works[0].links[0].port, "count");
    assert_eq!(works[0].links[0].at_row, "row * 3 + s");
    assert_eq!(works[0].links[0].value, "b");
}

#[test]
fn an_operation_that_does_not_fit_gets_nothing() {
    let brick = Declaration::parse(BRICK).unwrap();
    // 384 is three pieces of 128, so only the first tile suits it.
    assert_eq!(brick.works(&graph(384, 5, 15), 0).unwrap().len(), 1);
    assert_eq!(brick.works(&graph(100, 5, 15), 0).unwrap().len(), 0);
    // The rows of the streams are not three for each result.
    assert_eq!(brick.works(&graph(512, 5, 14), 0).unwrap().len(), 0);
}

#[test]
fn a_mistake_is_named_at_its_line_in_the_declaration() {
    for (from, to, line, kind) in [
        ("try tile 1 2", "try tile", 2, NotUnderstood),
        ("memory result", "memory width", 9, NameTaken),
        ("gives result", "gives results", 16, UnknownValue),
        ("1 x 128", "1 x lots", 16, NotUnderstood),
        ("any.piece", "other.piece", 15, UnknownBrick),
    ] {
        let mistake = Declaration::parse(&BRICK.replace(from, to)).unwrap_err();
        assert_eq!((mistake.line, mistake.kind), (line, kind), "{to}");
    }
}
