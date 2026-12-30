//! Puts the pieces of the base in the module of a kernel, in SPIR-V. Nothing in the kernel changes: the pieces get names that
//! it does not use, and their types are its own where it already has them, because a module cannot say a type twice.

use std::collections::HashMap;

const HEADER: usize = 5;
const VERSION: usize = 1;
const BOUND: usize = 3;

/// The numbers of the instructions, from the specification of SPIR-V.
mod op {
    pub const EXTENSION: u32 = 10;
    pub const IMPORT: u32 = 11;
    pub const MEMORY_MODEL: u32 = 14;
    pub const ENTRY_POINT: u32 = 15;
    pub const EXECUTION_MODE: u32 = 16;
    pub const CAPABILITY: u32 = 17;
    pub const FUNCTION: u32 = 54;
    pub const VARIABLE: u32 = 59;
}
/// The execution mode that says how many threads a group has. It is the one of the kernel.
const LOCAL_SIZE: u32 = 17;

/// The parts of a module, in the order that the specification wants.
const CAPABILITIES: usize = 0;
const EXTENSIONS: usize = 1;
const IMPORTS: usize = 2;
const MODEL: usize = 3;
const ENTRY: usize = 4;
const MODES: usize = 5;
const NAMES: usize = 7;
const DECORATIONS: usize = 9;
const TYPES: usize = 10;
const FUNCTIONS: usize = 11;

fn parts(words: &[u32]) -> Option<[Vec<&[u32]>; 12]> {
    let mut all: [Vec<&[u32]>; 12] = Default::default();
    let (mut at, mut is_code) = (HEADER, false);
    while at < words.len() {
        let line = words.get(at..at + (words[at] >> 16) as usize).filter(|x| !x.is_empty())?;
        is_code |= line[0] & 0xFFFF == op::FUNCTION;
        let part = match line[0] & 0xFFFF {
            _ if is_code => FUNCTIONS,
            op::CAPABILITY => CAPABILITIES,
            op::EXTENSION => EXTENSIONS,
            op::IMPORT => IMPORTS,
            op::MEMORY_MODEL => MODEL,
            op::ENTRY_POINT => ENTRY,
            op::EXECUTION_MODE | 331 => MODES,
            2..=4 | 7 => 6,
            5 | 6 => NAMES,
            330 => 8,
            71..=75 | 332 | 5632 | 5633 => DECORATIONS,
            _ => TYPES,
        };
        all[part].push(line);
        at += line.len();
    }
    Some(all)
}

/// Which words after the first one are names, for the instructions that the base has.
fn is_name(what: u32, k: usize) -> bool {
    match what {
        // What follows is a text or numbers.
        5 | 6 | 19..=22 | 39 | 71 | 72 | 247 => k == 0,
        23 | 43 | 62 | 246 => k < 2,
        61 | 81 | 250 => k < 3,
        32 => k == 0 || k == 2,
        54 => k != 2,
        12 => k != 3,
        59 => k != 2,
        11 => k == 0,
        28..=30 | 33 | 44 | 55..=57 | 65 | 80 | 109..=204 | 230 | 245 | 248 | 249 | 253 | 254 => true,
        _ => unreachable!("the base has an instruction {what}, and nothing says which of its words are names"),
    }
}

/// The kernel with the pieces of the base. None when the two cannot be in one module.
pub fn link(kernel: &[u32], base: &[u32]) -> Option<Vec<u32>> {
    let (mut all, more) = (parts(kernel)?.map(|x| x.concat()), parts(base)?);
    let mine = parts(kernel)?;
    let [entry] = mine[ENTRY][..] else { return None };
    // The rules for what an entry point has to name change with the version.
    if kernel[VERSION] != base[VERSION] || mine[MODEL] != more[MODEL] {
        return None;
    }
    let far = kernel[BOUND];
    // The first word of a type, then what follows its name. Two tables or structures written alike can be decorated in two ways.
    let of_type = |line: &[u32]| matches!(line[0] & 0xFFFF, 19..=24 | 32 | 33).then(|| [&line[..1], &line[2..]].concat());
    let known: HashMap<Vec<u32>, u32> = mine[TYPES].iter().filter_map(|x| Some((of_type(x)?, x[1]))).collect();
    let mut same: HashMap<u32, u32> = HashMap::new();
    let renamed = |line: &[u32], same: &HashMap<u32, u32>| -> Vec<u32> {
        let name = |(k, x): (usize, &u32)| if is_name(line[0] & 0xFFFF, k) { same.get(x).copied().unwrap_or(x + far) } else { *x };
        line[..1].iter().copied().chain(line[1..].iter().enumerate().map(name)).collect()
    };
    let mut variables = vec![];
    for line in &more[TYPES] {
        let new = renamed(line, &same);
        if let Some(there) = of_type(&new).and_then(|x| known.get(&x)) {
            same.insert(line[1], *there);
            continue;
        }
        if new[0] & 0xFFFF == op::VARIABLE {
            variables.push(new[2]);
        }
        all[TYPES].extend(new);
    }
    for part in [CAPABILITIES, EXTENSIONS] {
        all[part].extend(more[part].iter().filter(|x| !mine[part].contains(x)).copied().flatten());
    }
    for part in [IMPORTS, NAMES, DECORATIONS, FUNCTIONS] {
        more[part].iter().for_each(|x| all[part].extend(renamed(x, &same)));
    }
    // How the base wants its numbers to be rounded and kept.
    for mode in more[MODES].iter().filter(|x| x[2] != LOCAL_SIZE) {
        let mode = [&mode[..1], &entry[2..3], &mode[2..]].concat();
        if !mine[MODES].contains(&&mode[..]) {
            all[MODES].extend(mode);
        }
    }
    all[ENTRY][0] += (variables.len() as u32) << 16;
    all[ENTRY].extend(variables);
    let mut words = kernel[..HEADER].to_vec();
    words[BOUND] = far + base[BOUND];
    words.extend(all.concat());
    Some(words)
}
