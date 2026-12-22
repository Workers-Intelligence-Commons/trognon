//! Numbers of 16 bits, which Rust does not have yet outside its trial versions.

/// The nearest number of 16 bits, and the even one of two equally near.
pub fn from(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let size = f32::from_bits(bits & 0x7fff_ffff);
    if size.is_nan() {
        return sign | 0x7e00;
    }
    if size >= 65520.0 {
        return sign | 0x7c00;
    }
    if size < 6.103_515_6e-5 {
        // Below the smallest full number, the steps all have the same size: 2^-24.
        return sign | (size * 16_777_216.0).round_ties_even() as u16;
    }
    let bits = size.to_bits() - (112 << 23);
    let (kept, lost) = (bits >> 13, bits & 0x1fff);
    let up = lost > 0x1000 || (lost == 0x1000 && kept & 1 == 1);
    sign | (kept + up as u32) as u16
}

pub fn to(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let (exponent, rest) = (h >> 10 & 31, (h & 0x3ff) as f32);
    match exponent {
        0 => sign * rest / 16_777_216.0,
        31 if rest == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        e => sign * (1.0 + rest / 1024.0) * 2f32.powi(e as i32 - 15),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_of_16_bits_comes_back() {
        for h in 0..=u16::MAX {
            if to(h).is_nan() {
                assert!(to(from(to(h))).is_nan());
            } else {
                assert_eq!(from(to(h)), h);
            }
        }
    }

    #[test]
    fn numbers_in_between_go_to_the_nearest_or_the_even_one() {
        for h in 0..0x7bff_u16 {
            let (low, high) = (to(h), to(h + 1));
            let middle = (low + high) / 2.0;
            assert_eq!(from(middle), h + (h & 1));
            assert_eq!(from(middle.next_down()), h);
            assert_eq!(from(middle.next_up()), h + 1);
        }
    }
}
