//! What each brick declares: how it does an operation, which pieces it needs and which it
//! gives. The generator joins kernels from this alone (ADR 0031, ADR 0032).

use crate::compose::THREADS;
use trognon_gen::{
    assembly::{Brick, Kind, Link},
    graph::{Graph, Id, Operation},
    join::{AT_COLUMN, AT_ROW, Act, Piece, Spread, Work},
};

/// Numbers of a row that a group takes at once, four for each thread.
const TURN: u32 = 4 * THREADS;

/// Rows and columns of the tiles of the matrix product, in blocks of 16.
const TILE_ROWS: [u32; 4] = [1, 2, 4, 8];
const TILE_COLUMNS: [u32; 3] = [1, 2, 4];
/// Rows of the tiles without matrix instructions. They have one column for each thread.
const PLAIN_ROWS: [u32; 3] = [4, 16, 32];

/// Every way this backend has to do an operation. None when its sizes suit no brick.
pub fn works(graph: &Graph, operation: usize) -> Vec<Work> {
    let writer = Writer {
        graph,
        name: format!("brick{operation}"),
        number: operation,
    };
    match &graph.operations[operation] {
        Operation::MatrixProduct {
            left,
            right,
            result,
        } => writer.matrix_products(*left, *right, *result),
        Operation::LinearAttention {
            input,
            keep,
            strength,
            state,
            result,
        } => writer.linear_attention([*input, *keep, *strength, *state, *result]),
        Operation::Mix {
            streams,
            weights,
            result,
        } => writer.mix(*streams, *weights, *result),
        Operation::RmsNorm {
            input,
            scale,
            floor,
            result,
        } => writer.rms_norm(*input, *scale, floor, *result),
    }
    .into_iter()
    .collect()
}

struct Writer<'a> {
    graph: &'a Graph,
    /// Set apart from the bricks of the other operations, as are the indexes.
    name: String,
    number: usize,
}

