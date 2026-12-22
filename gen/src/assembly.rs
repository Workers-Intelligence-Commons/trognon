//! The assembly language of Trognon (ADR 0031). Its instructions are the parts
//! of bricks, the kernels that people write. A composition says which parts
//! run and in which order, and where each value sits. It knows nothing of the
//! language of the bricks, which belongs to each backend.
//!
//! ```text
//! brick product matrix_product terms=64     a brick, the name of its source, its settings
//! memory input half4 64 x 256               a value in memory: type, numbers in a row, rows
//! here mixed half4 64 x 16                  a value the group keeps: type, numbers in a row, rows
//! own part half4 3072                       one row shared out between the threads, each keeps its part
//! product.left(r, c) = input[r, c]          where the brick finds one of its values
//! product.result(r, c) -> mixed[r, c]       the same, for a value that the brick changes
//! groups head 24                            one group of threads for each value of an index
//! each first 0 256 16                       the steps down to `end`, for each value of an index
//!     product.tile first, 0                 runs a part of a brick
//!     wait                                  what the group keeps is now visible to all its threads
//! end
//! ```
//!
//! Three more words calculate nothing. They say what Trognon has to know to join a
//! composition to another one:
//!
//! ```text
//! needs input[row, 0] 1 x 256 in turn       from here on, the group reads this piece: rows x numbers
//! needs input[row, c] 1 x 256 keeps 3072 from 0    the same, and it reads the whole row again later
//! gives result[row, 0] 1 x 256 in turn      this piece of a value is now ready
//! ask r = row * 16                          the steps can do any piece: `r` is its first row, then a
//! ask c = 0                                 second line gives its first column. Alone, the values here
//! ```
//!
//! `in turn` means that each thread in turn has four numbers side by side.

use std::{collections::BTreeMap, fmt};

#[derive(Debug, Clone, PartialEq)]
pub struct Composition {
    pub bricks: Vec<Brick>,
    pub values: Vec<Value>,
    pub links: Vec<Link>,
    /// The indexes that tell the groups apart, with their number of values.
    pub groups: Vec<(String, u32)>,
    /// When the steps can do any piece: the names that stand for its first row and its first
    /// column, each with what it is when the composition runs alone.
    pub asks: Vec<(String, String)>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Brick {
    pub name: String,
    pub source: String,
    /// Each one is a whole or decimal number, kept as it is written.
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Numbers of 32 bits, one by one.
    Single,
    /// Numbers of 16 bits, one by one.
    Half,
    /// Numbers of 16 bits, read and written four at a time.
    Half4,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Single => "single",
            Kind::Half => "half",
            Kind::Half4 => "half4",
        }
    }

    pub fn bytes(self) -> u32 {
        if self == Kind::Single { 4 } else { 2 }
    }

    pub fn together(self) -> u32 {
        if self == Kind::Half4 { 4 } else { 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Memory {
        rows: u32,
    },
    /// One row, shared out between the threads of a group. Each keeps its part.
    Own,
    /// Kept by each group for itself, with this number of rows.
    Here {
        rows: u32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub name: String,
    pub place: Place,
    pub kind: Kind,
    /// Numbers from the start of a row to the start of the next.
    pub row: u32,
}

/// Where a brick finds, or puts, one of its values.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub brick: String,
    pub port: String,
    pub indexes: Vec<String>,
    pub value: String,
    pub at_row: String,
    pub at_column: String,
    /// Whether the brick changes the value.
    pub changes: bool,
}

/// How the numbers of a piece are shared between the threads of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    /// Each thread in turn has four numbers side by side.
    Turn,
    /// In any other way.
    Any,
}

/// A rectangle of a value, by its corner and its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub value: String,
    pub row: String,
    pub column: String,
    pub rows: u32,
    pub columns: u32,
    pub spread: Spread,
}

/// The columns that a group goes on reading: the first one, which is a multiple of their
/// number, and how many.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub from: String,
    pub columns: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Run {
        brick: String,
        part: String,
        arguments: Vec<String>,
    },
    Each {
        index: String,
        from: u32,
        to: u32,
        by: u32,
        steps: Vec<Step>,
    },
    Wait,
    Needs {
        piece: Piece,
        kept: Kept,
    },
    Gives(Piece),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    pub line: usize,
    pub kind: MistakeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MistakeKind {
    /// The line is not one of the forms of the language.
    NotUnderstood,
    /// The same name stands for two things.
    NameTaken,
    /// The line uses a brick that no line before it introduces.
    UnknownBrick,
    /// The line uses a value that no line before it introduces.
    UnknownValue,
    /// The steps of an `each` that never ends, or that never advances.
    EndlessEach,
    /// An `end` without its `each`.
    LooseEnd,
    /// Nothing says how many groups run.
    NoGroups,
}

