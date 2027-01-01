//! Puts the pieces written by hand together, in SPIR-V.
//!
//! A compiled file holds the pieces and an empty function, `work`. The lines of the code are written in it:
//! they call the pieces, keep what they give, repeat and choose. They calculate nothing by themselves.
//!
//! What comes after a kernel is written in the same way in `give`, which the author of the kernel left empty.

use super::link::link;
use std::{collections::HashMap, fs, io, path::Path};
use crate::kernel_selection::basic_operations::{Code, Given, Line, Type, Var};
use crate::kernel_selection::requests::Failure;

/// The numbers of the instructions, from the specification of SPIR-V.
mod op {
    pub const NAME: u32 = 5;
    pub const TYPE_BOOL: u32 = 20;
    pub const TYPE_INT: u32 = 21;
    pub const TYPE_FLOAT: u32 = 22;
    pub const TYPE_VECTOR: u32 = 23;
    pub const TYPE_POINTER: u32 = 32;
    pub const CONSTANT: u32 = 43;
    pub const FUNCTION: u32 = 54;
    pub const PARAMETER: u32 = 55;
    pub const FUNCTION_END: u32 = 56;
    pub const FUNCTION_CALL: u32 = 57;
    pub const VARIABLE: u32 = 59;
    pub const LOAD: u32 = 61;
    pub const STORE: u32 = 62;
    pub const LARGER: u32 = 113;
    pub const ADD: u32 = 128;
    pub const NOT_EQUAL: u32 = 171;
    pub const LESS: u32 = 176;
    pub const LOOP_MERGE: u32 = 246;
    pub const SELECTION_MERGE: u32 = 247;
    pub const LABEL: u32 = 248;
    pub const BRANCH: u32 = 249;
    pub const BRANCH_IF: u32 = 250;
    pub const RETURN: u32 = 253;
    pub const IN_FUNCTION: u32 = 7;
}
const HEADER: usize = 5;
/// The place, in the header, of a number larger than every name used.
const BOUND: usize = 3;

/// A compiled file, and where things are in it.
pub struct Pieces {
    words: Vec<u32>,
    /// The name and the result of each function.
    functions: HashMap<String, (u32, u32)>,
    types: HashMap<Type, u32>,
    /// The bits of a natural.
    natural: u32,
    pointers: HashMap<u32, u32>,
    truth: u32,
    /// Where the first function begins, and where the empty one begins and ends.
    first: usize,
    work: (usize, usize),
    /// What the empty function takes: a name and its type.
    takes: Vec<(u32, u32)>,
    half: u32,
}

