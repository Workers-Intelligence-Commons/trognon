//! What is wrong with a text, told so that whoever wrote it can correct it (ADR 0039).

use crate::{
    operation::Shape,
    schedule::{Kind, SHARED},
};
use std::fmt;

/// Words of a text. Lines and columns count from 1, and columns count characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub line: usize,
    pub column: usize,
    /// Characters. None when something is missing there.
    pub length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    pub place: Place,
    pub kind: MistakeKind,
    /// The whole line, to show it.
    text: String,
}

impl Mistake {
    pub fn new(text: &str, place: Place, kind: MistakeKind) -> Mistake {
        let line = text.lines().nth(place.line.saturating_sub(1));
        Mistake::on(line.unwrap_or_default(), place, kind)
    }

    /// Something is missing at the end of the text.
    pub fn missing(text: &str, kind: MistakeKind) -> Mistake {
        let last = text.lines().enumerate().filter(|l| !l.1.trim().is_empty());
        let (line, words) = last.last().unwrap_or_default();
        let place = Place {
            line: line + 1,
            column: words.trim_end().chars().count() + 2,
            length: 0,
        };
        Mistake::on(words, place, kind)
    }

    /// The same with only its line.
    pub fn on(line: &str, place: Place, kind: MistakeKind) -> Mistake {
        Mistake {
            place,
            kind,
            text: line.to_string(),
        }
    }

    /// The words that are wrong.
    pub fn words(&self) -> String {
        let after = self.text.chars().skip(self.place.column - 1);
        after.take(self.place.length).collect()
    }
}

/// The rows of a value, the numbers in each of them, or what its whole numbers are below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Row,
    Rows,
    Below,
}

/// Why a value does not have the size that an operation needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misfit {
    pub value: String,
    /// Whether it is a size of the operation, which the text does not name.
    pub inside: bool,
    pub side: Side,
    pub found: u32,
    /// Nothing when the formula does not give a whole number, or a too large one.
    pub needed: Option<u32>,
    /// The formula with its numbers, when it holds more than one.
    pub formula: Option<String>,
    /// The sizes of other values that the formula comes from.
    pub because: Vec<(String, Side, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MistakeKind {
    /// Something else has to stand here.
    Expected(String),
    /// Numbers that share powers, in a row of this length, which leaves a group that is not whole.
    NotShared(u32),
    /// Another value has to stand here.
    Needed(String),
    /// No language of Trognon uses this character.
    UnknownCharacter(char),
    /// A name with two `_` in a row, or one at its end.
    BadName(String),
    /// A number that does not fit in 32 bits.
    TooLarge(String),
    /// This word cannot start a line. What can is said beside it.
    UnknownWord {
        word: String,
        expected: &'static str,
        close: Option<String>,
    },
    /// The first line does not say `trognon`, this language and a version.
    NoVersion {
        language: String,
    },
    /// This library does not read this version, only those.
    UnknownVersion {
        found: u32,
        read: &'static [u32],
    },
    /// The same name stands for two things.
    NameTaken(String),
    /// The operation is given the same number twice.
    GivenTwice(String),
    /// The line uses a kernel that no line before it introduces.
    UnknownKernel(String),
    /// The line uses a value that no line before it introduces.
    UnknownValue {
        name: String,
        close: Option<String>,
    },
    /// The line uses a size or an index that nothing introduces.
    UnknownName(String),
    UnknownOperation {
        name: String,
        close: Option<String>,
    },
    /// The operation takes other values than these.
    WrongCount {
        operation: String,
        takes: Vec<String>,
        found: usize,
    },
    /// The operation has no number of this name.
    UnknownNumber {
        operation: String,
        name: String,
        numbers: Vec<String>,
    },
    MissingNumber {
        operation: String,
        name: String,
    },
    /// The operation gives other results than these.
    WrongResults {
        operation: String,
        gives: Vec<String>,
        found: usize,
    },
    /// The operation changes a value, so its result has to keep the name of this value.
    ChangedName {
        operation: String,
        name: String,
    },
    /// The operation changes this value, and takes it a second time.
    ChangedTwice {
        operation: String,
        name: String,
    },
    WrongType {
        operation: String,
        value: String,
        found: Kind,
        needed: Kind,
    },
    WrongSize {
        operation: String,
        size: Misfit,
    },
    /// The result takes the place of a value of another type or size.
    OtherPlace {
        name: String,
        found: Shape,
        needed: Shape,
    },
    /// A result does not have the size of the rows where it goes.
    OtherRows {
        name: String,
        found: Shape,
        needed: Shape,
    },
    /// A formula takes values of different sizes: name, numbers in a row, rows.
    Uneven {
        first: (String, u32, u32),
        other: (String, u32, u32),
    },
    /// A result without any number.
    Empty(String),
    /// A formula calculates with whole numbers, which only say places.
    WholeNumbers(String),
    /// A part that is empty, or that goes past the end of a row.
    WrongPart {
        name: String,
        row: u32,
    },
    /// The value takes more memory than a card can give to one value.
    TooMuchMemory(String),
    /// The line uses a value after a result took its place.
    Replaced(String),
    /// The result takes the place of a value that the same operation reads.
    Overwritten(String),
    /// The result goes in a value that does not come from outside.
    NotGiven(String),
    /// The value holds the powers of another one, so nothing can change it.
    Scales(String),
    /// The value is multiplied by powers when it is read, so no result can go in it.
    HasPowers(String),
    /// An operation changes only a part of a value.
    NotWhole(String),
    /// A call takes a value, and this is only a number.
    OnlyNumbers(String),
    /// A call takes a whole value, and this is only a part of one.
    OnlyPart(String),
    /// The rows, or the numbers of each row, were chosen already.
    ChosenTwice(String),
    /// A result can go in a whole value, or in chosen rows of it.
    NotRows(String),
    /// Only numbers of 8 and 4 bits can be multiplied by powers.
    NotScaled(Kind),
    /// This size, or this count, has to be above zero.
    Zero(String),
    /// A number that is not valid, that is below zero, or that 32 bits cannot hold.
    WrongNumber(String),
    /// A call gives more numbers than the operation takes.
    TooManyNumbers {
        operation: String,
        numbers: Vec<String>,
        found: usize,
    },
    /// The program wants no result.
    NothingWanted,
    /// Too many operations stand inside one another.
    TooDeep,
    /// The steps of an `each` that never ends, or that never advances.
    EndlessEach,
    /// An `end` without its `each`.
    LooseEnd,
    /// Nothing says how many groups run.
    NoGroups,
    /// An operation defined outside Trognon, whose name could become one of its own.
    NoPrefix(String),
    /// A kernel that does not say which piece of a value it needs, or gives.
    NotDescribed {
        value: String,
        word: &'static str,
    },
    /// The kernel uses something that no hardware has under this name.
    UnknownFeature {
        name: String,
        known: Vec<String>,
    },
    /// No line `code` comes before the code of the kernel, or nothing comes after it.
    NoCode(String),
    /// Nothing says which operation the kernel does, or what the operation is.
    NoOperation,
}

use MistakeKind::*;

/// The name that someone most likely meant, when one is close enough.
pub fn close<'a>(name: &str, known: impl Iterator<Item = &'a str>) -> Option<String> {
    let near = known.map(|k| (distance(name, k), k)).min()?;
    (near.0 <= 2 && near.0 * 2 < name.len()).then(|| near.1.to_string())
}

