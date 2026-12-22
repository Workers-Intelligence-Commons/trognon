//! The numbers that the standard gives for its formats.

use trognon_spec::formats::{eighth, power, quarter};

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
