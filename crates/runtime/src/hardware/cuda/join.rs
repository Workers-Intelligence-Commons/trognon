//! Puts the pieces written by hand together, in PTX.
//!
//! A compiled file holds the pieces. The lines of the code become its entry, `work`: they call the pieces, keep
//! what they give, repeat and choose. They calculate nothing by themselves.
//!
//! What comes after a kernel is written in the same way in the place that its author marked. The compiler would keep a function
//! there, and calling it makes the whole kernel slower.

use std::{collections::HashMap, fmt::Write, fs, io, path::Path};
use crate::kernel_selection::basic_operations::{Code, Given, Line, Type};

/// What each launch gives, in the order of `LAUNCH` in `base.cu`.
const LAUNCH: [(&str, u32); 5] = [("tables", 64), ("sizes", 64), ("mistake", 64), ("first", 64), ("how_many", 64)];

/// What the author of a kernel writes in place of a write: the address of the result, a place in it in 32 bits, and the number.
const MARK: &str = "trognon_give";

pub struct Pieces {
    text: String,
    /// The bits of what each function takes and gives.
    functions: HashMap<String, (Vec<u32>, Option<u32>)>,
}

fn bits(of: Type, is_large: bool) -> u32 {
    match of {
        Type::Real => 32,
        Type::Natural if !is_large => 32,
        _ => 64,
    }
}

/// The bits of each `.param` of a list.
fn params(list: &str) -> Vec<u32> {
    list.split(".param").skip(1).map(|x| if x.trim_start().starts_with(".b64") { 64 } else { 32 }).collect()
}

impl Pieces {
    pub fn new(text: &str) -> Pieces {
        let mut functions = HashMap::new();
        for found in text.split(".func").skip(1) {
            let found = found.trim_start();
            let (gives, rest) = match found.strip_prefix('(') {
                Some(rest) => rest.split_once(')').expect("the list ends"),
                None => ("", found),
            };
            let (name, rest) = rest.split_once('(').expect("a function has a list");
            let takes = rest.split_once(')').expect("the list ends").0;
            functions.insert(name.trim().to_owned(), (params(takes), params(gives).first().copied()));
        }
        Pieces { text: text.trim_end().to_owned(), functions }
    }

    pub fn join(&self, code: &Code) -> String {
        let mut writer = Writer { pieces: self, code, body: String::new(), made: 0 };
        for (name, bits) in LAUNCH {
            writer.say(&format!(".reg .b{bits} %{name}; ld.param.b{bits} %{name}, [launch_{name}];"));
        }
        for (k, &of) in code.types.iter().enumerate() {
            writer.say(&format!(".reg .b{} %held{k};", bits(of, code.is_large)));
        }
        writer.lines(&code.lines);
        let given = LAUNCH.map(|(name, bits)| format!(".param .u{bits} launch_{name}")).join(", ");
        format!("{}\n.visible .entry work({given})\n{{\n{}ret;\n}}\n", self.text, writer.body)
    }
}

/// What a compiled file holds after the lines that say its version and its hardware, and where this begins.
fn inside(text: &str) -> usize {
    let line = text.find(".address_size").expect("every compiled file says it");
    line + text[line..].find('\n').map_or(text.len() - line, |x| x + 1)
}

/// The same text without the other entries than this one. A kernel has one for each choice of its settings, and the driver would
/// prepare all of them with what comes next.
fn only(text: &str, entry: &str) -> String {
    const ENTRY: &str = ".visible .entry ";
    let mut parts = text.split(ENTRY);
    let mut all = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let mut depth = 0;
        let end = part.char_indices().find_map(|(k, x)| {
            depth += (x == '{') as i32 - (x == '}') as i32;
            (x == '}' && depth == 0).then_some(k + 1)
        });
        let (mine, rest) = part.split_at(end.unwrap_or(part.len()));
        if mine.split('(').next().is_some_and(|x| x.trim() == entry) {
            all.extend([ENTRY, mine]);
        }
        all.push_str(rest);
    }
    all
}

impl Pieces {
    /// This entry of a kernel with these pieces, and with `code` at each place that its author marked. None when there is no such
    /// place.
    pub fn after(&self, kernel: &str, entry: &str, code: &Code) -> Option<String> {
        let (head, body) = kernel.split_at(kernel.find(".address_size").map(|_| inside(kernel))?);
        let mut all = format!("{head}{}\n", &self.text[inside(&self.text)..]);
        let mut writer = Writer { pieces: self, code, body: String::new(), made: 0 };
        let body = only(body, entry);
        let mut parts = body.split(MARK);
        all.push_str(parts.next()?);
        let mut is_there = false;
        for part in parts {
            let (given, rest) = part.split_once(';')?;
            let [record, place, number] = given.split(',').map(str::trim).collect::<Vec<_>>()[..] else { return None };
            writer.body.clear();
            writer.say("{");
            for (k, (name, bits)) in LAUNCH.into_iter().enumerate() {
                // The threads are those of the kernel, so only the first three are there.
                let from = if k < 3 { format!("ld.global.b{bits} %{name}, [{record}+{}];", k * 8) } else { format!("mov.b{bits} %{name}, 0;") };
                writer.say(&format!(".reg .b{bits} %{name}; {from}"));
            }
            for (k, &of) in code.types.iter().enumerate() {
                writer.say(&format!(".reg .b{} %held{k};", bits(of, code.is_large)));
            }
            let [at, x] = code.given?.map(|x| x.0);
            writer.say(&if code.is_large { format!("cvt.u64.u32 %held{at}, {place};") } else { format!("mov.b32 %held{at}, {place};") });
            writer.say(&format!("mov.b32 %held{x}, {number};"));
            writer.lines(&code.lines);
            writer.say("}");
            all.push_str(&writer.body);
            all.push_str(rest);
            is_there = true;
        }
        is_there.then_some(all)
    }
}

