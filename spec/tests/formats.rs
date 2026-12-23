//! The numbers that the standard gives for its formats, and which of them stores another number.

use trognon_spec::formats::{
    eighth, nearest_eighth, nearest_power, nearest_quarter, power, quarter,
};
use trognon_spec::tolerance;

#[test]
fn eighths_are_the_sixteen_numbers_of_the_standard() {
    let positive = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
    for (code, number) in positive.into_iter().enumerate() {
        assert_eq!(eighth(code as u8), number);
        assert_eq!(eighth(code as u8 + 8), -number);
    }
}

#[test]
fn quarters_have_the_limits_of_the_standard() {
    for (code, number) in [
        (0x00, 0.0),
        (0x01, 1.0 / 512.0),
        (0x07, 7.0 / 512.0),
        (0x08, 1.0 / 64.0),
        (0x38, 1.0),
        (0x7e, 448.0),
        (0xb8, -1.0),
        (0xfe, -448.0),
    ] {
        assert_eq!(quarter(code), Some(number), "{code:#x}");
    }
    assert_eq!((quarter(0x7f), quarter(0xff)), (None, None));
}

#[test]
fn powers_have_the_limits_of_the_standard() {
    assert_eq!(power(127), Some(1.0));
    assert_eq!(power(0), Some(2f64.powi(-127)));
    assert_eq!(power(254), Some(2f64.powi(127)));
    assert_eq!(power(255), None);
}

#[test]
fn a_number_is_stored_as_the_nearest_one_of_its_format() {
    for code in (0..=255).filter(|c| c & 127 != 127) {
        let number = quarter(code).unwrap();
        assert_eq!(quarter(nearest_quarter(number)), Some(number));
    }
    for (x, stored) in [
        (0.24, 0.0),
        (0.26, 0.5),
        (2.4, 2.0),
        (-4.9, -4.0),
        (-5.1, -6.0),
        // In the middle, the even code is chosen.
        (0.25, 0.0),
        (0.75, 1.0),
        (2.5, 2.0),
        (5.0, 4.0),
        (3.5, 4.0),
        (7.0, 6.0),
        (f64::INFINITY, 6.0),
        (f64::NEG_INFINITY, -6.0),
    ] {
        assert_eq!(eighth(nearest_eighth(x)), stored, "{x}");
    }
    for (x, stored) in [
        (1.06, 1.0),
        (1.07, 1.125),
        (1.0625, 1.0),
        (1.1875, 1.25),
        (0.5 / 512.0, 0.0),
        (1.5 / 512.0, 2.0 / 512.0),
        (-0.6 / 512.0, -1.0 / 512.0),
        (1e9, 448.0),
        (-460.0, -448.0),
    ] {
        assert_eq!(quarter(nearest_quarter(x)), Some(stored), "{x}");
    }
    for (x, stored) in [
        (1.0, 1.0),
        (1.5, 1.0),
        (1.51, 2.0),
        (0.7, 0.5),
        (0.76, 1.0),
        (f64::INFINITY, 2f64.powi(127)),
        (0.0, 2f64.powi(-127)),
        (-3.0, 2f64.powi(-127)),
    ] {
        assert_eq!(power(nearest_power(x)), Some(stored), "{x}");
    }
}

/// A small error can only change the stored number when the right result is close to the middle
/// between two numbers of the format. Then both are accepted, and no other.
#[test]
fn a_wrong_rounding_is_refused() {
    let near = |x: f64| quarter(nearest_quarter(x)).unwrap();
    // Near 17, the numbers of the format are 16, 18 and 20.
    for (result, error, accepted) in [
        (17.4, 0.1, vec![18.0]),
        (17.05, 0.1, vec![16.0, 18.0]),
        (16.95, 0.1, vec![16.0, 18.0]),
        (16.9, 0.0, vec![16.0]),
        (1000.0, 1.0, vec![448.0]),
    ] {
        let (low, high) = tolerance::nearest(near, result, error);
        for other in (0..=255).filter_map(quarter) {
            assert_eq!(
                (low..=high).contains(&other),
                accepted.contains(&other),
                "{other} for {result} with {error}"
            );
        }
    }
}
