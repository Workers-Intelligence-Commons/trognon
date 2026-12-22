//! What the language of schedules accepts, and what it refuses.

use trognon_gen::{
    schedule::{Kind, Place, Schedule, Step},
    text::{Expression, MistakeKind::*},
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
    for (from, to, line, kind) in [
        ("trognon schedule 1", "", 2, NoVersion),
        ("schedule 1", "program 1", 1, NoVersion),
        (
            "schedule 1",
            "schedule 7",
            1,
            UnknownVersion {
                found: 7,
                read: &[1],
            },
        ),
        ("terms=64", "terms=many", 2, UnknownName("many".to_string())),
        ("terms=64", "terms=1.", 2, NotUnderstood),
        ("here mixed", "here input", 4, NameTaken),
        ("= input[r, c]", "= output[r, c]", 5, UnknownValue),
        ("product.left", "prodct.left", 5, UnknownKernel),
        ("[r, c]", "[r, c; discard]", 5, NotUnderstood),
        (
            "[r, c]",
            "[r, column]",
            5,
            UnknownName("column".to_string()),
        ),
        ("groups head 24", "", 12, NoGroups),
        ("0 256 16", "0 256 0", 8, EndlessEach),
        ("\nend", "", 8, EndlessEach),
        ("    wait", "end", 11, LooseEnd),
        ("product.tile", "other.tile", 9, UnknownKernel),
    ] {
        let mistake = Schedule::parse(&GOOD.replacen(from, to, 1)).unwrap_err();
        assert_eq!(
            (mistake.line, mistake.kind),
            (line, kind),
            "{from:?} -> {to:?}"
        );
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
