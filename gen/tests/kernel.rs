//! What a kernel can say of itself, and which operations it then suits.

use trognon_gen::{
    kernel::Kernel,
    operation::{self, Operations},
    program::Program,
    schedule::{Kind, Place, Schedule},
};

/// The size `count` has the name of a port and of a setting, which keep theirs.
const KERNEL: &str = "trognon kernel 1
kernel any count=count tile=tile
does mix
try tile 1 2
size parts = width / (128 * tile)

any.stream(row, s, column) = streams[row * count + s, column]
any.count(row, s) = weights[row, s]
any.result(row, column) -> result[row, column]
groups row rows part parts
ask r = row
ask c = part * 128
needs streams[r * count, c] count x 128
needs weights[r, 0] 1 x count
any.piece r, c
gives result[r, c] 1 x 128
code
# this line belongs to the code
";

fn operations() -> Operations {
    operation::read(&trognon_spec::OPERATIONS).unwrap()
}

fn works(kernel: &str, width: u32) -> Vec<Schedule> {
    let text = format!(
        "trognon program 1\ngive a half {width} x 15\ngive b single 3 x 5\nwant c = mix(a, b)"
    );
    let program = Program::parse(&text, &operations()).unwrap();
    Kernel::parse(kernel, &operations())
        .unwrap()
        .works(&program, 0)
}

#[test]
fn sizes_come_from_the_operation() {
    let works = works(KERNEL, 512);
    let sizes: Vec<_> = works
        .iter()
        .map(|w| (w.groups[1].1, w.kernels[0].settings["tile"].as_str()))
        .collect();
    assert_eq!(sizes, [(4, "1"), (2, "2")]);
    let work = &works[0];
    assert_eq!(work.kernels[0].settings["count"], "3");
    let link = &work.links[1];
    assert_eq!((link.port.as_str(), link.value.as_str()), ("count", "b"));
    assert_eq!(work.links[0].at_row.to_string(), "row * 3 + s");
    let a = &work.values[0];
    assert_eq!(
        (a.name.as_str(), a.kind, a.row, a.place),
        ("a", Kind::Half, 512, Place::Memory { rows: 15 })
    );
}

#[test]
fn the_code_is_kept_as_it_is() {
    let kernel = Kernel::parse(KERNEL, &operations()).unwrap();
    assert_eq!(kernel.code, "# this line belongs to the code\n");
}

/// Some editors end the lines in another way.
#[test]
fn the_ends_of_lines_change_nothing() {
    let other = KERNEL
        .replace('\n', "\r\n")
        .replace("\ncode\r", "\ncode  \r");
    let kernel = Kernel::parse(&other, &operations()).unwrap();
    assert_eq!(kernel.code, "# this line belongs to the code\r\n");
    assert_eq!(kernel.code_line, 18);
    assert_eq!(works(&other, 384), works(KERNEL, 384));
}

#[test]
fn the_sizes_of_a_result_come_from_what_is_read() {
    let text = "trognon operation 1\noperation lab.half\ntakes x half width x rows\nsize part = width / 2\ngives y half part x rows\n";
    assert!(operation::read(&[text]).is_ok());
    for (from, to, line) in [("part x", "past x", 5), ("width / 2", "part / 2", 4)] {
        let mistake = operation::read(&[&text.replace(from, to)]).unwrap_err();
        assert_eq!(mistake.place.line, line, "{mistake}");
    }
}

#[test]
fn an_operation_that_does_not_suit_gets_nothing() {
    // 384 is three pieces of 128, so only the first tile suits it.
    assert_eq!(works(KERNEL, 384).len(), 1);
    assert_eq!(works(KERNEL, 100).len(), 0);
    let only = KERNEL.replace("try tile", "only count = 4\ntry tile");
    assert_eq!(works(&only, 512).len(), 0);
}

#[test]
fn a_mistake_is_named_at_its_line() {
    for (from, to, line, words, message) in [
        ("kernel 1", "kernel 3", 1, "3", "this is version 3"),
        (
            "does mix",
            "does mxi",
            3,
            "mxi",
            "no operation is named `mxi`. Did you mean `mix`?",
        ),
        ("does mix", "", 1, "", "no line names the operation"),
        // Without a description, the results could be wrong, and nothing would say so (ADR 0031).
        (
            "needs weights[r, 0] 1 x count\n",
            "",
            8,
            "weights",
            "the kernel does not say which piece of `weights` it needs",
        ),
        (
            "gives result[r, c] 1 x 128\n",
            "",
            9,
            "result",
            "the kernel does not say which piece of `result` it gives",
        ),
        (
            "try tile 1 2",
            "try tile",
            4,
            "",
            "a number is expected here",
        ),
        (
            "size parts",
            "size width",
            5,
            "width",
            "`width` already stands",
        ),
        (
            "size parts = width",
            "size parts = depth",
            5,
            "depth",
            "nothing says what `depth` is",
        ),
        (
            "groups row",
            "groups width",
            10,
            "width",
            "`width` already stands",
        ),
        (
            "part * 128",
            "past * 128",
            12,
            "past",
            "nothing says what `past` is",
        ),
        (
            "any.piece",
            "other.piece",
            15,
            "other",
            "no line before introduces a kernel",
        ),
        (
            "gives result",
            "gives results",
            16,
            "results",
            "Did you mean `result`?",
        ),
    ] {
        let mistake = Kernel::parse(&KERNEL.replacen(from, to, 1), &operations()).unwrap_err();
        let said = mistake.to_string();
        assert_eq!(mistake.place.line, line, "{said}");
        assert_eq!(mistake.words(), words, "{said}");
        assert!(said.contains(message), "{said}");
    }
}
