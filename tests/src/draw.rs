//! Programs of one operation, with sizes and numbers drawn at random.

use crate::{Numbers, Random, operations};
use trognon_gen::{
    operation::{Operation, Role},
    program::{Program, Rows},
    schedule::{Kind, SHARED},
    text::{Expression, Sizes},
};

/// Draws sizes until the operation accepts them. Gives the text of the program too.
pub fn draw(operation: &Operation, random: &mut Random, from: &[u32]) -> (String, Program) {
    let operations = operations();
    for _ in 0..200_000 {
        let mut pick = || from[(random.share() * from.len() as f32) as usize];
        let mut sizes = Sizes::new();
        let mut names = vec![];
        for port in &operation.ports {
            port.row.names(&mut names);
            port.rows.names(&mut names);
            port.below.iter().for_each(|b| b.names(&mut names));
        }
        names.extend(operation.numbers.iter().map(|n| n.0.as_str()));
        for name in names {
            sizes
                .entry(name.to_string())
                .or_insert_with(|| pick().to_string());
        }
        for (name, formula) in &operation.sizes {
            if let Some(size) = formula.size(&sizes) {
                sizes.insert(name.clone(), size.to_string());
            }
        }
        if let Some(text) = text(operation, &sizes)
            && let Ok(program) = Program::parse(&text, &operations)
        {
            return (text, program);
        }
    }
    panic!("no sizes suit `{}`", operation.name);
}

fn text(operation: &Operation, sizes: &Sizes) -> Option<String> {
    let mut text = "trognon program 1\n".to_string();
    for port in operation.ports.iter().filter(|p| p.role != Role::Gives) {
        let size = |e: &Expression| e.size(sizes).filter(|s| *s > 0);
        let (row, rows) = (size(&port.row)?, size(&port.rows)?);
        text += &format!("give {} {} {row} x {rows}", port.name, port.kind.name());
        if let Some(below) = &port.below {
            text += &format!(" below {}", size(below)?);
        }
        text += "\n";
    }
    let named = |role| operation.with(role).map(|p| p.1.name.clone());
    let made: Vec<_> = named(Role::Gives).chain(named(Role::Changes)).collect();
    let taken = operation.ports.iter().filter(|p| p.role != Role::Gives);
    let numbers = operation.numbers.iter();
    let taken: Vec<_> = taken
        .map(|p| p.name.clone())
        .chain(numbers.map(|n| format!("{} = {}", n.0, sizes[&n.0])))
        .collect();
    Some(format!(
        "{text}want {} = {}({})",
        made.join(", "),
        operation.name,
        taken.join(", ")
    ))
}

/// Numbers for all that a program gives. Two of them are almost never equal, except
/// whole ones.
pub fn numbers(program: &Program, random: &mut Random) -> Vec<Vec<f32>> {
    let given = program.given.iter().map(|id| {
        let value = &program.values[*id];
        let count = (value.row * value.rows) as usize;
        let mut one = |_| match value.below {
            Some(below) => (random.share() * below as f32).floor(),
            None => random.share() * 2.0 - 1.0,
        };
        (0..count).map(&mut one).collect()
    });
    given.collect()
}

/// The lines that give the values of a program, and what stands for each value in the operation.
#[derive(Default)]
struct Given {
    lines: String,
    count: usize,
}

impl Given {
    fn add(&mut self, kind: &str, row: u32, rows: u32) -> String {
        self.count += 1;
        let name = format!("v{}", self.count);
        self.lines += &format!("give {name} {kind} {row} x {rows}\n");
        name
    }

    fn places(&mut self, row: u32, rows: u32, below: u32) -> String {
        let name = self.add("whole", row, rows);
        self.lines.pop();
        self.lines += &format!(" below {below}\n");
        name
    }

    /// Places in one or several rows, `count` in all.
    fn cut(&mut self, random: &mut Random, count: u32, below: u32) -> String {
        let row = divisor(random, count);
        self.places(row, count / row, below)
    }