use MistakeKind::*;

fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Whole-number arithmetic on indexes. Nothing else may pass into a kernel.
fn is_expression(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_ +-*/%()".contains(c))
}

fn name(s: &str) -> Result<String, MistakeKind> {
    if is_name(s) {
        Ok(s.to_string())
    } else {
        Err(NotUnderstood)
    }
}

fn number(s: &str) -> Result<u32, MistakeKind> {
    s.parse().map_err(|_| NotUnderstood)
}

fn setting_value(s: &str) -> Result<String, MistakeKind> {
    let (whole, part) = s.split_once('.').unwrap_or((s, "0"));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if digits(whole) && digits(part) {
        Ok(s.to_string())
    } else {
        Err(NotUnderstood)
    }
}

fn kind(s: &str) -> Result<Kind, MistakeKind> {
    match s {
        "single" => Ok(Kind::Single),
        "half" => Ok(Kind::Half),
        "half4" => Ok(Kind::Half4),
        _ => Err(NotUnderstood),
    }
}

/// Cuts at the commas that are outside every bracket.
fn arguments(s: &str) -> Vec<String> {
    let (mut parts, mut depth) = (vec![String::new()], 0);
    for c in s.chars() {
        depth += (c == '(') as i32 - (c == ')') as i32;
        if c == ',' && depth == 0 {
            parts.push(String::new());
        } else {
            parts.last_mut().unwrap().push(c);
        }
    }
    parts.iter().map(|p| p.trim().to_string()).collect()
}

/// Multiplying by one changes nothing, so it goes away.
fn tidy(text: &str) -> String {
    let mut words: Vec<&str> = vec![];
    for word in text.split_whitespace() {
        if word == "1" && words.last() == Some(&"*") {
            words.pop();
        } else {
            words.push(word);
        }
    }
    words.join(" ")
}

/// Changes the names of a text one by one. The others stay as they are.
pub fn change_names(text: &str, change: impl Fn(&str) -> Option<String>) -> String {
    let (mut result, mut word) = (String::new(), String::new());
    for c in text.chars().map(Some).chain([None]) {
        match c {
            Some(c) if c.is_ascii_alphanumeric() || c == '_' => word.push(c),
            _ => {
                result += &change(&word).unwrap_or_else(|| word.clone());
                word.clear();
                result.extend(c);
            }
        }
    }
    result
}

/// `value[row, column] 1 x 256`, then `in turn` or nothing. Gives what follows.
fn piece(text: &str) -> Result<(Piece, Vec<&str>), MistakeKind> {
    let (value, rest) = text.split_once('[').ok_or(NotUnderstood)?;
    let (corner, size) = rest.split_once(']').ok_or(NotUnderstood)?;
    let corner = arguments(corner);
    let words: Vec<&str> = size.split_whitespace().collect();
    let ([row, column], [rows, "x", columns, rest @ ..]) = (corner.as_slice(), words.as_slice())
    else {
        return Err(NotUnderstood);
    };
    if !is_expression(row) || !is_expression(column) {
        return Err(NotUnderstood);
    }
    let (spread, rest) = match rest {
        ["in", "turn", rest @ ..] => (Spread::Turn, rest),
        _ => (Spread::Any, rest),
    };
    let piece = Piece {
        value: name(value)?,
        row: tidy(row),
        column: tidy(column),
        rows: number(rows)?,
        columns: number(columns)?,
        spread,
    };
    Ok((piece, rest.to_vec()))
}

/// A line that begins with `needs` or `gives`.
fn declared(line: &str) -> Result<Step, MistakeKind> {
    if let Some(text) = line.strip_prefix("gives ") {
        let (piece, rest) = piece(text)?;
        return if rest.is_empty() {
            Ok(Step::Gives(piece))
        } else {
            Err(NotUnderstood)
        };
    }
    let (piece, rest) = piece(line.strip_prefix("needs ").ok_or(NotUnderstood)?)?;
    let kept = match rest.as_slice() {
        [] => Kept {
            from: piece.column.clone(),
            columns: piece.columns,
        },
        ["keeps", columns, "from", from @ ..] if is_expression(&from.join(" ")) => Kept {
            from: tidy(&from.join(" ")),
            columns: number(columns)?,
        },
        _ => return Err(NotUnderstood),
    };
    Ok(Step::Needs { piece, kept })
}

