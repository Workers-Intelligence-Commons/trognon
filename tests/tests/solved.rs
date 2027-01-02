//! The solver reads the descriptions of kernels, right and wrong, and speaks for every size (ADR 0073).

use trognon::kernel_selection::kernel_descriptions::Description;
use trognon_tests::solver::{solve, solve_what};

fn text(name: &str) -> String {
    std::fs::read_to_string(format!("{}/descriptions/{name}/description.lisp", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn faults(name: &str, text: &str) -> Vec<String> {
    solve(&Description::read(text, name).unwrap_or_else(|x| panic!("{name}: {x}")))
}

#[test]
fn right_descriptions_are_shown_right_for_every_size() {
    for name in ["matrix_product", "matrix_product_when_cooperative_instructions_are_available", "rms_norm", "mix", "short_convolution", "linear_attention", "attention", "chosen_lines", "packed_digits", "blocks_of_every_row", "stretched", "choose"] {
        let start = std::time::Instant::now();
        let found = faults(name, &text(name));
        println!("{name}: {:.1} s", start.elapsed().as_secs_f64());
        assert!(found.is_empty(), "{name}:\n{}", found.join("\n"));
    }
}

/// Each of them is wrong only for some sizes: what is right, what takes its place, and what the solver has to say.
const MISTAKES: [(&str, &str, &str, &str); 22] = [
    // What is accepted lets a kernel read too far.
    ("matrix_product", "(- columns 1)) right_rows)", "(- columns 1)) (+ right_rows 1))", "outside of right"),
    ("matrix_product", "(- rows 1) together)) columns)", "(- rows 2) together)) columns)", "outside of right"),
    ("blocks_of_every_row", "17) 1) words)", "17) 2) words)", "outside of packed"),
    ("stretched", "(if (< 5 count)", "(if (< 6 count)", "outside of input"),
    ("attention", "(- rows 1)) cache_rows)", "(- rows 1)) (+ cache_rows rows))", "outside of keys"),
    // What is calculated reads too far.
    ("matrix_product", "(floor (/ r together))", "r", "outside of right"),
    ("matrix_product", "(left r k)", "(left k r)", "outside of left"),
    ("matrix_product_when_cooperative_instructions_are_available", "(floor (/ r together)) columns)", "(floor (/ r together)) terms)", "outside of right"),
    ("rms_norm", "(scale (+ (* g part) e))", "(scale (+ (* g part) part))", "outside of scale"),
    ("mix", "(stream (+ (* r streams) k) c)", "(stream (+ (* r width) k) c)", "outside of stream"),
    ("short_convolution", "(if (< (+ r k) (- taps 1))", "(if (< (+ r k) taps)", "outside of before"),
    ("short_convolution", "(input (- (+ r k) (- taps 1)) c)", "(input (- (+ r k) taps) c)", "outside of input"),
    ("attention", "(let (many (if (< (among t) rows) (among t) rows))", "(let (many (among t))", "outside of keys"),
    ("attention", "(queries t (+ (* h key) i)) (keys (+ first m) i)", "(queries t (+ (* h value) i)) (keys (+ first m) i)", "outside of queries"),
    ("packed_digits", "(+ (* 2 block) 1)", "(+ (* 2 block) 2)", "outside of packed"),
    ("packed_digits", "(- n (* 8 block))", "(- n (* 4 block))", "outside of powers"),
    ("blocks_of_every_row", "(* r (* pairs 2))", "(* (+ r 1) (* pairs 2))", "outside of packed"),
    ("stretched", "(if (< n 5)", "(if (< n 4)", "outside of input"),
    ("linear_attention", "(recursion (t (+ n 1))", "(recursion (t (+ n 2))", "outside of keep"),
    // Inside of what a recursion keeps.
    ("linear_attention", "y b)\n", "b y)\n", "outside of what a recursion keeps"),
    ("choose", "(input r q)", "(input q r)", "outside of input"),
    ("chosen_lines", "(input (line i) j)", "(input j (line i))", "outside of input"),
];

#[test]
fn a_description_with_a_mistake_is_refused() {
    for (name, right, wrong, said) in MISTAKES {
        let text = text(name);
        assert!(text.contains(right), "{name}: {right}");
        let found = faults(name, &text.replace(right, wrong));
        println!("{wrong}\n  {}", found.join("\n  "));
        assert!(found.iter().any(|x| x.contains(said)), "{name} with {wrong}: {found:?}");
    }
}

/// The same kernel with a place that is outside only behind a number under 0, or between two whole numbers.
#[test]
fn a_number_under_0_or_not_whole_can_choose_a_side() {
    let with = |value: &str| faults("one", &format!("(kernel (sizes n) (take x real_32 n) (give y real_32 (for (i n) {value})))"));
    for right in ["(if (< (x i) 0) (x i) 0)", "(if (< 0 i) (x (- i 1)) 0)", "(x (- (- 0 1) (floor (/ (+ i 1) (- 0 1)))))"] {
        let found = with(right);
        assert!(found.is_empty(), "{right}: {found:?}");
    }
    for wrong in [
        "(if (< (x i) 0) (x (+ i n)) 0)",
        "(if (< -1 i) (x (- i 1)) 0)",
        "(if (< (* -1 i) 0) (x (+ i n)) (x i))",
        "(if (< (floor (- (/ i 2) 3)) 0) (x (+ i n)) (x i))",
        "(if (< (recursion (k n) (p 0) (- p 1)) 0) (x (+ i n)) (x i))",
        "(x (+ i (* 2 (floor (/ i (- 0 2))))))",
        "(if (= (* 2 (/ i 4)) 1) (x (+ i n)) (x i))",
        "(recursion (k n) (p (x i)) (if (< 0 p) (if (< p 1) (x (+ k n)) p) p))",
    ] {
        let found = with(wrong);
        assert!(found.iter().any(|x| x.contains("outside of x")), "{wrong}: {found:?}");
    }
}

/// A description cannot be written so that it gives a number twice or never, because the indices of a result say its sizes. The solver
/// asks for both, and here the maths are changed behind the description.
#[test]
fn a_number_that_is_given_twice_or_never_is_seen() {
    let of = Description::read(&text("matrix_product"), "matrix_product").unwrap();
    let mut what = of.what(u32::MAX).unwrap();
    // The row of each number is also its column.
    what.results[0].places[1] = what.results[0].places[0];
    let found = solve_what(&of, &what);
    for said in ["given twice", "never be given", "outside of result"] {
        assert!(found.iter().any(|x| x.contains(said)), "{said}: {found:?}");
    }
}
