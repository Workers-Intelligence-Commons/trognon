//! The runs that had started and that need what a failed run did not write fail with the same error, and the program can be
//! used again at once (ADR 0053).

use std::{
    ffi::{c_int, c_void},
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};
use trognon_tests::{header::*, machines};

const NEVER: Duration = Duration::from_secs(20);

extern "C" fn done(error: Error, to: *mut c_void) {
    let to = unsafe { Box::from_raw(to.cast::<Sender<(c_int, String)>>()) };
    let _ = to.send((error.code, error.text()));
}

/// Each run adds the number at a place of a table to what the runs before it added. The first turns are long, so that the
/// other runs start before it ends.
#[test]
fn runs_that_need_a_failed_one_fail_with_its_error() {
    if machines().is_empty() {
        return;
    }
    unsafe {
        let program = trognon_begin();
        let n = trognon_number;
        let (x, place, turns) = (trognon_given_(3, 1, &n(4.0)), trognon_given_(4, 1, &n(1.0)), trognon_at_most_(10_000_000));
        let k = trognon_in_(turns);
        let ones = trognon_before_(k, n(0.0));
        trognon_next(ones, trognon_add_(ones, n(1.0)));
        let old = trognon_before_(trognon_in_(trognon_runs()), n(0.0));
        let number = trognon_at_(x, 1, &trognon_at_(place, 1, &n(0.0)));
        let new = trognon_add_(old, number);
        trognon_next(old, new);
        let long = trognon_last(ones);
        let error = trognon_end(program);
        assert_eq!(error.code, NO_ERROR, "{}", error.text());

        let numbers = [1f32, 2.0, 3.0, 4.0];
        let start = |place_of: u32, count: u32, to: &mut [f32; 2]| -> (*mut Run, Receiver<(c_int, String)>) {
            let run = trognon_new_run(program);
            trognon_read_from(run, x, numbers.as_ptr().cast());
            trognon_read_from(run, place, (&raw const place_of).cast());
            trognon_read_from(run, turns, (&raw const count).cast());
            trognon_write_to_(run, new, 3, (&raw mut to[0]).cast());
            trognon_write_to_(run, long, 3, (&raw mut to[1]).cast());
            assert_eq!(trognon_start(run).code, NO_ERROR);
            let (sender, ended) = channel();
            trognon_callback_when_done(run, done, Box::into_raw(Box::new(sender)).cast());
            (run, ended)
        };
        let mut to = [[0f32; 2]; 5];
        let [a, b, c, d, e] = &mut to;
        let runs = [start(1, 10_000_000, a), start(9, 1, b), start(2, 1, c), start(3, 1, d)];
        let ends: Vec<(c_int, String)> = runs.iter().map(|x| x.1.recv_timeout(NEVER).expect("a run that started ends")).collect();
        runs.iter().for_each(|x| trognon_free_run(x.0));
        assert_eq!(ends[0].0, NO_ERROR, "{}", ends[0].1);
        assert_eq!(a[0], 2.0);
        assert_eq!(ends[1].0, OUTSIDE);
        assert!(ends[1].1.contains('9') && ends[1].1.contains('4'), "the error gives the place and the size: {}", ends[1].1);
        assert_eq!(ends[2], ends[1], "it needs what the failed run did not write");
        assert_eq!(ends[3], ends[1], "it needs it too, through the one before");

        // The program works again at once.
        let (run, ended) = start(0, 7, e);
        assert_eq!(ended.recv_timeout(NEVER).expect("it ends").0, NO_ERROR);
        assert_eq!(e[1], 7.0);
        trognon_free_run(run);
        trognon_free_program(program);
    }
}
