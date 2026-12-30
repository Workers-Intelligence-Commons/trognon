//! What can be wrong in a program (ADR 0053).

use std::{fmt, sync::Arc};

/// A place in the code of the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: Arc<str>,
    pub line: i32,
    /// 0 when the compiler of the person does not give it.
    pub column: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wrong {
    /// Something that no function of this program gave.
    NotOfThisProgram,
    UnknownSet,
    NoDevice,
    TableAsNumber,
    NotAnIndex,
    NotARecursion,
    IndexTwice,
    WrongPlaces {
        given: usize,
        needed: usize,
    },
    PlacesNotInARow,
    WrongShape,
    TableKeptInAStep,
    NextTwice,
    NextMissing,
    NextOfAnotherShape,
    NeverEnds,
    /// The size of a constant has to be a number.
    SizeNotKnown,
    NotASize,
    PlaceNotWhole,
    /// A size of a table changes with another index of the same table.
    SizeOfItsOwnIndex,
    TableOfAllRuns,
    Outside {
        lowest: f64,
        highest: f64,
        size: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mistake {
    pub place: Place,
    pub wrong: Wrong,
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Wrong::NotOfThisProgram => {
                write!(f, "this was not given by a function of this program")
            }
            Wrong::UnknownSet => write!(f, "this set of numbers does not exist"),
            Wrong::NoDevice => write!(f, "this device was not opened"),
            Wrong::TableAsNumber => write!(f, "a table is used as a number"),
            Wrong::NotAnIndex => write!(f, "this must be what trognon_in gave"),
            Wrong::NotARecursion => write!(f, "this must be what trognon_before gave"),
            Wrong::IndexTwice => write!(f, "a table has the same index twice"),
            Wrong::WrongPlaces { given, needed } => {
                write!(
                    f,
                    "a table with {needed} indices is read with {given} places"
                )
            }
            Wrong::PlacesNotInARow => {
                write!(f, "the places to write at must be tables with one index")
            }
            Wrong::WrongShape => {
                write!(
                    f,
                    "the new numbers do not have the number of indices that the table needs"
                )
            }
            Wrong::TableKeptInAStep => {
                write!(f, "only a recursion over TROGNON_RUNS can keep a table")
            }
            Wrong::NextTwice => write!(f, "the next value of this recursion is said twice"),
            Wrong::NextMissing => write!(f, "trognon_next is missing for this recursion"),
            Wrong::NextOfAnotherShape => {
                write!(
                    f,
                    "the next value does not have the same number of indices as the one before"
                )
            }
            Wrong::NeverEnds => write!(
                f,
                "this recursion reads another step of itself than the one before, so it would never end"
            ),
            Wrong::SizeNotKnown => write!(f, "a constant needs sizes that are written as numbers"),
            Wrong::NotASize => write!(f, "a size must be a whole number that is not negative"),
            Wrong::PlaceNotWhole => write!(f, "a place must be a whole number"),
            Wrong::SizeOfItsOwnIndex => write!(f, "a size of this table depends on another of its indices, so the table is not a rectangle"),
            Wrong::TableOfAllRuns => write!(f, "a table cannot hold all the runs, because nobody knows how many there will be"),
            Wrong::Outside {
                lowest,
                highest,
                size,
            } if lowest == highest => {
                write!(f, "place {lowest} is outside of a table of {size}")
            }
            Wrong::Outside {
                lowest,
                highest,
                size,
            } => {
                write!(
                    f,
                    "places {lowest} to {highest} are outside of a table of {size}"
                )
            }
        }
    }
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}", self.place.file, self.place.line)?;
        if self.place.column > 0 {
            write!(f, ":{}", self.place.column)?;
        }
        write!(f, ": {}", self.wrong)
    }
}