/// How many letters to add, remove or replace, or neighbours to swap, between two names.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let same = (a[i - 1] != b[j - 1]) as usize;
            let mut least = (rows[i - 1][j] + 1)
                .min(row[j - 1] + 1)
                .min(rows[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// `a`, `a and b`, `a, b and c`
fn list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [some @ .., last] => format!("{} and {last}", some.join(", ")),
    }
}

fn named(names: &[String]) -> String {
    list(&names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>())
}

fn count(number: usize, thing: &str) -> String {
    format!("{number} {thing}{}", if number == 1 { "" } else { "s" })
}

fn measure(number: u32, side: Side) -> String {
    match side {
        Side::Rows => count(number as usize, "row"),
        Side::Row => format!("{} in a row", count(number as usize, "number")),
        Side::Below => format!("numbers below {number}"),
    }
}

struct Meant<'a>(&'a Option<String>);

impl fmt::Display for Meant<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            Some(name) => write!(f, ". Did you mean `{name}`?"),
            None => Ok(()),
        }
    }
}

impl Misfit {
    fn tell(&self, operation: &str, f: &mut fmt::Formatter) -> fmt::Result {
        let Misfit { value, side, .. } = self;
        let mut sizes: Vec<(&str, Vec<String>)> = vec![];
        for (name, side, number) in &self.because {
            let size = measure(*number, *side);
            match sizes.iter_mut().find(|s| s.0 == name) {
                Some(known) => known.1.push(size),
                None => sizes.push((name, vec![size])),
            }
        }
        let sizes: Vec<_> = sizes
            .iter()
            .map(|(name, sizes)| format!("`{name}` has {}", list(sizes)))
            .collect();
        let so = if sizes.is_empty() { "" } else { ", so " };
        write!(f, "{}{so}`{value}`", list(&sizes))?;
        if self.inside {
            write!(f, ", a size of `{operation}`,")?;
        }
        let formula = self.formula.as_deref().unwrap_or_default();
        match self.needed {
            Some(needed) => {
                write!(f, " needs {}", measure(needed, *side))?;
                if !formula.is_empty() {
                    write!(f, " ({formula})")?;
                }
                match side {
                    Side::Below => write!(f, ", but its numbers are below {}", self.found),
                    _ => write!(f, ", but it has {}", self.found),
                }
            }
            None => {
                write!(
                    f,
                    " would have to be {formula}, which is not a possible size"
                )
            }
        }
    }
}

