//! What the assembly language accepts, and what it refuses.

use trognon_gen::assembly::{Composition, Kind, MistakeKind::*, Place, Step};

const GOOD: &str = "
brick product matrix_product terms=64 rows=1
memory input half4 64 x 256
here mixed half4 32 x 16                  # kept by the group
product.left(r, c) = input[r, c]
product.result(r, c) = mixed[r - first, c % (16 + 16)]
groups head 24
each first 0 256 16
    product.tile first, 32 * head
    wait
end
product.done
";

#[test]
fn a_composition_is_read_whole() {
    let c = Composition::parse(GOOD).unwrap();
    assert_eq!(c.bricks[0].settings["terms"], "64");
    assert_eq!(
        (c.values[1].place, c.values[1].kind),
        (Place::Here { rows: 16 }, Kind::Half4)
    );
    assert_eq!(c.links[1].at_column, "c % (16 + 16)");
    assert_eq!(c.groups, [("head".to_string(), 24)]);
    let Step::Each {
        to: 256,
        by: 16,
        steps,
        ..
    } = &c.steps[0]
    else {
        panic!("{:?}", c.steps)
    };
    let Step::Run { arguments, .. } = &steps[0] else {
        panic!("{steps:?}")
    };
    assert_eq!(arguments, &["first", "32 * head"]);
    assert_eq!(steps[1], Step::Wait);
    assert_eq!(c.steps.len(), 2);
}

#[test]
fn each_mistake_is_named_at_its_line() {
    for (from, to, line, kind) in [
        ("terms=64", "terms=many", 2, NotUnderstood),
        ("terms=64", "terms=1.", 2, NotUnderstood),
        ("memory input", "memory product", 3, NameTaken),
        ("= input[r, c]", "= output[r, c]", 5, UnknownValue),
        ("product.left", "prodct.left", 5, UnknownBrick),
        ("[r, c]", "[r, c; discard]", 5, NotUnderstood),
        ("groups head 24", "", 12, NoGroups),
        ("0 256 16", "0 256 0", 8, EndlessEach),
        ("\nend", "", 8, EndlessEach),
        ("    wait", "end", 11, LooseEnd),
        ("product.tile", "other.tile", 9, UnknownBrick),
    ] {
        let mistake = Composition::parse(&GOOD.replacen(from, to, 1)).unwrap_err();
        assert_eq!(
            (mistake.line, mistake.kind),
            (line, kind),
            "{from:?} -> {to:?}"
        );
    }
}
