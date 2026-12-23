//! What every language of Trognon shares: a text is read line by line, and what follows `#`
//! is a comment. The first line names the language and its version (ADR 0037).

use crate::mistake::{Mistake, MistakeKind, MistakeKind::*, Place};
use std::{collections::BTreeMap, fmt, ops::Range};

/// A mistake whose place is known as words of the line that is being read. Without words, it
/// is on the last one that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct Wrong {
    pub kind: MistakeKind,
    words: Option<Range<usize>>,
}

impl From<MistakeKind> for Wrong {
    fn from(kind: MistakeKind) -> Wrong {
        Wrong { kind, words: None }
    }
}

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
    text: &'a str,
    /// Each word or sign, and the bytes where it is.
    tokens: Vec<(Token<'a>, Range<usize>)>,
    /// The bytes of the first character that no language uses. Nothing after it is read.
    broken: Option<Range<usize>>,
    at: usize,
}

/// The words and signs of a line, up to the first character that no language uses.
fn tokens<'a>(line: &'a str) -> (Vec<(Token<'a>, Range<usize>)>, Option<Range<usize>>) {
    let mut found = vec![];
    let length =
        |text: &str, inside: &dyn Fn(char) -> bool| text.find(|c| !inside(c)).unwrap_or(text.len());
    let mut at = 0;
    loop {
        at += line[at..].len() - line[at..].trim_start().len();
        let text = &line[at..];
        let Some(first) = text.chars().next() else {
            return (found, None);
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
            _ => return (found, Some(at..at + first.len_utf8())),
        };
        found.push((token(&text[..size]), at..at + size));
        at += size;
    }
}

/// Where these bytes of a line are, in characters.
fn place(line: usize, text: &str, bytes: Range<usize>) -> Place {
    Place {
        line,
        column: text[..bytes.start].chars().count() + 1,
        length: text[bytes].chars().count(),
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
        let (tokens, broken) = tokens(line.split('#').next().unwrap());
        if !tokens.is_empty() || broken.is_some() {
            lines.push(Line {
                number: i + 1,
                text: line,
                tokens,
                broken,
                at: 0,
            });
        }
    }
    let none = || NoVersion {
        language: language.to_string(),
    };
    let mut lines = lines.into_iter();
    let start = Place {
        line: 1,
        column: 1,
        length: 0,
    };
    let mut first = lines.next().ok_or(Mistake::new(text, start, none()))?;
    let whole = first.whole_line();
    if first.broken.is_some() {
        let end = first.tokens.len();
        return Err(first.mistake(first.wrong(end..end + 1, none())));
    }
    let found = (first.is("trognon") && first.is(language))
        .then(|| first.whole().ok().filter(|_| first.is_done()))
        .flatten()
        .ok_or(Mistake::new(text, whole, none()))?;
    if !read.contains(&found) {
        return Err(first.mistake(UnknownVersion { found, read }));
    }
    Ok(lines.collect())
}

impl<'a> Line<'a> {
    pub fn mistake(&self, wrong: impl Into<Wrong>) -> Mistake {
        let wrong = wrong.into();
        let last = self.at.saturating_sub(1);
        let words = wrong.words.unwrap_or(last..last + 1);
        // Past the last word, the first mistake is the character that stopped the reading.
        if let Some(bytes) = self
            .broken
            .clone()
            .filter(|_| words.start >= self.tokens.len())
        {
            let character = self.text[bytes.clone()].chars().next().unwrap();
            let place = place(self.number, self.text, bytes);
            return Mistake::on(self.text, place, UnknownCharacter(character));
        }
        Mistake::on(self.text, self.place(words), wrong.kind)
    }

    /// Where these words are. After the last one, there is only the end of the line.
    pub fn place(&self, words: Range<usize>) -> Place {
        let end = self.tokens.last().map_or(0, |t| t.1.end);
        let bytes = match self.tokens.get(words.clone()) {
            Some([first, .., last]) => first.1.start..last.1.end,
            Some([one]) => one.1.clone(),
            _ => end..end,
        };
        let mut place = place(self.number, self.text, bytes);
        // One space after what is there.
        place.column += (place.length == 0) as usize;
        place
    }

    pub fn whole_line(&self) -> Place {
        self.place(0..self.tokens.len())
    }

    /// Where this name first is.
    pub fn place_of(&self, name: &str) -> Option<Place> {
        let at = self.tokens.iter().position(|t| t.0 == Token::Name(name))?;
        Some(self.place(at..at + 1))
    }

    /// How many words are read.
    pub fn at(&self) -> usize {
        self.at
    }

    /// The same words as they are written.
    pub fn words(&self, words: Range<usize>) -> &'a str {
        match &self.tokens[words] {
            [] => "",
            some => &self.text[some[0].1.start..some[some.len() - 1].1.end],
        }
    }

    /// A mistake on these words.
    pub fn wrong(&self, words: Range<usize>, kind: MistakeKind) -> Wrong {
        Wrong {
            kind,
            words: Some(words),
        }
    }

    /// Something else has to come next.
    pub fn expected(&self, what: &str) -> Wrong {
        self.wrong(self.at..self.at + 1, Expected(what.to_string()))
    }

    /// Whether this word or sign is somewhere on the line.
    pub fn has(&self, word: &str) -> bool {
        self.tokens
            .iter()
            .any(|t| matches!(t.0, Token::Name(s) | Token::Sign(s) if s == word))
    }

    fn sees(&self, after: usize, word: &str) -> bool {
        matches!(self.tokens.get(self.at + after), Some((Token::Name(s) | Token::Sign(s), _)) if *s == word)
    }

    /// Whether what follows the next word is this one.
    pub fn then(&self, word: &str) -> bool {
        self.sees(1, word)
    }

    /// Whether a sign comes next.
    pub fn then_sign(&self) -> bool {
        matches!(self.tokens.get(self.at), Some((Token::Sign(_), _)))
    }

    /// Whether the word before a formula comes next.
    pub fn then_formula(&self) -> bool {
        self.sees(0, "gives")
    }

    pub fn then_number(&self) -> bool {
        matches!(self.tokens.get(self.at), Some((Token::Number(_), _)))
    }

    /// Whether an operation comes next, with its parentheses, and nothing goes on after them
    /// but another part of the line. True as well when they never close.
    pub fn then_whole_call(&self) -> bool {
        let mut open = 0;
        for (i, (token, _)) in self.tokens.iter().enumerate().skip(self.at) {
            match token {
                Token::Sign("(") => open += 1,
                Token::Sign(")") if open <= 1 => return self.stops(i + 1),
                Token::Sign(")") => open -= 1,
                _ => {}
            }
        }
        true
    }

    /// Whether a value comes next, by its name or by the operation that gives it, and nothing goes
    /// on after it but what is read of it, in brackets.
    pub fn then_operand(&self) -> bool {
        let mut at = self.at + 1;
        let closed = |at: usize, open: &str, close: &str| {
            let mut inside = 0;
            for (i, (token, _)) in self.tokens.iter().enumerate().skip(at) {
                match token {
                    Token::Sign(s) if *s == open => inside += 1,
                    Token::Sign(s) if *s == close && inside == 1 => return i + 1,
                    Token::Sign(s) if *s == close => inside -= 1,
                    _ => {}
                }
            }
            self.tokens.len()
        };
        let sign = |at: usize, sign: &str| matches!(self.tokens.get(at), Some((Token::Sign(s), _)) if *s == sign);
        if !matches!(self.tokens.get(self.at), Some((Token::Name(_), _))) {
            return false;
        }
        if sign(at, ".") {
            at += 2;
        }
        if sign(at, "(") {
            at = closed(at, "(", ")");
        }
        while sign(at, "[") {
            at = closed(at, "[", "]");
        }
        self.stops(at)
    }

    /// Whether a name comes after the next word.
    pub fn then_name(&self) -> bool {
        matches!(self.tokens.get(self.at + 1), Some((Token::Name(_), _)))
    }

    fn stops(&self, at: usize) -> bool {
        self.tokens
            .get(at)
            .is_none_or(|t| matches!(t.0, Token::Sign("," | ")")))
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

    pub fn expect(&mut self, word: &str) -> Result<(), Wrong> {
        if self.is(word) {
            Ok(())
        } else {
            Err(self.expected(&format!("`{word}`")))
        }
    }

    pub fn end(&self) -> Result<(), Wrong> {
        if self.is_done() && self.broken.is_none() {
            Ok(())
        } else {
            Err(self.expected("the end of the line"))
        }
    }

    /// The language that a card compiles keeps names with two `_` in a row for itself, and
    /// Trognon adds an ending to the names it is given.
    pub fn name(&mut self) -> Result<String, Wrong> {
        match self.tokens.get(self.at) {
            Some((Token::Name(name), _)) => {
                self.at += 1;
                if name.contains("__") || name.ends_with('_') {
                    return Err(BadName(name.to_string()).into());
                }
                Ok(name.to_string())
            }
            _ => Err(self.expected("a name")),
        }
    }

    /// The name of an operation. One defined outside Trognon has a prefix and a dot.
    pub fn operation(&mut self) -> Result<String, Wrong> {
        let name = self.name()?;
        Ok(if self.is(".") {
            format!("{name}.{}", self.name()?)
        } else {
            name
        })
    }

    /// A whole or decimal number, as it is written.
    pub fn number(&mut self) -> Result<String, Wrong> {
        match self.tokens.get(self.at) {
            Some((Token::Number(number), _)) => {
                self.at += 1;
                Ok(number.to_string())
            }
            _ => Err(self.expected("a number")),
        }
    }

    pub fn whole(&mut self) -> Result<u32, Wrong> {
        let number = self.number()?;
        number.parse().map_err(|_| {
            if number.contains('.') {
                Expected("a whole number".to_string()).into()
            } else {
                TooLarge(number).into()
            }
        })
    }

    /// Reads one thing, then the others that follow a comma.
    pub fn list<T>(
        &mut self,
        read: impl Fn(&mut Self) -> Result<T, Wrong>,
    ) -> Result<Vec<T>, Wrong> {
        let mut found = vec![read(self)?];
        while self.is(",") {
            found.push(read(self)?);
        }
        Ok(found)
    }

    pub fn expression(&mut self) -> Result<Expression, Wrong> {
        self.pairs(&[("+", Sign::Plus), ("-", Sign::Minus)], |line| {
            line.pairs(
                &[("*", Sign::Times), ("/", Sign::Over), ("%", Sign::Rest)],
                |line| {
                    if line.is("(") {
                        let inside = line.expression()?;
                        return line.expect(")").map(|_| inside);
                    }
                    match line.tokens.get(line.at) {
                        Some((Token::Name(_), _)) => {
                            let name = line.name()?;
                            if !line.is("[") {
                                return Ok(Expression::Name(name));
                            }
                            let row = line.expression()?;
                            line.expect(",")?;
                            let column = line.expression()?;
                            line.expect("]")?;
                            Ok(Expression::Read(Box::new((name, row, column))))
                        }
                        Some((Token::Number(_), _)) => line.whole().map(Expression::Number),
                        _ => Err(line.expected("a number or a name")),
                    }
                },
            )
        })
    }

    fn pairs(
        &mut self,
        signs: &[(&str, Sign)],
        single: impl Fn(&mut Self) -> Result<Expression, Wrong>,
    ) -> Result<Expression, Wrong> {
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
    /// The whole number that a value holds at this row and this column.
    Read(Box<(String, Expression, Expression)>),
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

    /// What a zero or a one makes useless goes away.
    pub fn pair(left: Expression, sign: Sign, right: Expression) -> Expression {
        use Expression::Number;
        match (&left, sign, &right) {
            (_, Sign::Plus | Sign::Minus, Number(0)) => left,
            (Number(0), Sign::Plus, _) => right,
            (_, Sign::Times | Sign::Over, Number(1)) => left,
            (Number(1), Sign::Times, _) => right,
            (_, Sign::Times, Number(0)) | (Number(0), Sign::Times, _) => Number(0),
            (_, Sign::Rest, Number(1)) => Number(0),
            _ => Expression::Pair(Box::new((left, sign, right))),
        }
    }

    /// Puts expressions in place of names. A name without one stays.
    pub fn put(&self, by: &dyn Fn(&str) -> Option<Expression>) -> Expression {
        match self {
            Expression::Number(_) => self.clone(),
            Expression::Name(name) => by(name).unwrap_or_else(|| self.clone()),
            Expression::Pair(pair) => Expression::pair(pair.0.put(by), pair.1, pair.2.put(by)),
            Expression::Read(read) => {
                let (value, row, column) = &**read;
                Expression::Read(Box::new((value.clone(), row.put(by), column.put(by))))
            }
        }
    }

    /// The same, where the values that it reads have other names.
    pub fn renamed(&self, by: &dyn Fn(&str) -> String) -> Expression {
        match self {
            Expression::Number(_) | Expression::Name(_) => self.clone(),
            Expression::Pair(pair) => {
                Expression::Pair(Box::new((pair.0.renamed(by), pair.1, pair.2.renamed(by))))
            }
            Expression::Read(read) => {
                let (value, row, column) = &**read;
                Expression::Read(Box::new((by(value), row.renamed(by), column.renamed(by))))
            }
        }
    }

    /// The values that it reads.
    pub fn values<'a>(&'a self, found: &mut Vec<&'a str>) {
        match self {
            Expression::Number(_) | Expression::Name(_) => {}
            Expression::Pair(pair) => {
                pair.0.values(found);
                pair.2.values(found);
            }
            Expression::Read(read) => {
                found.push(&read.0);
                read.1.values(found);
                read.2.values(found);
            }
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
            Expression::Read(read) => {
                read.1.names(found);
                read.2.names(found);
            }
        }
    }

    /// The place that this gives, as the card calculates it, where a division drops its rest.
    /// `read` gives the whole number of a value at a row and a column.
    pub fn floor(&self, at: &Sizes, read: &dyn Fn(&str, u32, u32) -> u32) -> u32 {
        match self {
            Expression::Number(number) => *number,
            Expression::Name(name) => at[name].parse().expect("a whole number"),
            Expression::Pair(pair) => {
                let (left, right) = (pair.0.floor(at, read), pair.2.floor(at, read));
                match pair.1 {
                    Sign::Plus => left + right,
                    Sign::Minus => left - right,
                    Sign::Times => left * right,
                    Sign::Over => left / right,
                    Sign::Rest => left % right,
                }
            }
            Expression::Read(inside) => read(
                &inside.0,
                inside.1.floor(at, read),
                inside.2.floor(at, read),
            ),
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
            // Known only when the program runs.
            Expression::Read(_) => None,
        }
    }
}

impl fmt::Display for Expression {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let pair = match self {
            Expression::Number(number) => return write!(f, "{number}"),
            Expression::Name(name) => return write!(f, "{name}"),
            Expression::Read(read) => return write!(f, "{}[{}, {}]", read.0, read.1, read.2),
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