impl Writer<'_> {
    fn brick(&self, source: &str, settings: &[(&str, &dyn ToString)]) -> Vec<Brick> {
        let settings = settings
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        vec![Brick {
            name: self.name.clone(),
            source: source.to_string(),
            settings,
        }]
    }

    /// `port` is written as in the assembly language, for example `left(row, term)`.
    fn link(&self, port: &str, value: Id, row: &str, column: &str) -> Link {
        let (port, indexes) = port.trim_end_matches(')').split_once('(').unwrap();
        Link {
            brick: self.name.clone(),
            port: port.to_string(),
            indexes: indexes.split(", ").map(str::to_string).collect(),
            value: self.graph.values[value].name.clone(),
            at_row: row.to_string(),
            at_column: column.to_string(),
        }
    }

    fn index(&self, name: &str) -> String {
        format!("{name}{}", self.number)
    }

    fn run(&self, part: &str, arguments: &[&str]) -> Act {
        let arguments = arguments.iter().map(|a| a.to_string()).collect();
        Act::Run {
            brick: self.name.clone(),
            part: part.to_string(),
            arguments,
        }
    }

    fn are(&self, kind: Kind, values: &[Id]) -> bool {
        values.iter().all(|v| self.graph.values[*v].kind == kind)
    }

    fn mix(&self, streams: Id, weights: Id, result: Id) -> Vec<Work> {
        let g = self.graph;
        let (count, rows, width) = (g.row(weights), g.rows(result), g.row(result));
        let sizes =
            g.rows(streams) == rows * count && g.row(streams) == width && g.rows(weights) == rows;
        let kinds = self.are(Kind::Half4, &[streams, result]) && self.are(Kind::Single, &[weights]);
        if !sizes || !kinds || width % TURN != 0 {
            return vec![];
        }
        let first = if count == 1 {
            AT_ROW.to_string()
        } else {
            format!("{AT_ROW} * {count}")
        };
        let (row, part) = (self.index("row"), self.index("part"));
        vec![Work {
            bricks: self.brick("mix", &[("streams", &count)]),
            links: vec![
                self.link(
                    "stream(row, s, column)",
                    streams,
                    &format!("row * {count} + s"),
                    "column",
                ),
                self.link("weight(row, s)", weights, "row", "s"),
                self.link("result(row, column)", result, "row", "column"),
            ],
            on_demand: Some([row.clone(), format!("{part} * {TURN}")]),
            groups: vec![(row, rows), (part, width / TURN)],
            acts: vec![
                Act::Needs {
                    piece: turn(streams, &first, AT_COLUMN, count),
                    kept: (AT_COLUMN.to_string(), TURN),
                },
                self.run("piece", &[AT_ROW, AT_COLUMN]),
                Act::Gives(turn(result, AT_ROW, AT_COLUMN, 1)),
            ],
        }]
    }

    fn rms_norm(&self, input: Id, scale: Id, floor: &str, result: Id) -> Vec<Work> {
        let g = self.graph;
        let (rows, width) = (g.rows(input), g.row(input));
        let sizes = (g.rows(result), g.row(result)) == (rows, width) && g.row(scale) == width;
        if !sizes || !self.are(Kind::Half4, &[input, scale, result]) || width % TURN != 0 {
            return vec![];
        }
        let (row, column) = (self.index("row"), self.index("column"));
        let each = |acts| Act::Each {
            index: column.clone(),
            from: 0,
            to: width,
            by: TURN,
            acts,
        };
        vec![Work {
            bricks: self.brick("rms_norm", &[("width", &width), ("floor", &floor)]),
            links: vec![
                self.link("input(row, column)", input, "row", "column"),
                self.link("scale(column)", scale, "0", "column"),
                self.link("result(row, column)", result, "row", "column"),
            ],
            groups: vec![(row.clone(), rows)],
            on_demand: None,
            acts: vec![
                self.run("begin", &[]),
                each(vec![
                    Act::Needs {
                        piece: turn(input, &row, &column, 1),
                        kept: ("0".to_string(), width),
                    },
                    self.run("add", &[&row, &column]),
                ]),
                self.run("finish", &[]),
                each(vec![
                    self.run("piece", &[&row, &column]),
                    Act::Gives(turn(result, &row, &column, 1)),
                ]),
            ],
        }]
    }

    fn matrix_products(&self, left: Id, right: Id, result: Id) -> Vec<Work> {
        let matrix = TILE_ROWS
            .iter()
            .flat_map(|rows| TILE_COLUMNS.map(|columns| (*rows, columns)));
        let matrix = matrix.map(|(rows, columns)| {
            let settings: [(&str, &dyn ToString); 2] = [("rows", &rows), ("columns", &columns)];
            self.matrix_product(
                [left, right, result],
                "matrix_product",
                &settings,
                16 * rows,
                16 * columns,
            )
        });
        let plain = PLAIN_ROWS.iter().map(|rows| {
            self.matrix_product(
                [left, right, result],
                "matrix_product_plain",
                &[("rows", rows)],
                *rows,
                THREADS,
            )
        });
        matrix.chain(plain).flatten().collect()
    }

    fn matrix_product(
        &self,
        [left, right, result]: [Id; 3],
        source: &str,
        settings: &[(&str, &dyn ToString)],
        rows: u32,
        columns: u32,
    ) -> Option<Work> {
        let g = self.graph;
        let (terms, all_rows, all_columns) = (g.row(left), g.rows(result), g.row(result));
        let sizes = g.rows(left) == all_rows
            && g.row(right) == 16
            && g.rows(right) == all_columns / 16 * terms;
        let whole = terms % 16 == 0 && all_rows % rows == 0 && all_columns % columns == 0;
        if !sizes || !whole || !self.are(Kind::Half4, &[left, right, result]) {
            return None;
        }
        let (across, down) = (self.index("across"), self.index("down"));
        let any = |value, column: &str, columns| Piece {
            value,
            row: AT_ROW.to_string(),
            column: column.to_string(),
            rows,
            columns,
            spread: Spread::Any,
        };
        Some(Work {
            bricks: self.brick(source, &[settings, &[("terms", &terms)]].concat()),
            links: vec![
                self.link("left(row, term)", left, "row", "term"),
                self.link(
                    "right(term, column)",
                    right,
                    &format!("column / 16 * {terms} + term"),
                    "column % 16",
                ),
                self.link("result(row, column)", result, "row", "column"),
            ],
            on_demand: Some([format!("{down} * {rows}"), format!("{across} * {columns}")]),
            groups: vec![(across, all_columns / columns), (down, all_rows / rows)],
            acts: vec![
                Act::Needs {
                    piece: any(left, "0", terms),
                    kept: ("0".to_string(), terms),
                },
                self.run("tile", &[AT_ROW, AT_COLUMN]),
                Act::Gives(any(result, AT_COLUMN, columns)),
            ],
        })
    }

    fn linear_attention(&self, [input, keep, strength, state, result]: [Id; 5]) -> Vec<Work> {
        let g = self.graph;
        let (tokens, heads, key) = (g.rows(input), g.row(keep), g.row(state));
        let corrections = g.row(strength) / heads;
        let values = THREADS;
        let per_head = key + corrections * (key + values);
        let sizes = g.row(input) == heads * per_head
            && g.row(strength) == heads * corrections
            && g.rows(state) == heads * values
            && g.row(result) == heads * values
            && [keep, strength, result]
                .iter()
                .all(|v| g.rows(*v) == tokens);
        let kinds = self.are(Kind::Half4, &[input])
            && self.are(Kind::Single, &[keep, strength, state])
            && self.are(Kind::Half, &[result]);
        if !sizes || !kinds || key % 4 != 0 {
            return vec![];
        }
        let (head, token) = (self.index("head"), self.index("token"));
        let start = format!("{head} * {per_head}");
        let first_value = key + corrections * key;
        let link = |port, value, row: &str, column: String| self.link(port, value, row, &column);
        let piece = |value, column: String, columns| Piece {
            value,
            row: token.clone(),
            column,
            rows: 1,
            columns,
            spread: Spread::Any,
        };
        vec![Work {
            bricks: self.brick(
                "linear_attention",
                &[("key", &key), ("corrections", &corrections)],
            ),
            links: vec![
                link("queries(token, i)", input, "token", format!("{start} + i")),
                link(
                    "keys(token, c, i)",
                    input,
                    "token",
                    format!("{start} + {key} + c * {key} + i"),
                ),
                link(
                    "values(token, c, i)",
                    input,
                    "token",
                    format!("{start} + {first_value} + c * {values} + i"),
                ),
                link("keep(token)", keep, "token", head.clone()),
                link(
                    "strength(token, c)",
                    strength,
                    "token",
                    format!("{head} * {corrections} + c"),
                ),
                link(
                    "memory(value, i)",
                    state,
                    &format!("{head} * {values} + value"),
                    "i".to_string(),
                ),
                link(
                    "result(token, value)",
                    result,
                    "token",
                    format!("{head} * {values} + value"),
                ),
            ],
            groups: vec![(head.clone(), heads)],
            on_demand: None,
            acts: vec![
                self.run("begin", &[]),
                Act::Each {
                    index: token.clone(),
                    from: 0,
                    to: tokens,
                    by: 1,
                    acts: vec![
                        Act::Needs {
                            piece: piece(input, start.clone(), per_head),
                            kept: (start, per_head),
                        },
                        self.run("token", &[&token]),
                        Act::Gives(piece(result, format!("{head} * {values}"), values)),
                    ],
                },
                self.run("finish", &[]),
            ],
        }]
    }
}

/// 256 numbers of a row, four for each thread in turn, and the same ones of the next rows.
fn turn(value: Id, row: &str, column: &str, rows: u32) -> Piece {
    let (row, column) = (row.to_string(), column.to_string());
    Piece {
        value,
        row,
        column,
        rows,
        columns: TURN,
        spread: Spread::Turn,
    }
}
