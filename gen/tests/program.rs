//! What a program can ask, and what it is told when it asks badly.

use trognon_gen::{
    mistake::{Mistake, MistakeKind::*, Place},
    operation,
    program::Program,
    schedule::Kind,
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
    for (out, message) in [
        (
            "want y",
            "line 6, column 6: `linear_attention` gives 2 results (`result` and `state`), but 1 is named here
  want y = linear_attention(x, keep, strength, state)
       ^",
        ),
        (
            "want y, after",
            "line 6, column 9: this result has to be named `state`, because `linear_attention` changes the value `state`
  want y, after = linear_attention(x, keep, strength, state)
          ^^^^^",
        ),
    ] {
        let mistake = read(&text.replace("OUT", out)).unwrap_err();
        assert_eq!(mistake.to_string(), message);
    }
    let inside = text.replace(
        "OUT = linear_attention(x, keep, strength, state)",
        "want y = mix(linear_attention(x, keep, strength, state), keep)",
    );
    let inside = read(&inside).unwrap_err();
    assert_eq!(inside.words(), "linear_attention");
}

/// Everything someone can write wrong, with the words that are underlined and what is said.
#[test]
fn each_mistake_says_where_it_is_and_what_is_wrong() {
    for (from, to, line, words, message) in [
        (
            "program 1",
            "program 2",
            1,
            "2",
            "this is version 2 of the language, and this Trognon reads version 1",
        ),
        (
            "trognon program 1\n",
            "",
            1,
            "give streams half 512 x 12",
            "the first line has to be `trognon program` and a version, for example `trognon program 1`",
        ),
        (
            "give weights",
            "giv weights",
            3,
            "giv",
            "`give`, `want`, or a name and `=` is expected here, not `giv`. Did you mean `give`?",
        ),
        (
            "half 512 x 12",
            "hafl 512 x 12",
            2,
            "hafl",
            "`half` or `single` is expected here",
        ),
        (
            "half 512 x 12",
            "half 512, 12",
            2,
            ",",
            "`x` is expected here",
        ),
        (
            "half 512 x 12",
            "half 512 x",
            2,
            "",
            "a number is expected here",
        ),
        (
            "half 512 x 12",
            "half 512 x 1.5",
            2,
            "1.5",
            "a whole number is expected here",
        ),
        (
            "half 512 x 12",
            "half 512 x 0",
            2,
            "0",
            "a number above 0 is expected here",
        ),
        (
            "half 512 x 12",
            "half 512 x 5000000000",
            2,
            "5000000000",
            "5000000000 is too large, the most is 4294967295",
        ),
        (
            "half 512 x 12",
            "half 512 x 12 13",
            2,
            "13",
            "the end of the line is expected here",
        ),
        (
            "give weights",
            "give Weights",
            3,
            "W",
            "`W` means nothing here. Names are written with the letters a to z, digits and `_`",
        ),
        (
            "give weights",
            "give my__weights",
            3,
            "my__weights",
            "`my__weights` cannot be a name, because it has two `_` in a row or one at its end",
        ),
        (
            "give weights",
            "give streams",
            3,
            "streams",
            "`streams` already stands for something else",
        ),
        (
            "mix(streams",
            "mix(stream",
            5,
            "stream",
            "no value is named `stream`. Did you mean `streams`?",
        ),
        ("mix(streams", "mix(x", 5, "x", "no value is named `x`"),
        (
            "rms_norm(",
            "rsm_norm(",
            5,
            "rsm_norm",
            "no operation is named `rsm_norm`. Did you mean `rms_norm`?",
        ),
        (
            "mix(",
            "lab.mix(",
            5,
            "lab.mix",
            "no operation is named `lab.mix`",
        ),
        (
            "streams, weights)",
            "streams weights)",
            5,
            "weights",
            "`,` or `)` is expected here",
        ),
        (
            "floor = 0.1)",
            "floor = 0.1",
            5,
            "",
            "`,` or `)` is expected here",
        ),
        (
            ", floor = 0.1",
            "",
            5,
            "rms_norm(mix(streams, weights), scale)",
            "`rms_norm` needs the number `floor`, for example `floor = 0.5`",
        ),
        (
            "floor = 0.1",
            "roof = 0.1",
            5,
            "roof",
            "`rms_norm` has no number named `roof`, its number is `floor`",
        ),
        (
            "floor = 0.1",
            "floor = 0.1, floor = 0.2",
            5,
            "floor",
            "`floor` already has a number here",
        ),
        (
            "weights), scale",
            "weights, floor = 1), scale",
            5,
            "floor",
            "`mix` has no number named `floor`, and needs none",
        ),
        (
            "mix(streams, weights)",
            "mix(streams)",
            5,
            "mix(streams)",
            "`mix` takes 2 values (`streams` and `weights`), but 1 is here",
        ),
        // Twelve rows are three streams for four results, not for five.
        (
            "3 x 4",
            "3 x 5",
            5,
            "weights",
            "`weights` has 3 numbers in a row and 5 rows, so `streams` needs 15 rows (3 x 5), but it has 12",
        ),
        (
            "scale half 512",
            "scale half 256",
            5,
            "scale",
            "`mix(streams, weights)` has 512 numbers in a row, so `scale` needs 512 numbers in a row, but it has 256",
        ),
        (
            "scale half 512 x 1",
            "scale half 512 x 4",
            5,
            "scale",
            "`scale` needs 1 row, but it has 4",
        ),
        (
            "weights single",
            "weights half",
            5,
            "weights",
            "`mix` needs `weights` to be `single`, but it is `half`",
        ),
        (
            "want y",
            "y",
            5,
            "",
            "the program wants no result, a line has to start with `want`",
        ),
        ("want y = ", "want ", 5, "(", "`=` is expected here"),
        (
            "want y",
            "want scale",
            5,
            "scale",
            "this result cannot take the place of `scale`, because its own calculation reads `scale`",
        ),
        (
            "floor = 0.1)\n",
            "floor = 0.1)\nwant z\n",
            6,
            "z",
            "no value is named `z`",
        ),
        (
            "floor = 0.1)\n",
            "floor = 0.1)\nwant streams = mix(y, weights)\n",
            6,
            "weights",
            "`weights` has 3 numbers in a row and 4 rows, so `y` needs 12 rows (3 x 4), but it has 4",
        ),
        (
            "floor = 0.1)\n",
            "floor = 0.1)\nwant streams = rms_norm(y, scale, floor = 1)\n",
            6,
            "streams",
            "this result is half 512 x 4, so it cannot take the place of `streams`, which is half 512 x 12. Give it another name",
        ),
        (
            "floor = 0.1)\n",
            "floor = 0.1)\nz, y = rms_norm(y, scale, floor = 0.2)\n",
            6,
            "z, y",
            "`rms_norm` gives 1 result (`result`), but 2 are named here",
        ),
    ] {
        let mistake = read(&GOOD.replacen(from, to, 1)).unwrap_err();
        let said = mistake.to_string();
        let told = (
            mistake.place.line,
            mistake.words(),
            mistake.kind.to_string(),
        );
        assert_eq!(
            told,
            (line, words.to_string(), message.to_string()),
            "\n{said}"
        );
    }
}

