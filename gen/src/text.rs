//! What every language of Trognon shares: a text is read line by line, and what follows `#`
//! is a comment. The first line names the language and its version (ADR 0037).

use std::{collections::BTreeMap, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    pub line: usize,
    pub kind: MistakeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MistakeKind {
    /// The line is not one of the forms of the language.
    NotUnderstood,
    /// The first line does not say `trognon`, this language and a version.
    NoVersion,
    /// This library does not read this version, only those.
    UnknownVersion { found: u32, read: &'static [u32] },
    /// The same name stands for two things.
    NameTaken,
    /// The line uses a kernel that no line before it introduces.
    UnknownKernel,
    /// The line uses a value that no line before it introduces.
    UnknownValue,
    /// The line uses a size or an index that nothing introduces.
    UnknownName(String),
    /// No operation has this name.
    UnknownOperation(String),
    /// The operation takes, or gives, other values or numbers than these.
    WrongValues,
    /// The sizes or the types of the values do not suit the operation.
    SizesDoNotFit,
    /// The line uses a value after a result took its place.
    Replaced,
    /// The result takes the place of a value that the same operation reads.
    Overwritten,
    /// The program wants no result.
    NothingWanted,
    /// The steps of an `each` that never ends, or that never advances.
    EndlessEach,
    /// An `end` without its `each`.
    LooseEnd,
    /// Nothing says how many groups run.
    NoGroups,
    /// Nothing says which operation the kernel does, or what the operation is.
    NoOperation,
}

use MistakeKind::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token<'a> {
    Name(&'a str),
    Number(&'a str),
    Sign(&'a str),
}

/// One line that holds something, and how far it is read.
#[derive(Debug, Clone)]
pub struct Line<'a> {
    pub number: usize,
    tokens: Vec<Token<'a>>,
    at: usize,
}

fn tokens<'a>(mut text: &'a str) -> Option<Vec<Token<'a>>> {
    let mut found = vec![];
    let length =
        |text: &str, inside: &dyn Fn(char) -> bool| text.find(|c| !inside(c)).unwrap_or(text.len());
    loop {
        text = text.trim_start();
        let Some(first) = text.chars().next() else {
            return Some(found);
        };
        let (size, token): (usize, fn(&'a str) -> Token<'a>) = match first {
            'a'..='z' => (
                length(text, &|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
                }),
                Token::Name,
            ),
            '0'..='9' => {
                let whole = length(text, &|c| c.is_ascii_digit());
                let part = text[whole..]
                    .strip_prefix('.')
                    .map_or(0, |t| length(t, &|c| c.is_ascii_digit()));
                (whole + if part > 0 { part + 1 } else { 0 }, Token::Number)
            }
            '-' if text.starts_with("->") => (2, Token::Sign),
            '+' | '-' | '*' | '/' | '%' | '(' | ')' | '[' | ']' | ',' | '.' | '=' => {
                (1, Token::Sign)
            }
            _ => return None,
        };
        found.push(token(&text[..size]));
        text = &text[size..];
    }
}

/// The lines after the first, which has to name this language and a version that is read.
pub fn lines<'a>(
    text: &'a str,
    language: &str,
    read: &'static [u32],
) -> Result<Vec<Line<'a>>, Mistake> {
    let mut lines = vec![];
    for (i, line) in text.lines().enumerate() {
        let tokens = tokens(line.split('#').next().unwrap()).ok_or(Mistake {
            line: i + 1,
            kind: NotUnderstood,
        })?;
        if !tokens.is_empty() {
            lines.push(Line {
                number: i + 1,
                tokens,
                at: 0,
            });
        }
    }
    let line = lines.first().map_or(1, |l| l.number);
    let mistake = |kind| Mistake { line, kind };
    let mut lines = lines.into_iter();
    let mut first = lines.next().ok_or(mistake(NoVersion))?;
    if !(first.is("trognon") && first.is(language)) {
        return Err(mistake(NoVersion));
    }
    let found = first
        .whole()
        .and_then(|v| first.end().map(|_| v))
        .map_err(|_| mistake(NoVersion))?;
    if !read.contains(&found) {
        return Err(mistake(UnknownVersion { found, read }));
    }
    Ok(lines.collect())
}

impl<'a> Line<'a> {
    pub fn mistake(&self, kind: MistakeKind) -> Mistake {
        Mistake {
            line: self.number,
            kind,
        }
    }

    /// Whether this word or sign is somewhere on the line.
    pub fn has(&self, word: &str) -> bool {
        self.tokens
            .iter()
            .any(|t| matches!(t, Token::Name(s) | Token::Sign(s) if *s == word))
    }

    fn sees(&self, after: usize, word: &str) -> bool {
        matches!(self.tokens.get(self.at + after), Some(Token::Name(s) | Token::Sign(s)) if *s == word)
    }

    /// Whether what follows the next word is this one.
    pub fn then(&self, word: &str) -> bool {
        self.sees(1, word)
    }

    pub fn is_done(&self) -> bool {
        self.at == self.tokens.len()
    }

    /// Reads this word or sign when it comes next.
    pub fn is(&mut self, word: &str) -> bool {
        let found = self.sees(0, word);
        self.at += found as usize;
        found
    }

    pub fn expect(&mut self, word: &str) -> Result<(), MistakeKind> {
        self.is(word).then_some(()).ok_or(NotUnderstood)
    }

    pub fn end(&self) -> Result<(), MistakeKind> {
        self.is_done().then_some(()).ok_or(NotUnderstood)
    }

    /// The language that a card compiles keeps names with two `_` in a row for itself, and
    /// Trognon adds an ending to the names it is given.
    pub fn name(&mut self) -> Result<String, MistakeKind> {
        match self.tokens.get(self.at) {
            Some(Token::Name(name)) if !name.contains("__") && !name.ends_with('_') => {
                self.at += 1;
                Ok(name.to_string())
            }
            _ => Err(NotUnderstood),
        }
    }