fn link(line: &str) -> Result<Link, MistakeKind> {
    let changes = line.contains(" -> ");
    let arrow = if changes { " -> " } else { " = " };
    let (left, right) = line.split_once(arrow).ok_or(NotUnderstood)?;
    let (target, indexes) = left.split_once('(').ok_or(NotUnderstood)?;
    let (brick, port) = target.split_once('.').ok_or(NotUnderstood)?;
    let indexes = indexes.strip_suffix(')').ok_or(NotUnderstood)?;
    let (value, at) = right.split_once('[').ok_or(NotUnderstood)?;
    let at = arguments(at.strip_suffix(']').ok_or(NotUnderstood)?);
    let [at_row, at_column] = at.as_slice() else {
        return Err(NotUnderstood);
    };
    if !is_expression(at_row) || !is_expression(at_column) {
        return Err(NotUnderstood);
    }
    Ok(Link {
        brick: name(brick)?,
        port: name(port)?,
        indexes: arguments(indexes)
            .iter()
            .map(|i| name(i))
            .collect::<Result<_, _>>()?,
        value: name(value)?,
        at_row: at_row.clone(),
        at_column: at_column.clone(),
        changes,
    })
}

impl Composition {
    fn takes(&self, name: &str) -> bool {
        self.bricks.iter().any(|b| b.name == name) || self.values.iter().any(|v| v.name == name)
    }

    fn knows_brick(&self, name: &str) -> Result<(), MistakeKind> {
        self.bricks
            .iter()
            .any(|b| b.name == name)
            .then_some(())
            .ok_or(UnknownBrick)
    }

    fn value(&mut self, n: &str, k: &str, row: &str, place: Place) -> Result<(), MistakeKind> {
        if self.takes(n) {
            return Err(NameTaken);
        }
        self.values.push(Value {
            name: name(n)?,
            place,
            kind: kind(k)?,
            row: number(row)?,
        });
        Ok(())
    }

