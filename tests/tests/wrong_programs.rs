//! Each mistake that can be seen before a run is refused, with its own words and the line where it is (ADR 0053).

use std::{collections::BTreeSet, ffi::c_int};
use trognon_user_program::Wrong::{self, *};
use trognon_tests::header::{OUTSIDE, WRONG_PROGRAM, trognon_begin, trognon_end, trognon_free_program};

unsafe extern "C" {
    fn test_wrong_programs() -> c_int;
    fn test_write_wrong(k: c_int);
}

/// Every mistake, with what its program in `c/wrong.c` gives.
const ALL: [Wrong; 21] = [
    NotOfThisProgram, UnknownSet, NoDevice, TableAsNumber, NotAnIndex, NotARecursion, IndexTwice,
    WrongPlaces { given: 1, needed: 2 },
    PlacesNotInARow, WrongShape, TableKeptInAStep, NextTwice, NextMissing, NextOfAnotherShape, NeverEnds, SizeNotKnown, NotASize,
    PlaceNotWhole, SizeOfItsOwnIndex, TableOfAllRuns,
    Outside { lowest: 2.0, highest: 2.0, size: 2.0 },
];

/// Does not compile when a mistake is new: add it here and to `ALL`, and write its program in `c/wrong.c`.
fn rank(wrong: &Wrong) -> usize {
    match wrong {
        NotOfThisProgram => 0,
        UnknownSet => 1,
        NoDevice => 2,
        TableAsNumber => 3,
        NotAnIndex => 4,
        NotARecursion => 5,
        IndexTwice => 6,
        WrongPlaces { .. } => 7,
        PlacesNotInARow => 8,
        WrongShape => 9,
        TableKeptInAStep => 10,
        NextTwice => 11,
        NextMissing => 12,
        NextOfAnotherShape => 13,
        NeverEnds => 14,
        SizeNotKnown => 15,
        NotASize => 16,
        PlaceNotWhole => 17,
        SizeOfItsOwnIndex => 18,
        TableOfAllRuns => 19,
        Outside { .. } => 20,
    }
}

#[test]
fn each_mistake_is_refused_on_its_line() {
    assert!(ALL.iter().enumerate().all(|(k, x)| rank(x) == k), "a mistake is missing in ALL, or is not at its rank");
    assert_eq!(unsafe { test_wrong_programs() } as usize, ALL.len(), "each mistake has its program in c/wrong.c, in the order of ALL");
    let source = include_str!("../c/wrong.c");
    let mut faults = vec![];
    let mut words = BTreeSet::new();
    for (k, wrong) in ALL.iter().enumerate() {
        let name = format!("{wrong:?}").split([' ', '{']).next().unwrap().to_owned();
        let line = 1 + source.lines().position(|x| x.ends_with(&format!("// {name}"))).unwrap_or_else(|| panic!("no line of c/wrong.c has {name}"));
        let error = unsafe {
            let program = trognon_begin();
            test_write_wrong(k as c_int);
            let error = trognon_end(program);
            let found = (error.code, error.text());
            trognon_free_program(program);
            found
        };
        words.insert(wrong.to_string());
        let (place, said) = error.1.split_once(": ").unwrap_or(("", &error.1));
        // Some compilers give the column too.
        let is_there = place.split_once("wrong.c:").is_some_and(|(_, x)| x.split(':').next() == Some(&line.to_string()));
        // The header has a code of its own for a place outside of a table.
        let code = if let Outside { .. } = wrong { OUTSIDE } else { WRONG_PROGRAM };
        if error.0 != code || !is_there || said != wrong.to_string() {
            faults.push(format!("{name}, line {line}: \"{wrong}\" was expected, and the error is {error:?}"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert_eq!(words.len(), ALL.len(), "two mistakes have the same words");
}