    /// The name of an operation. One defined outside Trognon has a prefix and a dot.
    pub fn operation(&mut self) -> Result<String, MistakeKind> {
        let name = self.name()?;
        Ok(if self.is(".") {
            format!("{name}.{}", self.name()?)
        } else {
            name
        })
    }

    /// A whole or decimal number, as it is written.
    pub fn number(&mut self) -> Result<String, MistakeKind> {
        match self.tokens.get(self.at) {
            Some(Token::Number(number)) => {
                self.at += 1;
                Ok(number.to_string())
            }
            _ => Err(NotUnderstood),
        }
    }

    pub fn whole(&mut self) -> Result<u32, MistakeKind> {
        self.number()?.parse().map_err(|_| NotUnderstood)
    }

    /// Reads one thing, then the others that follow a comma.
    pub fn list<T>(
        &mut self,
        read: impl Fn(&mut Self) -> Result<T, MistakeKind>,
    ) -> Result<Vec<T>, MistakeKind> {
        let mut found = vec![read(self)?];
        while self.is(",") {
            found.push(read(self)?);
        }
        Ok(found)
    }

    pub fn expression(&mut self) -> Result<Expression, MistakeKind> {
        self.pairs(&[("+", Sign::Plus), ("-", Sign::Minus)], |line| {
            line.pairs(
                &[("*", Sign::Times), ("/", Sign::Over), ("%", Sign::Rest)],
                |line| {
                    if line.is("(") {
                        let inside = line.expression()?;
                        return line.expect(")").map(|_| inside);
                    }
                    line.whole()
                        .map(Expression::Number)
                        .or_else(|_| line.name().map(Expression::Name))
                },
            )
        })
    }

    fn pairs(
        &mut self,
        signs: &[(&str, Sign)],
        single: impl Fn(&mut Self) -> Result<Expression, MistakeKind>,
    ) -> Result<Expression, MistakeKind> {
        let mut left = single(self)?;
        while let Some((_, sign)) = signs.iter().find(|s| self.is(s.0)) {
            left = Expression::pair(left, *sign, single(self)?);
        }
        Ok(left)
    }
}

/// Whole-number arithmetic on sizes and indexes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expression {
    Number(u32),
    Name(String),
    Pair(Box<(Expression, Sign, Expression)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Plus,
    Minus,
    Times,
    Over,
    Rest,
}

impl Sign {
    /// The signs that hold tighter have a higher number.
    fn strength(self) -> u32 {
        if matches!(self, Sign::Plus | Sign::Minus) {
            1
        } else {
            2
        }
    }
}

/// The number of each named size, as it is written. Some are decimal.
pub type Sizes = BTreeMap<String, String>;

impl Expression {
    pub fn name(name: &str) -> Expression {
        Expression::Name(name.to_string())
    }

    /// Multiplying by one changes nothing, so it goes away.
    pub fn pair(left: Expression, sign: Sign, right: Expression) -> Expression {
        if sign == Sign::Times && right == Expression::Number(1) {
            return left;
        }
        Expression::Pair(Box::new((left, sign, right)))
    }

    /// Puts expressions in place of names. A name without one stays.
    pub fn put(&self, by: &dyn Fn(&str) -> Option<Expression>) -> Expression {
        match self {
            Expression::Number(_) => self.clone(),
            Expression::Name(name) => by(name).unwrap_or_else(|| self.clone()),
            Expression::Pair(pair) => Expression::pair(pair.0.put(by), pair.1, pair.2.put(by)),
        }
    }

    pub fn names<'a>(&'a self, found: &mut Vec<&'a str>) {
        match self {
            Expression::Number(_) => {}
            Expression::Name(name) => found.push(name),
            Expression::Pair(pair) => {
                pair.0.names(found);
                pair.2.names(found);
            }
        }
    }

    /// The size that this gives. Nothing when a division leaves a rest, when a name is
    /// unknown, or when a number is negative or too large.
    pub fn size(&self, sizes: &Sizes) -> Option<u32> {
        match self {
            Expression::Number(number) => Some(*number),
            Expression::Name(name) => sizes.get(name)?.parse().ok(),
            Expression::Pair(pair) => {
                let (left, right) = (pair.0.size(sizes)?, pair.2.size(sizes)?);
                match pair.1 {
                    Sign::Plus => left.checked_add(right),
                    Sign::Minus => left.checked_sub(right),
                    Sign::Times => left.checked_mul(right),
                    Sign::Over => (right != 0 && left % right == 0).then(|| left / right),
                    Sign::Rest => left.checked_rem(right),
                }
            }
        }
    }
}

impl fmt::Display for Expression {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let pair = match self {
            Expression::Number(number) => return write!(f, "{number}"),
            Expression::Name(name) => return write!(f, "{name}"),
            Expression::Pair(pair) => pair,
        };
        let strength = |e: &Expression| match e {
            Expression::Pair(pair) => pair.1.strength(),
            _ => 3,
        };
        let part = |e: &Expression, bare: bool| {
            if bare {
                e.to_string()
            } else {
                format!("({e})")
            }
        };
        let (left, sign, right) = &**pair;
        let own = sign.strength();
        let word = match sign {
            Sign::Plus => "+",
            Sign::Minus => "-",
            Sign::Times => "*",
            Sign::Over => "/",
            Sign::Rest => "%",
        };
        // Signs of the same strength go from left to right.
        write!(
            f,
            "{} {word} {}",
            part(left, strength(left) >= own),
            part(right, strength(right) > own)
        )
    }
}
