//! What the memory of a card gives back. These tests need a graphics card, or a
//! processor that imitates one.

mod common;

/// Any number of bytes, to any place, and nothing around it.
#[test]
fn what_is_written_is_read_back() {
    let device = common::card();
    let bytes: Vec<u8> = (0..1000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let buffer = device.buffer(bytes.len()).unwrap();
    buffer.write(&bytes);
    assert_eq!(buffer.read::<u8>(), bytes);
    for (start, length) in [(0, 1000), (1, 999), (3, 15), (5, 16), (7, 33), (8, 0)] {
        let mut read = vec![0xAA; 1010];
        buffer.read_into(&mut read[start..start + length]);
        assert_eq!(read[start..start + length], bytes[..length]);
        let around = read[..start].iter().chain(&read[start + length..]);
        assert!(around.into_iter().all(|b| *b == 0xAA));
    }
}
