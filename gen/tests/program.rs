//! What a program can ask, and what it is told when it asks badly.

use trognon_gen::{
    operation,
    program::Program,
    schedule::Kind,
    text::{Mistake, MistakeKind::*},
};

const GOOD: &str = "trognon program 1
give streams half 512 x 12
give weights single 3 x 4
give scale half 512 x 1
want y = rms_norm(mix(streams, weights), scale, floor = 0.1)
";

fn read(text: &str) -> Result<Program, Mistake> {
    Program::parse(text, &operation::read(&trognon_spec::OPERATIONS).unwrap())
}

#[test]
fn only_what_is_given_needs_a_size() {
    let program = read(GOOD).unwrap();
    let y = &program.values[program.named("y").unwrap()];
    assert_eq!((y.kind, y.row, y.rows), (Kind::Half, 512, 4));
    assert_eq!(program.results, [program.named("y").unwrap()]);
    assert_eq!(program.operations[1].sizes["floor"], "0.1");
}

#[test]
fn an_operation_can_stand_in_place_of_a_value() {
    let inside = read(GOOD).unwrap();
    let apart = GOOD.replace(
        "want y = rms_norm(mix(streams, weights)",
        "m = mix(streams, weights)\nwant y = rms_norm(m",
    );
    let apart = read(&apart).unwrap();
    let steps = |p: &Program| {
        p.operations
            .iter()
            .map(|o| (o.operation.name.clone(), o.values.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(steps(&inside), steps(&apart));
    assert_eq!(inside.passages(), apart.passages());
}

/// What an operation changes is a result, even when the program does not say `want`.
#[test]
fn a_state_comes_back_under_its_name() {
    let text = "trognon program 1
give x half 80 x 5
give keep single 1 x 5
give strength single 1 x 5
give state single 8 x 64
OUT = linear_attention(x, keep, strength, state)
";
    let program = read(&text.replace("OUT", "want y, state")).unwrap();
    let names: Vec<_> = program
        .results
        .iter()
        .map(|r| program.values[*r].name.as_str())
        .collect();
    assert_eq!(names, ["y", "state"]);
    assert_eq!(
        read(&text.replace("OUT", "y, state")).unwrap().results,
        [program.named("state").unwrap()]
    );
    for out in ["want y", "want y, after"] {
        assert_eq!(
            read(&text.replace("OUT", out)).unwrap_err(),
            Mistake {
                line: 6,
                kind: WrongValues
            },
            "{out}"
        );
    }
}

#[test]
fn each_mistake_is_named_at_its_line() {
    let unknown = |name: &str| UnknownOperation(name.to_string());
    for (from, to, line, kind) in [
        (
            "program 1",
            "program 2",
            1,
            UnknownVersion {
                found: 2,
                read: &[1],
            },
        ),
        ("trognon program 1\n", "", 1, NoVersion),
        ("half 512 x 12", "half4 512 x 12", 2, NotUnderstood),
        ("give weights", "give streams", 3, NameTaken),
        ("mix(streams", "mix(stream", 5, UnknownValue),
        ("mix(", "blend(", 5, unknown("blend")),
        ("mix(", "lab.mix(", 5, unknown("lab.mix")),
        (", floor = 0.1", "", 5, WrongValues),
        ("floor = 0.1", "roof = 0.1", 5, WrongValues),
        ("mix(streams, weights)", "mix(streams)", 5, WrongValues),
        // Twelve rows are three streams for four results, not for five.
        ("3 x 4", "3 x 5", 5, SizesDoNotFit),
        ("weights single", "weights half", 5, SizesDoNotFit),
        ("want y", "y", 5, NothingWanted),
        ("want y = ", "want ", 5, NotUnderstood),
        // `scale` has one row and the result has four.
        ("want y", "want scale", 5, Overwritten),
        ("want y", "want weights", 5, SizesDoNotFit),
        ("floor = 0.1)\n", "floor = 0.1)\nwant z\n", 6, UnknownValue),
        (
            "floor = 0.1)\n",
            "floor = 0.1)\nz, y = rms_norm(y, scale, floor = 0.2)\n",
            6,
            WrongValues,
        ),
    ] {
        let mistake = read(&GOOD.replacen(from, to, 1)).unwrap_err();
        assert_eq!(
            (mistake.line, mistake.kind),
            (line, kind),
            "{from:?} -> {to:?}"
        );
    }
}

/// Each name of a value that comes from outside stands for one thing only: what was given.
#[test]
fn a_replaced_value_cannot_be_used_again() {
    let start =
        "trognon program 1\ngive x half 512 x 4\ngive w single 1 x 4\ngive s half 512 x 1\n";
    let replace = format!("{start}want x = rms_norm(mix(x, w), s, floor = 0.1)\n");
    assert!(read(&replace).is_ok());
    let again = read(&format!("{replace}want y = mix(x, w)\n")).unwrap_err();
    assert_eq!(
        again,
        Mistake {
            line: 6,
            kind: Replaced
        }
    );
    let itself = read(&format!("{start}want x = mix(x, w)\n")).unwrap_err();
    assert_eq!(
        itself,
        Mistake {
            line: 5,
            kind: Overwritten
        }
    );
}
