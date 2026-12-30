//! Which numbers a step can give (ADR 0057).

/// The numbers that a person gives, or asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Set {
    Real(Format),
    /// Whole numbers from 0 to 2³² − 1.
    Natural,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// 4 bits, E2M1.
    Real4,
    /// 8 bits, E4M3.
    Real8,
    /// 16 bits, binary16.
    Real16,
    /// 16 bits, bfloat16.
    Bfloat16,
    Real32,
}

impl Format {
    /// A format that is not for calculating only stores.
    pub fn is_for_calculating(self) -> bool {
        matches!(self, Format::Real16 | Format::Bfloat16 | Format::Real32)
    }
    pub fn bits(self) -> u32 {
        match self {
            Format::Real4 => 4,
            Format::Real8 => 8,
            Format::Real16 | Format::Bfloat16 => 16,
            Format::Real32 => 32,
        }
    }
    /// How many binary digits a number holds, the first one included.
    pub fn digits(self) -> u32 {
        match self {
            Format::Real4 => 2,
            Format::Real8 => 4,
            Format::Real16 => 11,
            Format::Bfloat16 => 8,
            Format::Real32 => 24,
        }
    }
    /// The largest number.
    pub fn largest(self) -> f64 {
        match self {
            Format::Real4 => 6.0,
            Format::Real8 => 448.0,
            Format::Real16 => 65504.0,
            Format::Bfloat16 => 255.0 * 2f64.powi(120),
            Format::Real32 => f32::MAX as f64,
        }
    }
    /// Whether every number of `other` is one of these.
    pub fn contains(self, other: Format) -> bool {
        self == other
            || match self {
                Format::Real4 => false,
                Format::Real8 => other == Format::Real4,
                Format::Real16 | Format::Bfloat16 => !other.is_for_calculating(),
                Format::Real32 => true,
            }
    }
    fn contains_whole(self, range: Range) -> bool {
        range.low.abs().max(range.high.abs()) <= 2f64.powi(self.digits() as i32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Only whole numbers, which are calculated exactly.
    Whole,
    Real(Format),
    /// A number written in the program that is not whole. It takes the format of what it meets.
    Written,
}

/// From the lowest value to the highest one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub low: f64,
    pub high: f64,
}

impl Range {
    pub const ALL: Range = Range {
        low: f64::NEG_INFINITY,
        high: f64::INFINITY,
    };
    pub fn new(low: f64, high: f64) -> Range {
        if low.is_nan() || high.is_nan() {
            Range::ALL
        } else {
            Range { low, high }
        }
    }
    /// Whether hardware calculates with all these whole numbers without rounding them, which it does up to 2⁵³.
    pub fn is_exact(self) -> bool {
        const MOST: f64 = (1u64 << 53) as f64;
        self.low >= -MOST && self.high <= MOST
    }
    pub fn only(x: f64) -> Range {
        Range::new(x, x)
    }
    pub fn with(self, other: Range) -> Range {
        Range {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }
}

fn fits(format: Format, (kind, range, written): (Kind, Range, bool)) -> bool {
    match kind {
        Kind::Written => true,
        Kind::Whole => written || format.contains_whole(range),
        Kind::Real(of) => format.contains(of),
    }
}

/// The format of a result: the smallest one for calculating that contains everything that goes in,
/// and 32 bits when two formats fit. `written` says which ones are numbers written in the program.
pub fn result(all: &[(Kind, Range, bool)]) -> Format {
    let fits = |format: Format| all.iter().all(|&x| fits(format, x));
    match (fits(Format::Real16), fits(Format::Bfloat16)) {
        (true, false) => Format::Real16,
        (false, true) => Format::Bfloat16,
        _ => Format::Real32,
    }
}

/// The format that a value keeps when it only passes through, for example the two sides of a condition.
pub fn passing(a: (Kind, Range, bool), b: (Kind, Range, bool)) -> Kind {
    match (a.0, b.0) {
        (x, y) if x == y => x,
        (Kind::Real(x), Kind::Real(y)) if x.contains(y) => Kind::Real(x),
        (Kind::Real(x), Kind::Real(y)) if y.contains(x) => Kind::Real(y),
        (Kind::Real(x), _) if x.is_for_calculating() && fits(x, b) => Kind::Real(x),
        (_, Kind::Real(y)) if y.is_for_calculating() && fits(y, a) => Kind::Real(y),
        _ => Kind::Real(result(&[a, b])),
    }
}