impl Pieces {
    pub fn new(file: &[u8]) -> Pieces {
        Pieces::read(words_of(file), "work").expect("the compiled file has no function `work` to fill")
    }
    /// A kernel that lets something come after it, with the pieces of `base`. It fails when its author did not leave the function
    /// `give`, which takes where the result goes, a place in it and a number.
    pub fn after(base: &[u8], kernel: &[u8]) -> Result<Pieces, Failure> {
        let words = link(&words_of(kernel), &words_of(base)).ok_or(Failure::Lacks("a way to join a kernel compiled for another version of Vulkan"))?;
        let no_function = || Failure::NoFunction("give".into());
        let new = Pieces::read(words, "give").ok_or_else(no_function)?;
        let types: Vec<u32> = new.takes.iter().map(|x| x.1).collect();
        (types == [new.types[&Type::Address], new.half, new.types[&Type::Real]]).then_some(new).ok_or_else(no_function)
    }
    /// `empty` is the function to fill.
    fn read(words: Vec<u32>, empty: &str) -> Option<Pieces> {
        let (mut names, mut functions, mut types) = (HashMap::new(), HashMap::new(), HashMap::new());
        let (mut pointers, mut truth, mut first, mut work) = (HashMap::new(), 0, 0, (0, 0));
        let (mut half, mut natural, mut takes) = (0, 0, vec![]);
        let mut at = HEADER;
        while at < words.len() {
            let long = (words[at] >> 16) as usize;
            let line = &words[at..at + long];
            match (line[0] & 0xFFFF, &line[1..]) {
                (op::NAME, [id, name @ ..]) => {
                    let bytes: Vec<u8> = name.iter().flat_map(|x| x.to_le_bytes()).collect();
                    // glslang writes the types of what a function takes after its name.
                    let end = bytes.iter().position(|&b| b == b'(' || b == 0).unwrap_or(bytes.len());
                    names.insert(*id, String::from_utf8_lossy(&bytes[..end]).into_owned());
                }
                (op::TYPE_BOOL, [id]) => truth = *id,
                (op::TYPE_INT, [id, bits @ (32 | 64), 0]) => {
                    if *bits == 32 {
                        half = *id;
                    }
                    // A file with naturals of 64 bits also has those of 32 bits.
                    if *bits > natural {
                        natural = *bits;
                        types.insert(Type::Natural, *id);
                    }
                }
                (op::TYPE_FLOAT, [id, 32, ..]) => drop(types.insert(Type::Real, *id)),
                (op::TYPE_FLOAT, [id, 64, ..]) => drop(types.insert(Type::Wide, *id)),
                (op::TYPE_VECTOR, [id, of, 2]) if half == *of => {
                    types.insert(Type::Address, *id);
                }
                (op::TYPE_POINTER, [id, op::IN_FUNCTION, of]) => drop(pointers.insert(*of, *id)),
                (op::FUNCTION, [gives, id, ..]) => {
                    if first == 0 {
                        first = at;
                    }
                    let name = names.get(id).cloned().unwrap_or_default();
                    if name == empty {
                        work.0 = at + long;
                    }
                    // A kernel can have functions named like those of the base, which come after its own.
                    functions.insert(name, (*id, *gives));
                }
                (op::PARAMETER, [of, id]) if work.0 > 0 && work.1 == 0 => {
                    takes.push((*id, *of));
                    work.0 = at + long;
                }
                (op::FUNCTION_END, _) if work.0 > 0 && work.1 == 0 => work.1 = at,
                _ => {}
            }
            at += long;
        }
        (work.1 > 0).then_some(Pieces { words, functions, types, natural, pointers, truth, first, work, takes, half })
    }

    pub fn join(&self, code: &Code) -> Vec<u32> {
        let mut writer = Writer { pieces: self, code, next: self.words[BOUND], constants: vec![], known: HashMap::new(), body: vec![], vars: vec![] };
        writer.start();
        if let Some(given) = code.given {
            writer.take(given);
        }
        writer.lines(&code.lines);
        writer.write(op::RETURN, &[]);
        let mut words = self.words[..self.first].to_vec();
        words[BOUND] = writer.next;
        words.extend(writer.constants);
        words.extend(&self.words[self.first..self.work.0]);
        words.extend(writer.body);
        words.extend(&self.words[self.work.1..]);
        words
    }
}

struct Writer<'a> {
    pieces: &'a Pieces,
    code: &'a Code,
    next: u32,
    constants: Vec<u32>,
    known: HashMap<(Type, u64), u32>,
    body: Vec<u32>,
    vars: Vec<u32>,
}

