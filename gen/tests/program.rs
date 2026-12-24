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
give q half 8 x 5
give k half 8 x 5
give x half 64 x 5
give keep single 1 x 5
give strength single 1 x 5
give state single 8 x 64
OUT = linear_attention(q, k, x, keep, strength, state)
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
            "line 8, column 6: `linear_attention` gives 2 results (`result` and `state`), but 1 is named here
  want y = linear_attention(q, k, x, keep, strength, state)
       ^",
        ),
        (
            "want y, after",
            "line 8, column 9: this result has to be named `state`, because `linear_attention` changes the value `state`
  want y, after = linear_attention(q, k, x, keep, strength, state)
          ^^^^^",
        ),
    ] {
        let mistake = read(&text.replace("OUT", out)).unwrap_err();
        assert_eq!(mistake.to_string(), message);
    }
    let inside = text.replace(
        "OUT = linear_attention(q, k, x, keep, strength, state)",
        "want y = mix(linear_attention(q, k, x, keep, strength, state), keep)",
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
            "`half`, `single`, `whole`, `quarter`, `eighth` or `power` is expected here",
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
            "`rms_norm` has no number named `roof`, its numbers are `floor` and `groups`",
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

const FORMULA: &str = "trognon program 1
give x half 64 x 4
give gate half 64 x 4
give one single 1 x 1
give row half 64 x 1
want y = x * (gate / (1 + exp(-gate))) + one * row
";

#[test]
fn a_formula_is_an_operation_like_the_others() {
    let program = read(FORMULA).unwrap();
    let [applied] = &program.operations[..] else {
        panic!("{:?}", program.operations)
    };
    assert_eq!(applied.values, [0, 1, 2, 3, 4]);
    let y = &program.values[4];
    assert_eq!((y.kind, y.row, y.rows), (Kind::Half, 64, 4));

    let single = read(
        &FORMULA
            .replace("= x * (", "= single(x * (")
            .replace("row\n", "row)\n"),
    );
    let single = single.unwrap();
    assert_eq!(single.values[4].kind, Kind::Single);
    assert_eq!(
        single.operations[0].operation.ports[..4],
        applied.operation.ports[..4]
    );

    // Inside an operation, and around one.
    let nested = FORMULA.replace("x * (", "rms_norm(x * gate, row, floor = 0.1) * (");
    let nested = read(&nested).unwrap();
    let names: Vec<_> = nested
        .operations
        .iter()
        .map(|o| &o.operation.name[..])
        .collect();
    assert_eq!(names, ["formula", "rms_norm", "formula"]);
}

#[test]
fn a_mistake_in_a_formula_says_what_is_wrong() {
    for (from, to, words, message) in [
        (
            "exp(-gate)",
            "expp(-gate)",
            "expp",
            "no operation is named `expp`. Did you mean `exp`?",
        ),
        (
            "-gate)",
            "-gat)",
            "gat",
            "no value is named `gat`. Did you mean `gate`?",
        ),
        (
            "+ one",
            "+ x[60 to 65]",
            "x[60 to 65]",
            "`x` has 64 numbers in a row, so a part of it is for example `x[0 to 64]`",
        ),
        (
            "+ one",
            "+ x[0 to 32]",
            "x[0 to 32]",
            "`x[0 to 32]` is 32 x 4 and `x` is 64 x 4. The values of a formula need the same size, or 1 in its place",
        ),
        ("+ one", "+ + one", "+", "a name is expected here"),
        ("exp(-gate)))", "exp(-gate))", "", "`)` is expected here"),
        (
            "give gate half 64 x 4",
            "give gate half 32 x 4",
            "gate",
            "`gate` is 32 x 4 and `x` is 64 x 4. The values of a formula need the same size, or 1 in its place",
        ),
        (
            "x * (gate / (1 + exp(-gate))) + one * row",
            "1 + 2",
            "1 + 2",
            "a value, or a formula that holds one, is expected here",
        ),
        (
            "x * (",
            "2 * single(",
            "single",
            "the whole formula inside `single( )` is expected here",
        ),
        (
            "want y =",
            "want y, z =",
            "y, z",
            "`formula` gives 1 result (`result`), but 2 are named here",
        ),
    ] {
        let mistake = read(&FORMULA.replace(from, to)).unwrap_err();
        assert_eq!(
            (mistake.words(), mistake.kind.to_string().as_str()),
            (words.to_string(), message)
        );
    }
    let shifted = "trognon program 1\ngive x half 8 x 2\nwant x = x[0 to 1] + x";
    let mistake = read(shifted).unwrap_err();
    assert_eq!(mistake.kind, Overwritten("x".to_string()));
    // A text from outside must never end the program that reads it.
    for deep in [
        "(".repeat(100_000),
        "-".repeat(100_000),
        "x + ".repeat(100_000),
    ] {
        let mistake = read(&FORMULA.replace("x * (", &format!("{deep}x * ("))).unwrap_err();
        assert_eq!(mistake.kind, TooDeep);
    }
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
    let text = "trognon program 1\ngive a half 32 x 4\ngive b half 32 x 37\nwant c = matrix_product(a, b, matrices = 2)\n";
    let mistake = read(text).unwrap_err();
    assert_eq!(mistake.words(), "b");
    assert_eq!(
        mistake.kind.to_string(),
        "`b` has 37 rows, so `columns`, a size of `matrix_product`, would have to be 37 / 2, which is not a possible size"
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
    let sum = |n: usize| {
        let more = " + x".repeat(n);
        read(&format!(
            "trognon program 1\ngive x half 8 x 4\nwant y = x{more}\n"
        ))
    };
    assert!(sum(60).is_ok());
    assert_eq!(sum(100_000).unwrap_err().kind, TooDeep);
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

const CHOICE: &str = "trognon program 1
give notes single 512 x 4
give among whole 1 x 4 below 513
give x half 16 x 4
give right half 16 x 8192
chosen = choose(notes, among, count = 10)
want y = matrix_product(x[rows repeated 10], right[rows chosen by 16], matrices = 40)
want share = notes[chosen] / sum(notes[chosen])
";

#[test]
fn a_choice_fixes_the_sizes_of_what_is_read() {
    let program = read(CHOICE).unwrap();
    let shape = |name: &str| program.values[program.named(name).unwrap()].shape();
    assert_eq!(shape("chosen"), (Kind::Whole, 10, 4, Some(512)));
    assert_eq!(shape("y"), (Kind::Half, 16, 40, None));
    assert_eq!(shape("share"), (Kind::Half, 10, 4, None));
}

#[test]
fn a_mistake_in_a_choice_says_what_is_wrong() {
    for (from, to, line, words, message) in [
        (
            "count = 10",
            "count = 0",
            6,
            "choose(notes, among, count = 0)",
            "`places` would hold no number at all",
        ),
        (
            "chosen by 16",
            "chosen by 32",
            7,
            "chosen",
            "`right` has 8192 rows, so `chosen` needs numbers below 256 (8192 / 32), but its numbers are below 512",
        ),
        (
            "count = 10",
            "count = 513",
            6,
            "notes",
            "`notes` has 512 numbers in a row, so `left`, a size of `choose`, would have to be 512 - 513, which is not a possible size",
        ),
        (
            "want y = matrix_product(x[rows repeated 10], right[rows chosen by 16], matrices = 40)",
            "want y = 2 * chosen",
            7,
            "chosen",
            "`chosen` holds whole numbers, which can only say what to read in another value, for example in `x[chosen]`",
        ),
        (
            "want y = matrix_product(x[rows repeated 10], right[rows chosen by 16], matrices = 40)",
            "want y = 2 * x[chosen]",
            7,
            "chosen",
            "`x` has 16 numbers in a row, so `chosen` needs numbers below 16, but its numbers are below 512",
        ),
        (
            "want y = matrix_product(x[rows repeated 10], right[rows chosen by 16], matrices = 40)",
            "want y = 2 * notes[x]",
            7,
            "x",
            "`notes[x]` needs `x` to be `whole`, but it is `half`",
        ),
        (
            "want y = matrix_product(x[rows repeated 10], right[rows chosen by 16], matrices = 40)",
            "want y = 2 * right[rows x]",
            7,
            "x",
            "`right[rows x]` needs `x` to be `whole`, but it is `half`",
        ),
        (
            "give x half 16 x 4",
            "give x whole 16 x 4",
            4,
            "",
            "`below` is expected here",
        ),
        (
            "sum(notes[chosen])",
            "sum(notes[chosen]",
            8,
            "",
            "`)` is expected here",
        ),
    ] {
        assert!(CHOICE.contains(from), "{from}");
        let mistake = read(&CHOICE.replace(from, to)).unwrap_err();
        let told = (
            mistake.place.line,
            mistake.words(),
            mistake.kind.to_string(),
        );
        assert_eq!(told, (line, words.to_string(), message.to_string()));
    }
}

/// A line after a change reads the new numbers, so it cannot be joined with what came before.
#[test]
fn a_changed_value_can_be_read_again() {
    let text = "trognon program 1
give x half 256 x 1
give places whole 1 x 1 below 32
give memory half 256 x 32
before = memory[0 to 256] * 2
memory[rows places] = x
want after = memory + before
";
    let program = read(text).unwrap();
    let memory = program.named("memory").unwrap();
    assert_eq!(program.results[0], memory);
    // Its name already belongs to what the operation left there.
    let again = format!("{text}want memory = before + after\n");
    assert!(matches!(read(&again).unwrap_err().kind, NameTaken(name) if name == "memory"));
}

const SCALED: &str = "trognon program 1
give x half 512 x 4
give powers power 16 x 1024
give right eighth 512 x 1024 scaled by powers
want y = matrix_product(x, right)
want z = right[0 to 8] * 2
";

#[test]
fn an_operation_reads_small_numbers_like_the_others() {
    let program = read(SCALED).unwrap();
    let value = |name: &str| &program.values[program.named(name).unwrap()];
    assert_eq!(value("right").scaled.as_deref(), Some("powers"));
    assert_eq!(value("y").shape(), (Kind::Half, 1024, 4, None));
    assert_eq!(value("z").shape(), (Kind::Half, 8, 1024, None));
    read(&SCALED.replace("eighth", "quarter")).unwrap();
}

#[test]
fn a_formula_says_how_its_result_is_stored() {
    let program = read(
        "trognon program 1
give x half 5 x 4
give memory eighth 5 x 8
give places whole 1 x 4 below 8
large = single(max(x, -x))
want shared = power(large)
want small = quarter(x / shared)
memory[rows places] = eighth(small * shared)
want y = memory[rows places] * shared
",
    )
    .unwrap();
    let kind = |name: &str| program.values[program.named(name).unwrap()].kind;
    let kinds = ["large", "shared", "small", "memory", "y"].map(kind);
    let wanted = [
        Kind::Single,
        Kind::Power,
        Kind::Quarter,
        Kind::Eighth,
        Kind::Half,
    ];
    assert_eq!(kinds, wanted);
}

#[test]
fn a_mistake_in_small_numbers_says_what_is_wrong() {
    for (from, to, line, words, message) in [
        (
            "scaled by powers",
            "scaled by x",
            4,
            "x",
            "`scaled by` needs `x` to be `power`, but it is `half`",
        ),
        (
            "scaled by powers",
            "scaled by power",
            4,
            "power",
            "no value is named `power`. Did you mean `powers`?",
        ),
        (
            "512 x 1024",
            "500 x 1024",
            4,
            "500",
            "each group of 32 numbers in a row shares a power, so the length of a row has to be a multiple of 32, but it is 500",
        ),
        (
            "power 16 x 1024",
            "power 16 x 1000",
            4,
            "powers",
            "`right` has 1024 rows, so `powers` needs 1024 rows, but it has 1000",
        ),
        (
            "matrix_product(x, right)",
            "matrix_product(x, powers)",
            5,
            "powers",
            "`matrix_product` needs `powers` to be `half`, but it is `power`",
        ),
        (
            "want z = right[0 to 8] * 2",
            "give places whole 1 x 2 below 1024\nright[rows places] = eighth(x[rows repeated 1][0 to 512])",
            7,
            "right[rows places]",
            "`right` is multiplied by powers when it is read, so no result can go in it",
        ),
        (
            "right[0 to 8] * 2",
            "2 * eighth(right)",
            6,
            "eighth",
            "the whole formula inside `eighth( )` is expected here",
        ),
        (
            "want z = right[0 to 8] * 2",
            "want powers = power(x[rows repeated 256][0 to 16])",
            6,
            "powers",
            "`powers` holds the powers of another value, so nothing can change it",
        ),
        (
            "want z = right[0 to 8] * 2",
            "give places whole 1 x 4 below 1024\npowers[rows places] = power(x[0 to 16])",
            7,
            "powers[rows places]",
            "`powers` holds the powers of another value, so nothing can change it",
        ),
        (
            "give powers power 16 x 1024",
            "powers = power(x[rows repeated 256][0 to 16])",
            4,
            "powers",
            "a value that comes from outside and that no line changes is expected here",
        ),
        (
            "give right",
            "give places whole 1 x 4 below 1024\npowers[rows places] = power(x[0 to 16])\ngive right",
            6,
            "powers",
            "a value that comes from outside and that no line changes is expected here",
        ),
    ] {
        assert!(SCALED.contains(from), "{from}");
        let mistake = read(&SCALED.replacen(from, to, 1)).unwrap_err();
        let told = (
            mistake.place.line,
            mistake.words(),
            mistake.kind.to_string(),
        );
        assert_eq!(told, (line, words.to_string(), message.to_string()));
    }
}

const VIEWS: &str = "trognon program 1
give x half 64 x 6
give rows whole 2 x 2 below 3
give table whole 5 x 1 below 64
want y = x[rows rows by 2] * 1
";

/// What each way to read gives: its numbers in a row, and its rows.
#[test]
fn a_view_has_the_sizes_of_what_it_shows() {
    for (view, row, rows) in [
        ("x[rows rows]", 64, 4),
        ("x[rows rows by 2]", 64, 8),
        ("x[rows repeated 5]", 64, 30),
        ("x[8 to 24]", 16, 6),
        ("x[table]", 5, 6),
        ("x[rows rows by 2][8 to 24]", 16, 8),
        ("x[table][rows repeated 2]", 5, 12),
    ] {
        let program =
            read(&VIEWS.replace("x[rows rows by 2]", view)).unwrap_or_else(|m| panic!("{m}"));
        let y = &program.values[program.named("y").unwrap()];
        assert_eq!((y.row, y.rows), (row, rows), "{view}");
    }
    // A single row serves for every row of places.
    let one = "trognon program 1\ngive line half 64 x 1\ngive places whole 5 x 3 below 64\nwant y = line[places] * 1\n";
    let program = read(one).unwrap();
    let y = &program.values[program.named("y").unwrap()];
    assert_eq!((y.row, y.rows), (5, 3));
}

#[test]
fn a_mistake_in_a_view_says_what_is_wrong() {
    for (from, to, words, message) in [
        // Three blocks of three rows do not fit in six rows.
        (
            "by 2",
            "by 3",
            "rows",
            "`x` has 6 rows, so `rows` needs numbers below 2 (6 / 3), but its numbers are below 3",
        ),
        (
            "by 2",
            "by 4",
            "rows",
            "`x` has 6 rows, so `rows` would have to be 6 / 4, which is not a possible size",
        ),
        (
            "x[rows rows by 2]",
            "x[60 to 65]",
            "x[60 to 65]",
            "`x` has 64 numbers in a row, so a part of it is for example `x[0 to 64]`",
        ),
        (
            "x[rows rows by 2]",
            "x[rows x]",
            "x",
            "`x[rows x]` needs `x` to be `whole`, but it is `half`",
        ),
        (
            "x[rows rows by 2]",
            "x[1 to 2][3 to 4]",
            "3",
            "one choice of rows and one of numbers is expected here",
        ),
        (
            "want y = x[rows rows by 2]",
            "x[1 to 2] = x",
            "[1 to 2]",
            "the rows where the result goes, as in `[rows places]`, is expected here",
        ),
        (
            "want y = x[rows rows by 2] * 1",
            "x[rows rows] = x[rows repeated 2] * 1",
            "x[rows rows]",
            "this result cannot take the place of `x`, because its own calculation reads `x`",
        ),
        (
            "want y = x[rows rows by 2] * 1",
            "x[rows rows] = x[rows rows] * 1",
            "x[rows rows]",
            "this result cannot take the place of `x`, because its own calculation reads `x`",
        ),
        (
            "want y = x[rows rows by 2] * 1",
            "give z half 64 x 3\nx[rows rows] = z",
            "x[rows rows]",
            "this result is half 64 x 3, but the rows of `x` where it goes are half 64 x 4",
        ),
    ] {
        assert!(VIEWS.contains(from), "{from}");
        let mistake = read(&VIEWS.replace(from, to)).unwrap_err();
        let told = (mistake.words(), mistake.kind.to_string());
        assert_eq!(told, (words.to_string(), message.to_string()));
    }
}
