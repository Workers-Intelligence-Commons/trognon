use std::{fs, path::PathBuf, time::Duration};
use trognon_registry::{
    hash::sha256,
    race::{Witness, race},
    store::Store,
};

/// The examples published with the standard, FIPS 180-4, and a longer one.
#[test]
fn sha256_gives_the_published_hashes() {
    for (text, hash) in [
        (
            "",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
    ] {
        assert_eq!(sha256(text.as_bytes()).to_string(), hash);
    }
    let million = sha256(&vec![b'a'; 1_000_000]).to_string();
    assert_eq!(
        million,
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

/// Times that jump by up to a third, as on a card that also draws the screen.
#[test]
fn the_race_finds_the_fastest_and_leaves_the_slow_ones_early() {
    let speeds = [900.0, 130.0, 100.0, 5000.0, 160.0];
    let mut seed = 1u64;
    for _ in 0..200 {
        // The slowest has no rival in the second group, so it is measured to the end.
        for (groups, slowest) in [
            (vec![vec![0, 1, 2, 3, 4]], 1),
            (vec![vec![0, 1, 2, 4], vec![3]], 15),
        ] {
            let mut runs = [0; 5];
            let times = race(5, &groups, |v| {
                runs[v] += 1;
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let jump = (seed >> 40) as f64 / (1u64 << 24) as f64;
                Ok::<_, ()>(Duration::from_nanos(
                    (speeds[v] * (1.0 + jump * jump / 3.0) * 1e3) as u64,
                ))
            })
            .unwrap();
            let best = (0..5).min_by_key(|v| times[*v]).unwrap();
            assert_eq!(best, 2, "{times:?}");
            assert_eq!((runs[0], runs[3]), (1, slowest));
        }
    }
}

/// While something else uses the machine, the witness and the work both take longer.
#[test]
fn a_disturbed_measurement_is_made_again() {
    let micros = Duration::from_micros;
    let mut witness = Witness::default();
    let mut watch = |runs: &[(u64, u64)]| {
        let mut runs = runs.iter();
        let time = witness.watch(|| {
            let (witness, time) = runs.next().unwrap();
            Ok::<_, ()>((micros(*witness), micros(*time)))
        });
        (time.unwrap(), runs.len())
    };
    // Calm at once, so the second is never run.
    assert_eq!(watch(&[(100, 50), (100, 1)]), (micros(50), 1));
    assert_eq!(
        watch(&[(150, 75), (180, 90), (105, 52), (100, 1)]),
        (micros(52), 1)
    );
    // Never calm: it gives up, and keeps the calmest.
    assert_eq!(
        watch(&[(150, 75), (140, 70), (160, 80), (150, 75), (150, 75)]),
        (micros(70), 0)
    );
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder =
            std::env::temp_dir().join(format!("trognon-test-{}-{name}", std::process::id()));
        Folder(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn what_is_kept_comes_back_and_what_was_changed_does_not() {
    let folder = Folder::new("store");
    let store = Store::open(&folder.0).unwrap();
    assert!(store.find(b"source").is_none());
    let hash = store.keep(b"source", b"kernel", "tool 1").unwrap();
    // Another program, later.
    let store = Store::open(&folder.0).unwrap();
    let kept = store.find(b"source").unwrap();
    assert_eq!(
        (kept.bytes.as_slice(), kept.tool.as_str()),
        (b"kernel".as_slice(), "tool 1")
    );
    assert!(store.find(b"other source").is_none());
    fs::write(folder.0.join("artifacts").join(hash.to_string()), b"kernal").unwrap();
    assert!(store.find(b"source").is_none());
}
