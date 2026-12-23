//! Numbers of 8 and 4 bits, and the powers of two that scale them. They follow the formats E4M3,
//! E2M1 and E8M0 of the Open Compute Project (OCP Microscaling Formats, version 1.0).

/// A sign, 4 bits of exponent and 3 of fraction. Nothing for the codes that hold no number.
pub fn quarter(code: u8) -> Option<f64> {
    let (exponent, fraction) = (code as i32 >> 3 & 15, (code & 7) as f64);
    if code & 127 == 127 {
        return None;
    }
    let size = match exponent {
        0 => fraction / 8.0 * 2f64.powi(-6),
        _ => (1.0 + fraction / 8.0) * 2f64.powi(exponent - 7),
    };
    Some(if code & 128 != 0 { -size } else { size })
}

/// A sign, 2 bits of exponent and 1 of fraction, in the low bits.
pub fn eighth(code: u8) -> f64 {
    let (exponent, fraction) = (code as i32 >> 1 & 3, (code & 1) as f64);
    let size = match exponent {
        0 => fraction / 2.0,
        _ => (1.0 + fraction / 2.0) * 2f64.powi(exponent - 1),
    };
    if code & 8 != 0 { -size } else { size }
}

/// Nothing for the code that holds no number.
pub fn power(code: u8) -> Option<f64> {
    (code != 255).then(|| 2f64.powi(code as i32 - 127))
}

/// The code whose number is the nearest to `x`. When `x` is too large, it is the code of the largest
/// number of the format, with the same sign. When two numbers are as near, the one whose code is
/// even is chosen, as the standard says.
pub fn nearest_quarter(x: f64) -> u8 {
    nearest(x.clamp(-448.0, 448.0), 0..=255, |c| c % 2, quarter)
}

pub fn nearest_eighth(x: f64) -> u8 {
    nearest(x.clamp(-6.0, 6.0), 0..=15, |c| c % 2, |c| Some(eighth(c)))
}

/// The same for powers of two, except that the smaller one is chosen when two are as near. A number
/// that is not above zero gives the smallest power.
pub fn nearest_power(x: f64) -> u8 {
    nearest(x.clamp(0.0, 2f64.powi(127)), 0..=254, |_| 0, power)
}

fn nearest(
    x: f64,
    codes: std::ops::RangeInclusive<u8>,
    tie: impl Fn(u8) -> u8,
    number: impl Fn(u8) -> Option<f64>,
) -> u8 {
    let far = |c: u8| number(c).map(|n| (c, (n - x).abs(), tie(c)));
    let closer = |a: &(u8, f64, u8), b: &(u8, f64, u8)| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2));
    codes.filter_map(far).min_by(closer).expect("a code").0
}