    fn declaration(&mut self, words: &[&str], line: &str) -> Result<bool, MistakeKind> {
        match words {
            ["brick", n, source, settings @ ..] => {
                let mut read = BTreeMap::new();
                for setting in settings {
                    let (key, value) = setting.split_once('=').ok_or(NotUnderstood)?;
                    if read.insert(name(key)?, setting_value(value)?).is_some() {
                        return Err(NameTaken);
                    }
                }
                if self.takes(n) {
                    return Err(NameTaken);
                }
                self.bricks.push(Brick {
                    name: name(n)?,
                    source: name(source)?,
                    settings: read,
                });
            }
            ["own", n, k, row] => self.value(n, k, row, Place::Own)?,
            ["memory", n, k, row, "x", rows] => self.value(
                n,
                k,
                row,
                Place::Memory {
                    rows: number(rows)?,
                },
            )?,
            ["here", n, k, row, "x", rows] => self.value(
                n,
                k,
                row,
                Place::Here {
                    rows: number(rows)?,
                },
            )?,
            ["ask", asked, "=", ..] if self.asks.len() < 2 => {
                let alone = line.split_once(" = ").unwrap().1;
                if !is_expression(alone) {
                    return Err(NotUnderstood);
                }
                self.asks.push((name(asked)?, tidy(alone)));
            }
            ["groups", pairs @ ..]
                if self.groups.is_empty() && matches!(pairs.len(), 2 | 4 | 6) =>
            {
                for pair in pairs.chunks(2) {
                    self.groups.push((name(pair[0])?, number(pair[1])?));
                }
            }
            _ if line.contains(" = ") || line.contains(" -> ") => {
                let link = link(line)?;
                self.knows_brick(&link.brick)?;
                if !self.values.iter().any(|v| v.name == link.value) {
                    return Err(UnknownValue);
                }
                if self
                    .links
                    .iter()
                    .any(|l| l.brick == link.brick && l.port == link.port)
                {
                    return Err(NameTaken);
                }
                self.links.push(link);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn parse(text: &str) -> Result<Composition, Mistake> {
        let mut composition = Composition {
            bricks: vec![],
            values: vec![],
            links: vec![],
            groups: vec![],
            asks: vec![],
            steps: vec![],
        };
        // The steps being read, the innermost last, with the line of their `each`.
        let mut open: Vec<(usize, Step)> = vec![];
        let mut last = 0;
        for (i, line) in text.lines().enumerate() {
            last = i + 1;
            let mistake = |kind| Mistake { line: i + 1, kind };
            let line = line.split('#').next().unwrap().trim();
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.is_empty() || composition.declaration(&words, line).map_err(mistake)? {
                continue;
            }
            let step = match words.as_slice() {
                ["wait"] => Step::Wait,
                ["needs" | "gives", ..] => {
                    let step = declared(line).map_err(mistake)?;
                    if let Step::Needs { piece, .. } | Step::Gives(piece) = &step
                        && !composition.values.iter().any(|v| v.name == piece.value)
                    {
                        return Err(mistake(UnknownValue));
                    }
                    step
                }
                ["each", index, from, to, by] => {
                    let each = Step::Each {
                        index: name(index).map_err(mistake)?,
                        from: number(from).map_err(mistake)?,
                        to: number(to).map_err(mistake)?,
                        by: number(by).map_err(mistake)?,
                        steps: vec![],
                    };
                    if matches!(each, Step::Each { by: 0, .. }) {
                        return Err(mistake(EndlessEach));
                    }
                    open.push((i + 1, each));
                    continue;
                }
                ["end"] => open.pop().ok_or(mistake(LooseEnd))?.1,
                [run, ..] => {
                    let (brick, part) = run.split_once('.').ok_or(mistake(NotUnderstood))?;
                    composition.knows_brick(brick).map_err(mistake)?;
                    let given = arguments(line[run.len()..].trim());
                    let given: Vec<_> = given.into_iter().filter(|a| !a.is_empty()).collect();
                    if !given.iter().all(|a| is_expression(a)) {
                        return Err(mistake(NotUnderstood));
                    }
                    let part = name(part).map_err(mistake)?;
                    Step::Run {
                        brick: brick.to_string(),
                        part,
                        arguments: given,
                    }
                }
                [] => unreachable!(),
            };
            match open.last_mut() {
                Some((_, Step::Each { steps, .. })) => steps.push(step),
                _ => composition.steps.push(step),
            }
        }
        if let Some((line, _)) = open.pop() {
            return Err(Mistake {
                line,
                kind: EndlessEach,
            });
        }
        // A piece has a row and a column.
        if composition.asks.len() == 1 {
            return Err(Mistake {
                line: last,
                kind: NotUnderstood,
            });
        }
        if composition.groups.is_empty() {
            return Err(Mistake {
                line: last,
                kind: NoGroups,
            });
        }
        Ok(composition)
    }
}

/// Writes the language that `Composition::parse` reads.
impl fmt::Display for Composition {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for Brick {
            name,
            source,
            settings,
        } in &self.bricks
        {
            write!(f, "brick {name} {source}")?;
            settings
                .iter()
                .try_for_each(|(key, value)| write!(f, " {key}={value}"))?;
            writeln!(f)?;
        }
        for Value {
            name,
            place,
            kind,
            row,
        } in &self.values
        {
            let kind = kind.name();
            match place {
                Place::Memory { rows } => writeln!(f, "memory {name} {kind} {row} x {rows}")?,
                Place::Here { rows } => writeln!(f, "here {name} {kind} {row} x {rows}")?,
                Place::Own => writeln!(f, "own {name} {kind} {row}")?,
            }
        }
        for Link {
            brick,
            port,
            indexes,
            value,
            at_row,
            at_column,
            changes,
        } in &self.links
        {
            let arrow = if *changes { "->" } else { "=" };
            writeln!(
                f,
                "{brick}.{port}({}) {arrow} {value}[{at_row}, {at_column}]",
                indexes.join(", ")
            )?;
        }
        write!(f, "groups")?;
        self.groups
            .iter()
            .try_for_each(|(index, count)| write!(f, " {index} {count}"))?;
        writeln!(f)?;
        self.asks
            .iter()
            .try_for_each(|(asked, alone)| writeln!(f, "ask {asked} = {alone}"))?;
        write_steps(&self.steps, "", f)
    }
}

fn write_steps(steps: &[Step], margin: &str, f: &mut fmt::Formatter) -> fmt::Result {
    for step in steps {
        write!(f, "{margin}")?;
        match step {
            Step::Run {
                brick,
                part,
                arguments,
            } => {
                writeln!(
                    f,
                    "{}",
                    format!("{brick}.{part} {}", arguments.join(", ")).trim_end()
                )?;
            }
            Step::Each {
                index,
                from,
                to,
                by,
                steps,
            } => {
                writeln!(f, "each {index} {from} {to} {by}")?;
                write_steps(steps, &format!("{margin}    "), f)?;
                writeln!(f, "{margin}end")?;
            }
            Step::Wait => writeln!(f, "wait")?,
            Step::Needs { piece, kept } => {
                writeln!(f, "needs {piece} keeps {} from {}", kept.columns, kept.from)?;
            }
            Step::Gives(piece) => writeln!(f, "gives {piece}")?,
        }
    }
    Ok(())
}

impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Piece {
            value,
            row,
            column,
            rows,
            columns,
            spread,
        } = self;
        let turn = if *spread == Spread::Turn {
            " in turn"
        } else {
            ""
        };
        write!(f, "{value}[{row}, {column}] {rows} x {columns}{turn}")
    }
}
