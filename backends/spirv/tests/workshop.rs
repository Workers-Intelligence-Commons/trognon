//! What the workshop chooses, and what it remembers. These tests need a graphics card.

mod common;
use common::{Layer, Streams, ways};
use std::{fs, path::PathBuf};
use trognon_vulkan::{Device, compose, workshop::Workshop};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        Folder(std::env::temp_dir().join(format!("trognon-test-{}-{name}", std::process::id())))
    }
    fn workshop(&self) -> Workshop {
        Workshop::open(Device::open().unwrap(), &self.0).unwrap()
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
fn more_of_the_same_work_is_never_chosen() {
    let folder = Folder::new("work");
    let once = ways(&STREAMS.both()).remove(0);
    let thrice = [once.clone(), once.clone(), once.clone()].concat();
    let choice = folder.workshop().choose(&[thrice, once]).unwrap();
    assert_eq!(choice.best, 1, "{choice:?}");
}

#[test]
fn a_choice_is_remembered_for_its_size_only_and_nothing_is_compiled_twice() {
    let folder = Folder::new("memory");
    let first = folder.workshop().choose(&ways(&STREAMS.both())).unwrap();
    assert!(!first.remembered);
    let compiled = folder.compiled();
    assert_eq!(compiled, 3);
    // As another program would, later.
    let again = folder.workshop().choose(&ways(&STREAMS.both())).unwrap();
    assert!(again.remembered);
    assert_eq!((again.best, again.times), (first.best, first.times));
    // The kernels are the same for another number of rows, but their speed is not.
    let other = Streams { rows: 1, ..STREAMS };
    assert!(
        !folder
            .workshop()
            .choose(&ways(&other.both()))
            .unwrap()
            .remembered
    );
    assert_eq!(folder.compiled(), compiled);
}

#[test]
fn a_variant_too_large_for_a_group_is_left_out() {
    let folder = Folder::new("large");
    let layer = Layer {
        tokens: 128,
        terms: 16,
        heads: 1,
        key: 128,
        corrections: 3,
    };
    let workshop = folder.workshop();
    let limit = workshop.device.group_memory();
    let fits = |v: &Vec<_>| v.iter().all(|c| compose::group_memory(c) <= limit);
    let (small, large): (Vec<_>, Vec<_>) = ways(&layer.both()).into_iter().partition(fits);
    // One that fits is enough, and each one more takes time to compile.
    let variants = [small[..1].to_vec(), large].concat();
    let choice = workshop.choose(&variants).unwrap();
    assert!(variants.len() > 1);
    assert_eq!(choice.best, 0);
    assert!(choice.times[0].is_some());
    assert!(choice.times[1..].iter().all(Option::is_none));
}
