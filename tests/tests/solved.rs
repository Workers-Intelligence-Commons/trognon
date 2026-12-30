//! The solver reads the descriptions of kernels, right and wrong, and speaks for every size (ADR 0073).

use trognon::kernel_selection::assembler::description::Description;
use trognon_tests::solver::solve;

fn text(name: &str) -> String {
    std::fs::read_to_string(format!("{}/descriptions/{name}/description.toml", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn faults(name: &str, text: &str) -> Vec<String> {
    solve(&Description::read(text, name).unwrap_or_else(|x| panic!("{name}: {x}")))
}

#[test]
fn right_descriptions_are_shown_right_for_every_size() {
    for name in ["matrix_product", "matrix_product_when_cooperative_instructions_are_available", "rms_norm", "mix", "short_convolution", "linear_attention", "attention", "chosen_lines", "packed_digits", "stretched"] {
        let start = std::time::Instant::now();
        let found = faults(name, &text(name));
        println!("{name}: {:.1} s", start.elapsed().as_secs_f64());
        assert!(found.is_empty(), "{name}:\n{}", found.join("\n"));
    }
}

/// Each of them is wrong only for some sizes: what is right, what takes its place, and what the solver has to say.
const MISTAKES: [(&str, &str, &str, &str); 22] = [
    ("matrix_product", r#"["must", "left_over", 0],"#, r#"["must", "left_over", "left_over"],"#, "never be written"),
    ("matrix_product", r#"["x6", "less", "x5", "columns"],"#, r#"["x6", "less", "x5", "right_rows"],"#, "outside of right"),
    ("matrix_product", r#"["x8", "less", "term", "terms"],"#, r#"["x8", "less", "term", "right_rows"],"#, "outside of left"),
    ("matrix_product", r#"["x20", "less", "x19", "columns"],"#, r#"["x20", "less", "x19", "right_rows"],"#, "outside of result"),
    ("matrix_product", r#"["x18", "same", "share", 0],"#, r#"["x18", "less", "share", 2],"#, "written twice"),
    ("matrix_product", r#"["count", "tiles_across", "quotient_up", "columns", "width"],"#, r#"["count", "tiles_across", "quotient", "columns", "width"],"#, "never be written"),
    ("rms_norm", r#"["must", "block_left", 0],"#, r#"["must", "block_left", "block_left"],"#, "never be written"),
    ("rms_norm", r#"["must", "part_left", 0],"#, r#"["must", "part_left", "part_left"],"#, "outside of sums"),
    ("matrix_product_when_cooperative_instructions_are_available", r#"["must", "terms_left", 0],"#, r#"["must", "terms_left", "terms_left"],"#, "outside of left"),
    ("attention", r#"["x10", "less", "i", "key"],"#, r#"["x10", "less", "i", "value"],"#, "outside of queries"),
    ("attention", r#"["x103", "less", "n", "value"],"#, r#"["x103", "less", "n", "key"],"#, "never be written"),
    ("attention", r#"["x101", "same", "crew", 0],"#, r#"["x101", "less", "crew", 2],"#, "written twice"),
    // The place is a number that a table holds.
    ("chosen_lines", r#"["x", "read", "input", "place", "column"],"#, r#"["x", "read", "input", "column", "place"],"#, "outside of input"),
    ("chosen_lines", r#"["repeat", "column", "thread", "width", 64],"#, r#"["repeat", "column", "thread", "lines", 64],"#, "outside of input"),
    ("chosen_lines", r#"["place", "read", "line", "one"],"#, r#"["place", "read", "line", "thread"],"#, "outside of line"),
    ("chosen_lines", r#"["groups", "one", "wanted"],"#, r#"["groups", "one", "lines"],"#, "outside of line"),
    // The maths say the place by a quotient and a remainder.
    ("packed_digits", r#"["second", "add", "start", 1],"#, r#"["second", "add", "start", 2],"#, "outside of packed"),
    ("packed_digits", r#"["start", "multiply", "group", 2],"#, r#"["start", "multiply", "group", 3],"#, "outside of packed"),
    ("packed_digits", r#"["x3", "multiply", "group", 8],"#, r#"["x3", "multiply", "group", 4],"#, "written twice"),
    ("packed_digits", r#"["threads", "thread", 8],"#, r#"["threads", "thread", 4],"#, "never be written"),
    // A condition leaves out the first turns that read the place.
    ("stretched", r#"["is_read", "less", 5, "count"],"#, r#"["is_read", "less", 4, "count"],"#, "outside of input"),
    ("stretched", r#"["is_late", "less", 4, "at"],"#, r#"["is_late", "less", 5, "at"],"#, "never be written"),
];

#[test]
fn a_description_with_a_mistake_is_refused() {
    for (name, right, wrong, said) in MISTAKES {
        let text = text(name);
        assert_eq!(text.matches(right).count(), 1, "{name}: {right}");
        let found = faults(name, &text.replace(right, wrong));
        println!("{wrong}\n  {}", found.join("\n  "));
        assert!(found.iter().any(|x| x.contains(said)), "{name} with {wrong}: {found:?}");
    }
}
