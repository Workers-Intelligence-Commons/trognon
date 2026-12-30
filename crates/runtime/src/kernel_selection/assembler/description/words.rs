//! Reads the text of a description: a small part of TOML, where each item is a list of single words and numbers. A
//! sentence is refused, because a mistake would hide in it.

use super::Refused;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    Name(String),
    Whole(u64),
    /// A number with a point or a power of ten, by its bits. Only the numbers of a table can be written so.
    Real(u64),
}

/// One list of words, and the line where it begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub line: usize,
    pub words: Vec<Word>,
}

/// The name of the kernel, then each part with its items.
pub struct Text {
    pub kernel: String,
    pub parts: Vec<(String, Vec<Item>)>,
}

pub fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase()) && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

struct Reader<'a> {
    rest: &'a str,
    line: usize,
}

impl Reader<'_> {
    fn refuse<T>(&self, why: impl Into<String>) -> Result<T, Refused> {
        Err(Refused { line: self.line, why: why.into() })
    }
    /// Leaves out spaces, ends of lines and comments.
    fn skip(&mut self) {
        while let Some(c) = self.rest.chars().next() {
            if c == '#' {
                self.rest = &self.rest[self.rest.find('\n').unwrap_or(self.rest.len())..];
            } else if c.is_whitespace() {
                self.line += (c == '\n') as usize;
                self.rest = &self.rest[c.len_utf8()..];
            } else {
                break;
            }
        }
    }
    fn takes(&mut self, sign: char) -> bool {
        self.skip();
        let found = self.rest.strip_prefix(sign);
        self.rest = found.unwrap_or(self.rest);
        found.is_some()
    }
    fn expect(&mut self, sign: char) -> Result<(), Refused> {
        if self.takes(sign) { Ok(()) } else { self.refuse(format!("{sign} is missing")) }
    }
    fn plain(&mut self) -> &str {
        self.skip();
        let end = self.rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(self.rest.len());
        let (found, rest) = self.rest.split_at(end);
        self.rest = rest;
        found
    }
    fn name(&mut self) -> Result<String, Refused> {
        let found = self.plain().to_owned();
        if is_name(&found) { Ok(found) } else { self.refuse("a name was expected, in small letters") }
    }
    fn quoted(&mut self) -> Result<String, Refused> {
        self.expect('"')?;
        let Some(end) = self.rest.find('"') else { return self.refuse("the end of a word is missing") };
        let found = self.rest[..end].to_owned();
        if !is_name(&found) {
            return self.refuse(format!("one word at a time, and not \"{found}\""));
        }
        self.rest = &self.rest[end + 1..];
        Ok(found)
    }
    fn word(&mut self) -> Result<Word, Refused> {
        self.skip();
        if self.rest.starts_with('"') {
            return Ok(Word::Name(self.quoted()?));
        }
        let end = self.rest.find(|c: char| !c.is_ascii_alphanumeric() && !"_.+-".contains(c)).unwrap_or(self.rest.len());
        let (found, rest) = self.rest.split_at(end);
        self.rest = rest;
        if found.contains(['.', 'e', '-'])
            && let Ok(x) = found.parse::<f64>()
            && x.is_finite()
        {
            return Ok(Word::Real(x.to_bits()));
        }
        // TOML has no whole number that begins with 0.
        match found.parse() {
            Ok(x) if found == "0" || !found.starts_with('0') => Ok(Word::Whole(x)),
            _ => self.refuse("a word between quotes or a whole number was expected"),
        }
    }
    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Result<T, Refused>) -> Result<Vec<T>, Refused> {
        self.expect('[')?;
        let mut all = vec![];
        while !self.takes(']') {
            all.push(one(self)?);
            if !self.takes(',') {
                self.expect(']')?;
                break;
            }
        }
        Ok(all)
    }
    fn item(&mut self) -> Result<Item, Refused> {
        self.skip();
        let line = self.line;
        let words = self.list(Self::word)?;
        if words.is_empty() { self.refuse("an item is empty") } else { Ok(Item { line, words }) }
    }
}

pub fn read(text: &str) -> Result<Text, Refused> {
    let mut r = Reader { rest: text, line: 1 };
    if r.name()? != "kernel" {
        return r.refuse("a description begins with the name of the kernel");
    }
    r.expect('=')?;
    let kernel = r.quoted()?;
    let mut parts: Vec<(String, Vec<Item>)> = vec![];
    loop {
        r.skip();
        if r.rest.is_empty() {
            return Ok(Text { kernel, parts });
        }
        let name = r.name()?;
        if parts.iter().any(|x| x.0 == name) {
            return r.refuse(format!("the part {name} is there twice"));
        }
        r.expect('=')?;
        let items = r.list(Reader::item)?;
        parts.push((name, items));
    }
}
