//! Whole numbers calculated without proof. Whoever asks for one checks it with what is proved, so a
//! mistake here stops the reference and never gives a wrong result.
//!
//! A number is a list of digits in base 2³², the smallest first.

pub fn bits(a: &[u32]) -> u64 {
    let top = a.iter().rposition(|&x| x != 0);
    top.map_or(0, |i| i as u64 * 32 + 32 - a[i].leading_zeros() as u64)
}

/// a − b, or something else when b is larger.
pub fn minus(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut borrow = 0;
    let digits = (0..a.len()).map(|i| {
        let x = a[i] as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        borrow = (x < 0) as i64;
        x as u32
    });
    short(digits.collect())
}

/// The whole part of a / 2ᵏ.
pub fn halved(a: &[u32], k: u64) -> Vec<u32> {
    let (far, near) = ((k / 32) as usize, k % 32);
    let digits = (far..a.len()).map(|i| {
        let above = *a.get(i + 1).unwrap_or(&0) as u64;
        ((above << 32 | a[i] as u64) >> near) as u32
    });
    short(digits.collect())
}

/// The whole part of a / b, found one bit at a time.
pub fn quotient(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut found = vec![0; a.len()];
    let mut left: Vec<u32> = vec![0; b.len() + 1];
    for k in (0..bits(a)).rev() {
        let (i, bit) = ((k / 32) as usize, k % 32);
        let mut carry = a[i] >> bit & 1;
        for digit in &mut left {
            (*digit, carry) = (*digit << 1 | carry, *digit >> 31);
        }
        let is_larger = (0..left.len()).rev().map(|i| (left[i], *b.get(i).unwrap_or(&0)));
        if is_larger.into_iter().find(|(x, y)| x != y).is_none_or(|(x, y)| x > y) {
            left = minus(&left, b);
            left.resize(b.len() + 1, 0);
            found[i] |= 1 << bit;
        }
    }
    short(found)
}

fn short(mut a: Vec<u32>) -> Vec<u32> {
    a.truncate(a.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1));
    a
}
