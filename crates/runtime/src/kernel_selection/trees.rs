//! Reads a text written as a tree, for example `(+ a (* 2 b))`, and says which operation of the base each sign stands for. The
//! rules of the maths and the descriptions of the kernels are written so.

use std::fmt;
use trognon_user_program::{One, Two};

/// A text is refused, with its first wrong line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub line: usize,
    pub why: String,
}
impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.why)
    }
}

#[derive(Debug, Clone)]
pub struct Tree {
    /// Where it begins in the text.
    pub line: usize,
    pub node: Node,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Name(String),
    Number(f64),
    List(Vec<Tree>),
}
impl PartialEq for Tree {
    /// Where it is written changes nothing.
    fn eq(&self, other: &Tree) -> bool {
        self.node == other.node
    }
}
impl fmt::Display for Tree {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.node {
            Node::Name(x) => f.write_str(x),
            Node::Number(x) => write!(f, "{x}"),
            Node::List(all) => {
                f.write_str("(")?;
                for (k, x) in all.iter().enumerate() {
                    write!(f, "{}{x}", if k > 0 { " " } else { "" })?;
                }
                f.write_str(")")
            }
        }
    }
}

impl Tree {
    pub fn refuse<T>(&self, why: impl Into<String>) -> Result<T, Refused> {
        Err(Refused { line: self.line, why: why.into() })
    }
    pub fn name(&self) -> Option<&str> {
        if let Node::Name(x) = &self.node { Some(x) } else { None }
    }
    /// The word that comes first in a list, and what follows it.
    pub fn call(&self) -> Option<(&str, &[Tree])> {
        let Node::List(all) = &self.node else { return None };
        let (first, rest) = all.split_first()?;
        Some((first.name()?, rest))
    }
    /// It and everything in it.
    pub fn parts(&self) -> Vec<&Tree> {
        let inside = if let Node::List(all) = &self.node { &all[..] } else { &[] };
        std::iter::once(self).chain(inside.iter().flat_map(Tree::parts)).collect()
    }
    /// Every name and every number in it.
    pub fn leaves(&self) -> Vec<&Tree> {
        match &self.node {
            Node::List(all) => all.iter().flat_map(Tree::leaves).collect(),
            _ => vec![self],
        }
    }

    /// The only tree of this text. What follows a `;` is a comment until the end of the line.
    pub fn read(text: &str) -> Result<Tree, Refused> {
        let mut open: Vec<Tree> = vec![];
        let mut found: Option<Tree> = None;
        for (k, line) in text.lines().enumerate() {
            let line_number = k + 1;
            let refuse = |why: &str| Err(Refused { line: line_number, why: why.into() });
            let spaced = line.split(';').next().unwrap_or_default().replace('(', " ( ").replace(')', " ) ");
            for word in spaced.split_whitespace() {
                if found.is_some() {
                    return refuse("the text goes on after its end");
                }
                let node = match word {
                    "(" => {
                        open.push(Tree { line: line_number, node: Node::List(vec![]) });
                        continue;
                    }
                    ")" => match open.pop() {
                        Some(x) => x,
                        None => return refuse("a parenthesis ends and none began"),
                    },
                    _ => Tree { line: line_number, node: leaf(word) },
                };
                match open.last_mut() {
                    Some(Tree { node: Node::List(all), .. }) => all.push(node),
                    _ => found = Some(node),
                }
            }
        }
        match (open.first(), found) {
            (Some(x), _) => x.refuse("the end of this parenthesis is missing"),
            (None, Some(x)) => Ok(x),
            (None, None) => Err(Refused { line: 1, why: "the text is empty".into() }),
        }
    }
}

fn leaf(word: &str) -> Node {
    // Rust also reads `inf` and `nan` as numbers.
    let is_number = word.trim_start_matches('-').starts_with(|x: char| x.is_ascii_digit());
    match word.parse() {
        Ok(x) if is_number => Node::Number(x),
        _ => Node::Name(word.into()),
    }
}

/// The operation of the base on one number that has this sign.
pub fn one(sign: &str) -> Option<One> {
    Some(match sign {
        "exp" => One::Exp,
        "log" => One::Log,
        "sin" => One::Sin,
        "cos" => One::Cos,
        "floor" => One::Floor,
        _ => return None,
    })
}
/// The same on two numbers.
pub fn two(sign: &str) -> Option<Two> {
    Some(match sign {
        "+" => Two::Add,
        "-" => Two::Subtract,
        "*" => Two::Multiply,
        "/" => Two::Divide,
        "<" => Two::Less,
        "=" => Two::Equal,
        _ => return None,
    })
}