#[test]
fn a_mistake_shows_the_line_with_the_place_underlined() {
    // A tab and letters of several bytes come before the place.
    let text = GOOD
        .replace("give weights", "give\tweights")
        .replace("3 x 4", "3 é 4");
    assert_eq!(
        read(&text).unwrap_err().to_string(),
        "line 3, column 23: `é` means nothing here. Names are written with the letters a to z, digits and `_`\n  give\tweights single 3 é 4\n      \t                 ^"
    );
    // Something is missing after the last word.
    let text = GOOD.replace("half 512 x 12", "half 512 x   # rows?");
    assert_eq!(
        read(&text).unwrap_err().to_string(),
        "line 2, column 25: a number is expected here\n  give streams half 512 x   # rows?\n                          ^"
    );
}

/// Whatever comes after it, and even on the same line.
#[test]
fn the_first_mistake_is_the_one_told() {
    for (text, words) in [
        (
            GOOD.replace("mix(", "blend(").replace("floor", "Floor"),
            "blend",
        ),
        (GOOD.replace("3 x 4", "3 y 4") + "want É\n", "y"),
        (GOOD.replace("streams half", "streams; hafl"), ";"),
        (GOOD.replace("program 1", "program É"), "É"),
    ] {
        let mistake = read(&text).unwrap_err();
        assert_eq!(mistake.words(), words, "{mistake}");
    }
}

/// The formula is one of the operation, and the text does not name what it calculates.
#[test]
fn a_size_that_cannot_be_is_explained() {
    let text = "trognon program 1\ngive a half 32 x 4\ngive b half 16 x 37\nwant c = matrix_product(a, b)\n";
    let mistake = read(text).unwrap_err();
    assert_eq!(mistake.words(), "b");
    assert_eq!(
        mistake.kind.to_string(),
        "`b` has 37 rows and `a` has 32 numbers in a row, so `columns`, a size of `matrix_product`, would have to be 37 / 32 x 16, which is not a possible size"
    );
}

/// The text comes from outside, so nothing in it may stop the software that reads it.
#[test]
fn operations_inside_one_another_have_a_limit() {
    let nested = |n: usize| {
        let (open, close) = ("mix(".repeat(n), ", w)".repeat(n));
        read(&format!(
            "trognon program 1\ngive x half 8 x 4\ngive w single 1 x 4\nwant y = {open}x{close}\n"
        ))
    };
    assert!(nested(60).is_ok());
    assert_eq!(nested(100_000).unwrap_err().kind, TooDeep);
}

/// Each name of a value that comes from outside stands for one thing only: what was given.
#[test]
fn a_replaced_value_cannot_be_used_again() {
    let start =
        "trognon program 1\ngive x half 512 x 4\ngive w single 1 x 4\ngive s half 512 x 1\n";
    let replace = format!("{start}want x = rms_norm(mix(x, w), s, floor = 0.1)\n");
    assert!(read(&replace).is_ok());
    let again = read(&format!("{replace}want y = mix(x, w)\n")).unwrap_err();
    let place = Place {
        line: 6,
        column: 14,
        length: 1,
    };
    assert_eq!(
        (again.place, again.kind),
        (place, Replaced("x".to_string()))
    );
    let itself = read(&format!("{start}want x = mix(x, w)\n")).unwrap_err();
    let place = Place {
        line: 5,
        column: 6,
        length: 1,
    };
    assert_eq!(
        (itself.place, itself.kind),
        (place, Overwritten("x".to_string()))
    );
}
