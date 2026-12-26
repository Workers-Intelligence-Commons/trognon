//! A short name for something long, that changes with it.

/// FNV-1a, in 64 bits: it only has to see what changes by accident.
pub fn fingerprint<'a>(all: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut found: u64 = 0xCBF2_9CE4_8422_2325;
    let mut add = |x: u8| found = (found ^ x as u64).wrapping_mul(0x0100_0000_01B3);
    for bytes in all {
        // The length too, so that a byte that goes from one to the next is seen.
        (bytes.len() as u64).to_le_bytes().into_iter().chain(bytes.iter().copied()).for_each(&mut add);
    }
    format!("{found:016x}")
}