impl Writer<'_> {
    fn new_name(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    fn write(&mut self, what: u32, given: &[u32]) {
        self.body.push((given.len() as u32 + 1) << 16 | what);
        self.body.extend(given);
    }

    fn label(&mut self, name: u32) {
        self.write(op::LABEL, &[name]);
    }

    fn start(&mut self) {
        let label = self.new_name();
        self.label(label);
        for of in &self.code.types {
            let (name, pointer) = (self.new_name(), self.pieces.pointers[&self.pieces.types[of]]);
            self.write(op::VARIABLE, &[pointer, name, op::IN_FUNCTION]);
            self.vars.push(name);
        }
    }

    /// Keeps the place and the number that a kernel gives, and tells the pieces where their launch is.
    fn take(&mut self, [place, number]: [Var; 2]) {
        let [(record, _), (at, of), (x, _)] = self.pieces.takes[..] else { unreachable!("it was looked at with the kernel") };
        let (function, gives) = self.pieces.functions["take"];
        let name = self.new_name();
        self.write(op::FUNCTION_CALL, &[gives, name, function, record]);
        let mut at = at;
        let natural = self.pieces.types[&Type::Natural];
        if natural != of {
            let name = self.new_name();
            self.write(op::LARGER, &[natural, name, at]);
            at = name;
        }
        self.keep(place, at);
        self.keep(number, x);
    }

    fn constant(&mut self, of: Type, bits: u64) -> u32 {
        if let Some(&name) = self.known.get(&(of, bits)) {
            return name;
        }
        let name = self.new_name();
        let words = if of == Type::Wide || of == Type::Natural && self.pieces.natural == 64 { 2 } else { 1 };
        self.constants.extend([(3 + words) << 16 | op::CONSTANT, self.pieces.types[&of], name, bits as u32]);
        if words == 2 {
            self.constants.push((bits >> 32) as u32);
        }
        self.known.insert((of, bits), name);
        name
    }

    fn value(&mut self, x: Given) -> u32 {
        match x {
            Given::Real(x) => self.constant(Type::Real, x.to_bits() as u64),
            Given::Natural(x) => self.constant(Type::Natural, x),
            Given::Wide(x) => self.constant(Type::Wide, x.to_bits()),
            Given::Var(var) => {
                let of = self.pieces.types[&self.code.type_of(x)];
                let name = self.new_name();
                self.write(op::LOAD, &[of, name, self.vars[var.0 as usize]]);
                name
            }
        }
    }

    fn keep(&mut self, to: Var, value: u32) {
        self.write(op::STORE, &[self.vars[to.0 as usize], value]);
    }

    /// Whether this comparison of two naturals is true.
    fn compare(&mut self, how: u32, a: u32, b: u32) -> u32 {
        let name = self.new_name();
        self.write(how, &[self.pieces.truth, name, a, b]);
        name
    }

    fn lines(&mut self, lines: &[Line]) {
        for line in lines {
            match line {
                Line::Call { piece, given, to } => {
                    let (function, gives) = self.pieces.functions[piece];
                    let given: Vec<u32> = given.iter().map(|&x| self.value(x)).collect();
                    let name = self.new_name();
                    self.write(op::FUNCTION_CALL, &[&[gives, name, function], &given[..]].concat());
                    if let Some(to) = to {
                        self.keep(*to, name);
                    }
                }
                Line::Set { to, from } => {
                    let value = self.value(*from);
                    self.keep(*to, value);
                }
                Line::Repeat { index, count, body } => {
                    let [head, test, inside, step, end] = std::array::from_fn(|_| self.new_name());
                    let (count, zero, one) = (self.value(*count), self.constant(Type::Natural, 0), self.constant(Type::Natural, 1));
                    self.keep(*index, zero);
                    self.write(op::BRANCH, &[head]);
                    self.label(head);
                    self.write(op::LOOP_MERGE, &[end, step, 0]);
                    self.write(op::BRANCH, &[test]);
                    self.label(test);
                    let now = self.value((*index).into());
                    let is_inside = self.compare(op::LESS, now, count);
                    self.write(op::BRANCH_IF, &[is_inside, inside, end]);
                    self.label(inside);
                    self.lines(body);
                    self.write(op::BRANCH, &[step]);
                    self.label(step);
                    let (now, after) = (self.value((*index).into()), self.new_name());
                    self.write(op::ADD, &[self.pieces.types[&Type::Natural], after, now, one]);
                    self.keep(*index, after);
                    self.write(op::BRANCH, &[head]);
                    self.label(end);
                }
                Line::If { condition, yes, no } => {
                    let [first, second, end] = std::array::from_fn(|_| self.new_name());
                    let (condition, zero) = (self.value(*condition), self.constant(Type::Natural, 0));
                    let is_true = self.compare(op::NOT_EQUAL, condition, zero);
                    self.write(op::SELECTION_MERGE, &[end, 0]);
                    self.write(op::BRANCH_IF, &[is_true, first, second]);
                    for (label, lines) in [(first, yes), (second, no)] {
                        self.label(label);
                        self.lines(lines);
                        self.write(op::BRANCH, &[end]);
                    }
                    self.label(end);
                }
            }
        }
    }
}

