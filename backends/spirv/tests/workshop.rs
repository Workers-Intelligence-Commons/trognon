//! What the workshop chooses, and what it remembers. These tests need a graphics card, or
//! a processor that imitates one when the variable `TROGNON_TEST_ON_PROCESSOR` is set.

mod common;
use common::{Layer, Streams, card, program};
use std::{fs, path::PathBuf};
use trognon_gen::parts::Part;
use trognon_vulkan::{
    glsl,
    workshop::{Prepared, Workshop},
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        Folder(std::env::temp_dir().join(format!("trognon-test-{}-{name}", std::process::id())))
    }
    fn workshop(&self) -> Workshop {
        Workshop::open(card(), &self.0).unwrap()
    }
    fn compiled(&self) -> usize {
        fs::read_dir(self.0.join("kernels/made")).unwrap().count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const STREAMS: Streams = Streams {
    rows: 64,
    width: 3072,
    streams: 3,
};

#[test]
fn a_part_is_measured_once_wherever_it_comes_from() {
    let folder = Folder::new("memory");
    let first = folder.workshop().prepare(&STREAMS.both()).unwrap();
    assert_eq!((first.parts.len(), first.measured), (3, 3));
    let compiled = folder.compiled();
    // As other software would do later.
    let again = folder.workshop().prepare(&STREAMS.both()).unwrap();
    assert_eq!(again.measured, 0);
    assert_eq!(
        again,
        Prepared {
            measured: 0,
            ..first
        }
    );

    // Two layers that do the same with other names, and nothing new.
    let twice = program(
        "give a half 3072 x 192\ngive b half 3072 x 192\ngive weights single 3 x 64\ngive scale half 3072 x 1\nwant c = rms_norm(mix(a, weights), scale, floor = 0.000001)\nwant d = rms_norm(mix(b, weights), scale, floor = 0.000001)",
    );
    let twice = folder.workshop().prepare(&twice).unwrap();
    assert_eq!((twice.parts.len(), twice.measured), (6, 0));

    // The shaders are the same for another number of rows, but their speed is not.
    let other = Streams { rows: 1, ..STREAMS };
    assert_eq!(
        folder.workshop().prepare(&other.both()).unwrap().measured,
        3
    );
    assert_eq!(folder.compiled(), compiled);
}

#[test]
fn a_part_too_large_for_a_group_is_left_out() {
    let folder = Folder::new("large");
    let layer = Layer {
        tokens: 128,
        terms: 16,
        heads: 1,
        key: 16,
        corrections: 8,
    };
    let workshop = folder.workshop();
    let limit = workshop.device.group_memory();
    let ready = workshop.prepare(&layer.both()).unwrap();
    let fits = |p: &Part| glsl::group_memory(&p.schedule, workshop.device.features()) <= limit;
    assert!(ready.parts.iter().any(|p| !fits(p)));
    for (part, time) in ready.parts.iter().zip(&ready.times) {
        assert_eq!(fits(part), time.is_some());
    }
}

/// The clock of a card can count the time of a kernel in the one before it. A kernel would then
/// seem faster in a program than alone.
#[test]
fn a_part_takes_about_the_same_time_alone_and_in_a_program() {
    let layer = Layer {
        tokens: 16,
        terms: 16,
        heads: 24,
        key: 128,
        corrections: 3,
    };
    // Other software uses the card too, and can make one measurement twice as long.
    let shares: Vec<f64> = (0..4)
        .map(|_| {
            let folder = Folder::new("alone");
            let workshop = folder.workshop();
            let alone = workshop.prepare(&layer.attention()).unwrap().expected;
            let both = workshop.prepare(&layer.both()).unwrap();
            let times = both.parts.iter().zip(&both.times);
            let after = times
                .filter(|(p, _)| p.operations == [1])
                .find_map(|t| *t.1);
            after.unwrap().as_secs_f64() / alone.as_secs_f64()
        })
        .collect();
    assert!(shares.iter().any(|s| (0.5..2.0).contains(s)), "{shares:?}");
}