struct Writer<'a> {
    pieces: &'a Pieces,
    code: &'a Code,
    body: String,
    made: u32,
}

impl Writer<'_> {
    fn say(&mut self, line: &str) {
        writeln!(self.body, "{line}").expect("a text can grow");
    }

    fn new_name(&mut self) -> u32 {
        self.made += 1;
        self.made
    }

    /// Numbers are written by their bits, so that nothing rounds them.
    fn value(&self, x: Given) -> String {
        match x {
            Given::Var(x) => format!("%held{}", x.0),
            Given::Real(x) => format!("{:#x}U", x.to_bits()),
            Given::Natural(x) => format!("{x:#x}U"),
            Given::Wide(x) => format!("{:#x}U", x.to_bits()),
        }
    }

    fn call(&mut self, piece: &str, given: &[Given], to: Option<u32>) {
        let (takes, gives) = &self.pieces.functions[piece];
        let mut all: Vec<String> = given.iter().map(|&x| self.value(x)).collect();
        if takes.len() > all.len() {
            all.extend(LAUNCH.map(|x| format!("%{}", x.0)));
        }
        assert_eq!(takes.len(), all.len(), "{piece} takes something else");
        let mut line = String::from("{ ");
        for (k, (x, bits)) in all.iter().zip(takes).enumerate() {
            write!(line, ".param .b{bits} given{k}; st.param.b{bits} [given{k}], {x}; ").expect("a text can grow");
        }
        let names: Vec<String> = (0..all.len()).map(|k| format!("given{k}")).collect();
        let list = if names.is_empty() { String::new() } else { format!(", ({})", names.join(", ")) };
        match gives {
            Some(bits) => {
                write!(line, ".param .b{bits} back; call.uni (back), {piece}{list}; ").expect("a text can grow");
                if let Some(to) = to {
                    write!(line, "ld.param.b{bits} %held{to}, [back]; ").expect("a text can grow");
                }
            }
            None => write!(line, "call.uni {piece}{list}; ").expect("a text can grow"),
        }
        self.say(&(line + "}"));
    }

    fn lines(&mut self, lines: &[Line]) {
        let bits_of_natural = bits(Type::Natural, self.code.is_large);
        for line in lines {
            match line {
                Line::Call { piece, given, to } => self.call(piece, given, to.map(|x| x.0)),
                Line::Set { to, from } => {
                    let bits = bits(self.code.types[to.0 as usize], self.code.is_large);
                    self.say(&format!("mov.b{bits} %held{}, {};", to.0, self.value(*from)));
                }
                Line::Repeat { index, count, body } => {
                    let (name, index) = (self.new_name(), format!("%held{}", index.0));
                    self.say(&format!(".reg .b{bits_of_natural} %count{name}; .reg .pred %is_done{name};"));
                    self.say(&format!("mov.b{bits_of_natural} %count{name}, {}; mov.b{bits_of_natural} {index}, 0;", self.value(*count)));
                    self.say(&format!("$head{name}: setp.ge.u{bits_of_natural} %is_done{name}, {index}, %count{name}; @%is_done{name} bra $end{name};"));
                    self.lines(body);
                    self.say(&format!("add.u{bits_of_natural} {index}, {index}, 1; bra $head{name};\n$end{name}:"));
                }
                Line::If { condition, yes, no } => {
                    let name = self.new_name();
                    self.say(&format!(".reg .b{bits_of_natural} %choice{name}; .reg .pred %is_no{name}; mov.b{bits_of_natural} %choice{name}, {};", self.value(*condition)));
                    self.say(&format!("setp.eq.u{bits_of_natural} %is_no{name}, %choice{name}, 0; @%is_no{name} bra $no{name};"));
                    self.lines(yes);
                    self.say(&format!("bra $after{name};\n$no{name}:"));
                    self.lines(no);
                    self.say(&format!("$after{name}:"));
                }
            }
        }
    }
}

/// This compiled code in the folder of a kernel, `code` or `joined`. None when it is not there for this hardware.
pub fn code_in(folder: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    match fs::read(folder.join(format!("{name}.ptx"))) {
        Err(x) if x.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each piece is sent as its author compiled it (ADR 0076): the entry comes after them.
    #[test]
    fn the_pieces_do_not_change() {
        for text in [include_str!(concat!(env!("OUT_DIR"), "/cuda/base.ptx")), include_str!(concat!(env!("OUT_DIR"), "/cuda/large.ptx"))] {
            let joined = Pieces::new(text).join(&Code::default());
            let rest = joined.strip_prefix(text.trim_end()).expect("a piece was changed");
            assert!(rest.starts_with("\n.visible .entry work("));
        }
    }
}