fn words_of(file: &[u8]) -> Vec<u32> {
    file.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().expect("four bytes"))).collect()
}

/// This compiled code in the folder of a kernel, `code` or `joined`. None when it is not there for this hardware.
pub fn code_in(folder: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    match fs::read(folder.join(format!("{name}.spv"))) {
        Err(x) if x.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    use crate::kernel_selection::basic_operations::base::PIECES;

    /// A driver can accept a wrong file and calculate something else, so the validator of Khronos reads one that
    /// holds every piece, with variables and with constants, inside loops and choices.
    #[test]
    fn what_is_joined_is_valid() {
        let mut code = Code::default();
        let types = [Type::Real, Type::Natural, Type::Wide, Type::Address];
        let vars = types.map(|of| code.var(of));
        let var = |of: Type| vars[types.iter().position(|x| *x == of).unwrap()];
        let constant = |of: Type| match of {
            Type::Real => Given::Real(1.5),
            Type::Natural => Given::Natural(3),
            Type::Wide => Given::Wide(-7.0),
            Type::Address => var(of).into(),
        };
        let mut calls = vec![];
        for piece in PIECES {
            let gives = piece.gives.map(var);
            calls.push(Line::Call { piece: piece.name.into(), given: piece.takes.iter().map(|&x| var(x).into()).collect(), to: gives });
            calls.push(Line::Call { piece: piece.name.into(), given: piece.takes.iter().map(|&x| constant(x)).collect(), to: gives });
        }
        calls.push(Line::Set { to: var(Type::Real), from: Given::Real(f32::NAN) });
        let (i, j) = (code.var(Type::Natural), code.var(Type::Natural));
        let choice = Line::If { condition: i.into(), yes: calls.clone(), no: vec![] };
        let inner = Line::Repeat { index: j, count: i.into(), body: vec![choice, Line::If { condition: j.into(), yes: vec![], no: calls.clone() }] };
        code.lines = calls;
        code.lines.push(Line::Repeat { index: i, count: Given::Natural(4), body: vec![inner] });

        for file in [&include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/base.spv"))[..], include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/large.spv"))] {
            let (pieces, joined) = (Pieces::new(file), Pieces::new(file).join(&code));
            is_valid(&joined);
            // Each piece is sent as its author compiled it (ADR 0061): only `work` is filled.
            let start = joined.windows(pieces.work.0 - pieces.first).position(|x| *x == pieces.words[pieces.first..pieces.work.0]);
            assert!(start.is_some() && joined.ends_with(&pieces.words[pieces.work.1..]), "a piece was changed");
            let is_kept = |k: usize| k == BOUND || joined[k] == pieces.words[k];
            assert!((0..pieces.first).all(is_kept), "what stands before the pieces was changed");
        }
    }

    fn is_valid(words: &[u32]) {
        let bytes: Vec<u8> = words.iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut validator = Command::new("spirv-val")
            .args(["--target-env", "vulkan1.3", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spirv-val, of SPIRV-Tools, has to be installed to test the Vulkan backend");
        validator.stdin.take().unwrap().write_all(&bytes).unwrap();
        let said = validator.wait_with_output().unwrap();
        assert!(said.status.success(), "{}{}", String::from_utf8_lossy(&said.stdout), String::from_utf8_lossy(&said.stderr));
    }
}
