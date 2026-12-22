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
