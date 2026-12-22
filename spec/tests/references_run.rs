//! The references, run in `f64` on cases whose answer is known without them.

use trognon_spec::{attention::attention_reference, mlp::mlp_reference};

/// 1 / (1 + e^-1)
const LOGISTIC_1: f64 = 0.7310585786300049;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-15 * b.abs().max(1.0), "{a} is not {b}");
}

#[test]
fn equal_scores_give_the_mean_of_the_values() {
    let keys = vec![vec![1.0, -1.0]; 5];
    close(
        attention_reference(&vec![3.0, 3.0], &keys, &vec![1.0, 2.0, 3.0, 4.0, 10.0]),
        4.0,
    );
}

#[test]
fn two_keys_give_the_logistic_function() {
    close(
        attention_reference(&vec![1.0], &vec![vec![0.0], vec![1.0]], &vec![0.0, 1.0]),
        LOGISTIC_1,
    );
}

#[test]
fn scores_too_large_for_exp_still_work() {
    let one_query = |scores: [f64; 3], values: [f64; 3]| {
        attention_reference(
            &vec![1.0],
            &scores.map(|s| vec![s]).to_vec(),
            &values.to_vec(),
        )
    };
    close(one_query([-2000.0, 0.0, 2000.0], [5.0, 5.0, 7.0]), 7.0);
    close(one_query([2000.0, 0.0, -2000.0], [7.0, 5.0, 5.0]), 7.0);
    close(
        one_query([-2000.0, -2001.0, -4000.0], [1.0, 0.0, 0.0]),
        LOGISTIC_1,
    );
}

#[test]
fn the_bias_comes_before_the_activation() {
    // Row 1: 1*2 + 2*3 + 1 = 9. Row 2: -2 - 3 + 1 = -4, cut to 0. Result: 10*9 + 100*0.
    let (w1, b, w2) = (
        vec![vec![1.0, 2.0], vec![-1.0, -1.0]],
        vec![1.0, 1.0],
        vec![10.0, 100.0],
    );
    close(mlp_reference(&w1, &b, &w2, &vec![2.0, 3.0]), 90.0);
}
