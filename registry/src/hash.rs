//! SHA-256, which names every artifact (ADR 0019).

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hash(pub [u8; 32]);

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// The first 32 bits after the point of the roots of the first primes, square or cubic.
fn from_primes<const N: usize>(root: fn(f64) -> f64, power: u32) -> [u32; N] {
    let mut found = [0; N];
    let primes = (2u128..).filter(|n| (2..*n).all(|d| n % d != 0));
    for (slot, prime) in found.iter_mut().zip(primes) {
        // The root times 2^32, first near, then exact in whole numbers.
        let wanted = prime << (32 * power);
        let mut whole = (root(prime as f64) * 4294967296.0) as u128;
        while whole.pow(power) > wanted {
            whole -= 1;
        }
        while (whole + 1).pow(power) <= wanted {
            whole += 1;
        }
        *slot = whole as u32;
    }
    found
}

pub fn sha256(bytes: &[u8]) -> Hash {
    let mut state: [u32; 8] = from_primes(f64::sqrt, 2);
    let keys: [u32; 64] = from_primes(f64::cbrt, 3);
    let mut message = bytes.to_vec();
    message.push(0x80);
    message.resize((message.len() + 8).next_multiple_of(64) - 8, 0);
    message.extend((bytes.len() as u64 * 8).to_be_bytes());
    for block in message.chunks_exact(64) {
        let mut words = [0u32; 64];
        for (word, bytes) in words.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes(bytes.try_into().unwrap());
        }
        for i in 16..64 {
            let (a, b) = (words[i - 15], words[i - 2]);
            let a = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let b = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            words[i] = words[i - 16]
                .wrapping_add(a)
                .wrapping_add(words[i - 7])
                .wrapping_add(b);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (word, key) in words.iter().zip(keys) {
            let turned = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let first = h
                .wrapping_add(turned)
                .wrapping_add((e & f) ^ (!e & g))
                .wrapping_add(key)
                .wrapping_add(*word);
            let turned = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let second = turned.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            (h, g, f, e) = (g, f, e, d.wrapping_add(first));
            (d, c, b, a) = (c, b, a, first.wrapping_add(second));
        }
        for (old, new) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *old = old.wrapping_add(new);
        }
    }
    let mut hash = [0; 32];
    for (bytes, word) in hash.chunks_exact_mut(4).zip(state) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    Hash(hash)
}