    /// A way to read `row` x `rows` numbers of this kind.
    fn view(
        &mut self,
        random: &mut Random,
        kind: Kind,
        [row, rows]: [u32; 2],
        below: &str,
    ) -> String {
        let (mut wide, mut tall, mut view) = (row, rows, String::new());
        match random.below(6) {
            0 => {
                let (of, more) = (divisor(random, rows), 1 + random.below(5) as u32);
                tall = of * more;
                let by = self.cut(random, rows / of, more);
                view += &format!(
                    "[rows {by}{}]",
                    if of == 1 {
                        String::new()
                    } else {
                        format!(" by {of}")
                    }
                );
            }
            1 => {
                let times = divisor(random, rows);
                tall = rows / times;
                view += &format!("[rows repeated {times}]");
            }
            _ => {}
        }
        let columns = random.below(6);
        let parted = columns < 2;
        match columns {
            0 => {
                let from = random.below(9) as u32;
                wide = from + row + random.below(9) as u32;
                view += &format!("[{from} to {}]", from + row);
            }
            1 => {
                wide = 1 + random.below(70) as u32;
                let rows = random.one(&[1, rows]);
                view += &format!("[{}]", self.places(row, rows, wide));
            }
            _ => {}
        }
        if kind == Kind::Half && random.below(3) == 0 {
            wide = wide.next_multiple_of(SHARED);
            if !parted && wide != row {
                view += &format!("[0 to {row}]");
            }
            let powers = self.add("power", wide / SHARED, tall);
            let small = random.one(&["quarter", "eighth"]);
            let name = self.add(small, wide, tall);
            self.lines.pop();
            self.lines += &format!(" scaled by {powers}\n");
            return name + &view;
        }
        let name = self.add(kind.name(), wide, tall);
        self.lines.pop();
        self.lines += &format!("{below}\n");
        name + &view
    }
}

fn divisor(random: &mut Random, of: u32) -> u32 {
    let all: Vec<u32> = (1..=of).filter(|d| of.is_multiple_of(*d)).collect();
    random.one(&all)
}