impl fmt::Display for MistakeKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let size = |(kind, row, rows, below): &Shape| {
            let below = below.map_or(String::new(), |b| format!(" below {b}"));
            format!("{} {row} x {rows}{below}", kind.name())
        };
        match self {
            Expected(what) | Needed(what) => write!(f, "{what} is expected here"),
            NotShared(row) => write!(
                f,
                "each group of {SHARED} numbers in a row shares a power, so the length of a row has to be a multiple of {SHARED}, but it is {row}"
            ),
            UnknownCharacter('\u{fffd}') => write!(f, "this is not a character in UTF-8"),
            UnknownCharacter(c) => write!(
                f,
                "`{}` means nothing here. Names are written with the letters a to z, digits and `_`",
                c.escape_debug()
            ),
            BadName(name) => write!(
                f,
                "`{name}` cannot be a name, because it has two `_` in a row or one at its end"
            ),
            TooLarge(number) => write!(f, "{number} is too large, the most is {}", u32::MAX),
            UnknownWord {
                word,
                expected,
                close,
            } => write!(
                f,
                "{expected} is expected here, not `{word}`{}",
                Meant(close)
            ),
            NoVersion { language } => {
                write!(
                    f,
                    "the first line has to be `trognon {language}` and a version, for example `trognon {language} 1`"
                )
            }
            UnknownVersion { found, read } => {
                let read: Vec<_> = read.iter().map(|v| v.to_string()).collect();
                let versions = if read.len() == 1 {
                    "version"
                } else {
                    "versions"
                };
                write!(
                    f,
                    "this is version {found} of the language, and this Trognon reads {versions} {}",
                    list(&read)
                )
            }
            NameTaken(name) => write!(f, "`{name}` already stands for something else"),
            GivenTwice(name) => write!(f, "`{name}` already has a number here"),
            UnknownKernel(name) => write!(f, "no line before introduces a kernel named `{name}`"),
            UnknownValue { name, close } => write!(f, "no value is named `{name}`{}", Meant(close)),
            UnknownName(name) => write!(f, "nothing says what `{name}` is"),
            UnknownOperation { name, close } => {
                write!(f, "no operation is named `{name}`{}", Meant(close))
            }
            WrongCount {
                operation,
                takes,
                found,
            } => write!(
                f,
                "`{operation}` takes {} ({}), but {found} {} here",
                count(takes.len(), "value"),
                named(takes),
                if *found == 1 { "is" } else { "are" }
            ),
            UnknownNumber {
                operation,
                name,
                numbers,
            } => {
                write!(f, "`{operation}` has no number named `{name}`")?;
                match &numbers[..] {
                    [] => write!(f, ", and needs none"),
                    [one] => write!(f, ", its number is `{one}`"),
                    _ => write!(f, ", its numbers are {}", named(numbers)),
                }
            }
            MissingNumber { operation, name } => {
                write!(
                    f,
                    "`{operation}` needs the number `{name}`, for example `{name} = 0.5`"
                )
            }
            WrongResults {
                operation,
                gives,
                found: 0,
            } => write!(
                f,
                "`{operation}` cannot stand in place of a value, because it gives {} ({}). Name them on a line before",
                count(gives.len(), "result"),
                named(gives)
            ),
            WrongResults {
                operation,
                gives,
                found,
            } => write!(
                f,
                "`{operation}` gives {} ({}), but {found} {} named here",
                count(gives.len(), "result"),
                named(gives),
                if *found == 1 { "is" } else { "are" }
            ),
            ChangedName { operation, name } => write!(
                f,
                "this result has to be named `{name}`, because `{operation}` changes the value `{name}`"
            ),
            ChangedTwice { operation, name } => {
                write!(
                    f,
                    "`{operation}` changes `{name}`, so it cannot take it twice"
                )
            }
            WrongType {
                operation,
                value,
                found,
                needed,
            } => write!(
                f,
                "`{operation}` needs `{value}` to be `{}`, but it is `{}`",
                needed.name(),
                found.name()
            ),
            WrongSize { operation, size } => size.tell(operation, f),
            OtherPlace {
                name,
                found,
                needed,
            } => write!(
                f,
                "this result is {}, so it cannot take the place of `{name}`, which is {}. Give it another name",
                size(needed),
                size(found)
            ),
            OtherRows {
                name,
                found,
                needed,
            } => write!(
                f,
                "this result is {}, but the rows of `{name}` where it goes are {}",
                size(needed),
                size(found)
            ),
            TooMuchMemory(name) => write!(
                f,
                "`{name}` takes 4 GB or more, which is too much for one value"
            ),
            Replaced(name) => write!(
                f,
                "`{name}` cannot be used any more, because a result took its place"
            ),
            Overwritten(name) => write!(
                f,
                "this result cannot take the place of `{name}`, because its own calculation reads `{name}`"
            ),
            NotGiven(name) => write!(
                f,
                "a result can only go in a value that comes from outside, and `{name}` does not"
            ),
            Scales(name) => write!(
                f,
                "`{name}` holds the powers of another value, so nothing can change it"
            ),
            HasPowers(name) => write!(
                f,
                "`{name}` is multiplied by powers when it is read, so no result can go in it"
            ),
            NotWhole(name) => write!(
                f,
                "`{name}` has to be a whole value, because the operation changes it"
            ),
            OnlyNumbers(name) => write!(
                f,
                "`{name}` is made of numbers alone, and holds no value of the program"
            ),
            OnlyPart(name) => write!(
                f,
                "`{name}` is only a part of a value. `trognon_stored` makes a value of it"
            ),
            ChosenTwice(name) => write!(
                f,
                "`{name}` is already a part of a value, chosen in the same way. `trognon_stored` makes a value of it"
            ),
            NotRows(name) => write!(
                f,
                "`{name}` has to be a whole value, or rows of it that `trognon_rows` chose"
            ),
            NotScaled(kind) => write!(
                f,
                "only `quarter` and `eighth` numbers can be multiplied by powers, and these are `{}`",
                kind.name()
            ),
            Zero(name) => write!(f, "`{name}` has to be above zero"),
            WrongNumber(number) => write!(
                f,
                "{number} cannot stand here. A number of an operation cannot be below zero, and all numbers have to fit in 32 bits"
            ),
            TooManyNumbers {
                operation,
                numbers,
                found,
            } => write!(
                f,
                "`{operation}` takes {} ({}), but {found} are here",
                count(numbers.len(), "number"),
                named(numbers)
            ),
            NothingWanted => write!(
                f,
                "the program wants no result, a line has to start with `want`"
            ),
            Uneven { first, other } => write!(
                f,
                "`{}` is {} x {} and `{}` is {} x {}. The values of a formula need the same size, or 1 in its place",
                other.0, other.1, other.2, first.0, first.1, first.2
            ),
            Empty(name) => write!(f, "`{name}` would hold no number at all"),
            WholeNumbers(name) => write!(
                f,
                "`{name}` holds whole numbers, which can only say what to read in another value, for example in `x[{name}]`"
            ),
            WrongPart { name, row } => write!(
                f,
                "`{name}` has {row} numbers in a row, so a part of it is for example `{name}[0 to {row}]`"
            ),
            TooDeep => write!(
                f,
                "too many operations or signs stand inside one another here"
            ),
            EndlessEach => write!(f, "this `each` never ends"),
            NoPrefix(name) => write!(
                f,
                "`{name}` needs a prefix and a dot, for example `lab.{name}`, because Trognon can use any name without a dot"
            ),
            UnknownFeature { name, known } => write!(
                f,
                "`{name}` is not a feature that Trognon knows. A kernel can use {}",
                list(known)
            ),
            LooseEnd => write!(f, "this `end` closes nothing"),
            NotDescribed { value, word } => write!(
                f,
                "the kernel does not say which piece of `{value}` it {word}. A line `{word} {value}[row, column] rows x columns` has to say it"
            ),
            NoGroups => write!(f, "no line says how many groups run"),
            NoCode(name) => write!(
                f,
                "the kernel `{name}` has no code. A line with the word `code` comes before it"
            ),
            NoOperation => write!(f, "no line names the operation"),
        }
    }
}

/// The place, the mistake, then the line with the place underlined.
impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Place {
            line,
            column,
            length,
        } = self.place;
        let text = self.text.trim_end();
        writeln!(f, "line {line}, column {column}: {}", self.kind)?;
        writeln!(f, "  {text}")?;
        // A tab has to take the same room under the line as in it.
        let before = text.chars().chain(std::iter::repeat(' '));
        let before = before.take(column.saturating_sub(1));
        let room: String = before.map(|c| if c == '\t' { c } else { ' ' }).collect();
        write!(f, "  {room}{}", "^".repeat(length.max(1)))
    }
}
