//! What the language of schedules accepts, and what it refuses.

use trognon_gen::{
    schedule::{Kind, Place, Schedule, Step},
    text::Expression,
};

const GOOD: &str = "trognon schedule 1
kernel product from matrix_product terms=64 rows=1
memory input half4 64 x 256
here mixed half4 32 x 16                  # kept by the group
product.left(r, c) = input[r, c]
product.result(r, c) -> mixed[r - 4, c % (16 + 16)]
groups head 24
each first 0 256 16
    product.tile first, 32 * head
    wait
end
product.done
";

#[test]
fn a_schedule_is_read_whole() {
    let s = Schedule::parse(GOOD).unwrap();
    assert_eq!(s.kernels[0].settings["terms"], "64");
    assert_eq!(
        (s.values[1].place, s.values[1].kind),
        (Place::Here { rows: 16 }, Kind::Half4)
    );
    assert_eq!(s.links[1].at_column.to_string(), "c % (16 + 16)");
    assert_eq!((s.links[0].changes, s.links[1].changes), (false, true));
    assert_eq!(s.groups, [("head".to_string(), 24)]);
    let Step::Each {
        to: 256,
        by: 16,
        steps,
        ..
    } = &s.steps[0]
    else {
        panic!("{:?}", s.steps)
    };
    let Step::Run { arguments, .. } = &steps[0] else {
        panic!("{steps:?}")
    };
    assert_eq!(arguments[0], Expression::name("first"));
    assert_eq!(steps[1], Step::Wait);
    assert_eq!(s.steps.len(), 2);
}

#[test]
fn each_mistake_is_named_at_its_line() {
    for (from, to, line, words, message) in [
        (
            "schedule 1",
            "program 1",
            1,
            "trognon program 1",
            "the first line has to be",
        ),
        ("schedule 1", "schedule 7", 1, "7", "this is version 7"),
        (
            "terms=64",
            "terms=many",
            2,
            "many",
            "nothing says what `many` is",
        ),
        ("terms=64", "terms=1.", 2, ".", "a name is expected"),
        (
            "here mixed",
            "here input",
            4,
            "input",
            "`input` already stands",
        ),
        (
            "here mixed",
            "her mixed",
            4,
            "her",
            "not `her`. Did you mean `here`?",
        ),
        (
            "= input[r, c]",
            "= inptu[r, c]",
            5,
            "inptu",
            "no value is named `inptu`. Did you mean `input`?",
        ),
        (
            "product.left",
            "prodct.left",
            5,
            "prodct",
            "no line before introduces a kernel named `prodct`",
        ),
        (
            "[r, c]",
            "[r, c; discard]",
            5,
            ";",
            "`;` means nothing here",
        ),
        (
            "[r, c]",
            "[r, column]",
            5,
            "column",
            "nothing says what `column` is",
        ),
        (
            "groups head 24",
            "",
            12,
            "product.done",
            "no line says how many groups run",
        ),
        ("0 256 16", "0 256 0", 8, "0", "this `each` never ends"),
        (
            "\nend",
            "",
            8,
            "each first 0 256 16",
            "this `each` never ends",
        ),
        ("    wait", "end", 11, "", "this `end` closes nothing"),
        (
            "product.tile",
            "other.tile",
            9,
            "other",
            "no line before introduces a kernel",
        ),
    ] {
        let mistake = Schedule::parse(&GOOD.replacen(from, to, 1)).unwrap_err();
        let said = mistake.to_string();
        assert_eq!(mistake.place.line, line, "{said}");
        assert!(mistake.words() == words || words.is_empty(), "{said}");
        assert!(said.contains(message), "{said}");
    }
}

/// What is written has the brackets it needs, so that it is read back as the same calculation.
#[test]
fn a_formula_keeps_its_meaning_when_it_is_written() {
    for formula in [
        "a - (b - c)",
        "a - b - c",
        "(a + b) * c",
        "a / (b * c)",
        "a * b / c",
        "a % (b / c)",
    ] {
        let text = GOOD
            .replace("32 * head", formula)
            .replace("head 24", "a 2 b 3 c 4");
        let read = Schedule::parse(&text).unwrap();
        assert!(
            read.to_string().contains(&format!("first, {formula}\n")),
            "{read}"
        );
        assert_eq!(Schedule::parse(&read.to_string()).unwrap(), read);
    }
}