/// A program that does the operation of another one on what it reads, or writes, in ways drawn at
/// random: chosen or repeated rows, a part of each row, chosen places, numbers of 8 or 4 bits.
pub fn with_views(program: &Program, random: &mut Random) -> String {
    let applied = &program.operations[0];
    let mut given = Given::default();
    let (mut taken, mut changed, mut made) = (vec![], vec![], vec![]);
    for (id, port) in applied.values.iter().zip(&applied.operation.ports) {
        let value = &program.values[*id];
        let below = value.below.map_or(String::new(), |b| format!(" below {b}"));
        match port.role {
            Role::Takes => {
                let size = [value.row, value.rows];
                taken.push(given.view(random, value.kind, size, &below));
            }
            Role::Changes => {
                let name = given.add(value.kind.name(), value.row, value.rows);
                changed.push(name.clone());
                taken.push(name);
            }
            Role::Gives if random.below(3) == 0 => {
                let of = divisor(random, value.rows);
                let more = value.rows / of + random.below(4) as u32;
                let memory = given.add(value.kind.name(), value.row, more * of);
                given.lines.pop();
                given.lines += &format!("{below}\n");
                let at = given.cut(random, value.rows / of, more);
                made.push(format!("{memory}[rows {at} by {of}]"));
            }
            Role::Gives => made.push(format!("made{}", made.len())),
        }
    }
    let numbers = applied.operation.numbers.iter();
    let numbers = numbers.map(|n| format!("{} = {}", n.0, applied.sizes[&n.0]));
    let want = if made.iter().any(|m| m.contains('[')) {
        ""
    } else {
        "want "
    };
    format!(
        "trognon program 1\n{}{want}{} = {}({})",
        given.lines,
        [made, changed].concat().join(", "),
        applied.operation.name,
        taken
            .into_iter()
            .chain(numbers)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// Numbers of these kinds for all that a program gives, by the name of each value.
pub fn of_kinds(
    program: &Program,
    random: &mut Random,
    mut kind: impl FnMut(&mut Random, &str) -> Numbers,
) -> Vec<Vec<f32>> {
    let port_of = |id: usize| {
        let ports = program.operations.iter().flat_map(|o| {
            let ports = o.operation.ports.iter().map(|p| p.name.as_str());
            ports
                .zip(&o.values)
                .map(|(p, v)| (&o.operation.name[..], p, *v))
        });
        ports
            .filter(|(_, _, v)| *v == id)
            .map(|(o, p, _)| (o, p))
            .next()
    };
    // Two rows must not go to the same place.
    let is_target = |id: usize| {
        program.operations.iter().any(|o| {
            let ports = o.operation.ports.iter().zip(&o.views);
            ports.into_iter().any(|(p, view)| {
                p.role != Role::Takes
                    && matches!(view.rows, Some(Rows::Chosen { by, .. }) if by == id)
            })
        })
    };
    let given = program.given.iter().map(|id| {
        let value = &program.values[*id];
        let count = (value.row * value.rows) as usize;
        if let Some(below) = value.below {
            if is_target(*id) {
                let mut all: Vec<f32> = (0..below).map(|p| p as f32).collect();
                return (0..count)
                    .map(|_| all.swap_remove(random.below(all.len())))
                    .collect();
            }
            return (0..count)
                .map(|_| random.below(below as usize) as f32)
                .collect();
        }
        let codes = |random: &mut Random, from: usize, to: usize| {
            (0..count)
                .map(|_| (from + random.below(to - from)) as f32)
                .collect::<Vec<_>>()
        };
        match value.kind {
            // Every product with these is exact in 16 bits. The keys stay small, as below.
            Kind::Power => {
                let mut scaled = program.values.iter().enumerate();
                let scaled = scaled.find(|(_, v)| v.scaled.as_deref() == Some(&value.name[..]));
                let small = scaled.filter(|(v, _)| {
                    matches!(port_of(*v), Some(("linear_attention", "queries" | "keys")))
                });
                return match small {
                    Some((_, v)) if v.kind == Kind::Quarter => codes(random, 113, 115),
                    Some(_) => codes(random, 118, 121),
                    None => codes(random, 122, 135),
                };
            }
            Kind::Quarter => {
                let valid = |c: f32| if c as u8 & 127 == 127 { 0.0 } else { c };
                return codes(random, 0, 256).into_iter().map(valid).collect();
            }
            Kind::Eighth => return codes(random, 0, 16),
            _ => {}
        }
        // The state has to stay of a size that numbers can hold, as in a model.
        let between = |random: &mut Random, from: f32, to: f32| {
            (0..count)
                .map(|_| from + (to - from) * random.share())
                .collect()
        };
        match port_of(*id) {
            Some(("linear_attention", "queries" | "keys")) => {
                let state = program
                    .operations
                    .iter()
                    .flat_map(|o| o.operation.ports.iter().zip(&o.values));
                let state = state
                    .filter(|(p, _)| p.name == "state")
                    .map(|(_, v)| *v)
                    .next()
                    .unwrap();
                let key = program.values[state].row;
                random.halves(count, 1.0 / (key as f32).sqrt())
            }
            Some(("linear_attention", "keep")) => between(random, 0.8, 1.0),
            Some(("linear_attention", "strength")) => between(random, 0.0, 1.0),
            _ => {
                let kind = kind(random, &value.name);
                random.of_kind(count, kind)
            }
        }
    });
    given.collect()
}

/// Sizes that the kernels of an operation accept.
pub fn suited(operation: &Operation, random: &mut Random) -> Vec<Program> {
    let sizes = [1, 2, 3, 4, 16, 32, 64, 128, 256, 512];
    let drawn = std::iter::repeat_with(|| draw(operation, random, &sizes).1).take(3000);
    drawn.collect()
}
