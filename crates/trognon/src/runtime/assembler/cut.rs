//! Lets a thread stop after some steps and go on in a later launch, so that a long calculation can be cut (ADR 0064).
//!
//! A step is one turn of a loop. When a thread stops, it writes in which loop, and what it holds. In the next launch, it
//! goes back to that turn: lines before it are passed, and loops around it begin at the turn where they were.

use crate::runtime::assembler::{Code, Given, Line, Type, Var};
use std::collections::{BTreeMap, BTreeSet};

/// A code whose threads can stop.
#[derive(Debug, Clone)]
pub struct Cut {
    pub code: Code,
    /// What each thread holds between two launches. Each one has a table with a number for each thread, and the first
    /// table says in which loop the thread stopped, or 0 when it is done.
    pub held: Vec<Type>,
    /// The loops of a thread. None when a number that only the calculation knows says how far one of them goes.
    pub loops: Option<Vec<Loops>>,
}

/// Loops whose numbers of turns are known before the threads start.
#[derive(Debug, Clone)]
pub enum Loops {
    Repeat { count: Count, body: Vec<Loops> },
    Either(Vec<Loops>, Vec<Loops>),
}
/// A number of turns, or more than it.
#[derive(Debug, Clone, Copy)]
pub enum Count {
    Is(u64),
    /// This size of the launch.
    Size(usize),
}

/// The most steps that a thread can do for these sizes. One that can do more than this in a launch is done at its end.
pub fn most_steps(all: &[Loops], sizes: &[u64]) -> u64 {
    all.iter().fold(0, |sum, x| {
        sum.saturating_add(match x {
            Loops::Repeat { count, body } => {
                let count = match count {
                    Count::Is(x) => *x,
                    Count::Size(k) => sizes[*k],
                };
                count.saturating_mul(most_steps(body, sizes).saturating_add(1))
            }
            Loops::Either(yes, no) => most_steps(yes, sizes).max(most_steps(no, sizes)),
        })
    })
}

/// `known` has the numbers that never change once they are there, and `set` those that can.
fn loops(lines: &[Line], known: &mut BTreeMap<Var, Count>, set: &BTreeSet<Var>) -> Option<Vec<Loops>> {
    let mut all = vec![];
    for line in lines {
        match line {
            Line::Call { piece, given, to: Some(to) } if piece == "size" && !set.contains(to) => {
                if let [Given::Natural(k)] = given[..] {
                    known.insert(*to, Count::Size(k as usize));
                }
            }
            Line::Repeat { index, count, body } => {
                let count = match count {
                    Given::Natural(x) => Count::Is(*x),
                    Given::Var(x) => *known.get(x)?,
                    _ => return None,
                };
                // A turn is never more than how many there are.
                let outside = if set.contains(index) { None } else { known.insert(*index, count) };
                let body = loops(body, known, set)?;
                known.remove(index);
                known.extend(outside.map(|x| (*index, x)));
                all.push(Loops::Repeat { count, body });
            }
            Line::If { yes, no, .. } => {
                let (yes, no) = (loops(yes, &mut known.clone(), set)?, loops(no, &mut known.clone(), set)?);
                if !yes.is_empty() || !no.is_empty() {
                    all.push(Loops::Either(yes, no));
                }
            }
            Line::Call { .. } | Line::Set { .. } => {}
        }
    }
    Some(all)
}
fn sets(lines: &[Line], all: &mut BTreeSet<Var>) {
    for line in lines {
        match line {
            Line::Set { to, .. } => {
                all.insert(*to);
            }
            Line::Repeat { body, .. } => sets(body, all),
            Line::If { yes, no, .. } => [yes, no].into_iter().for_each(|x| sets(x, all)),
            Line::Call { .. } => {}
        }
    }
}

/// The same calculation, or none when the code has no loop. The tables of what is held come after `tables` tables. After
/// `sizes` sizes come the most steps that a thread does in this launch, and the first thread that did not start yet.
pub fn cut(code: &Code, tables: usize, sizes: usize) -> Option<Cut> {
    // Threads that have nothing to calculate do not enter here.
    let [first @ .., Line::If { condition, yes, .. }] = &code.lines[..] else { return None };
    if !yes.iter().any(has_loop) {
        return None;
    }
    let thread = first.iter().find_map(|x| match x {
        Line::Call { piece, to: Some(to), .. } if piece == "thread" => Some(*to),
        _ => None,
    })?;
    // These are the same in each launch.
    let is_same = |x: &Line| matches!(x, Line::Call { piece, .. } if piece == "table" || piece == "size");
    let (head, body): (Vec<Line>, Vec<Line>) = yes.iter().cloned().partition(is_same);

    let mut new = Code { types: code.types.clone(), ..Code::default() };
    let [go, resume, left, stopped] = [(); 4].map(|_| new.var(Type::Natural));
    let mut cutter = Cutter { code: new, go, resume, left, stopped, count: 0, read: BTreeSet::new(), turns: vec![], indices: BTreeSet::new() };
    let body = cutter.block(&body);
    let Cutter { code: mut new, read, turns, indices, .. } = cutter;
    let mut is_the_same = BTreeSet::from([thread]);
    is_the_same.extend(first.iter().chain(&head).filter_map(|x| if let Line::Call { to, .. } = x { *to } else { None }));
    let all: Vec<Var> = read.into_iter().filter(|x| !is_the_same.contains(x) && !indices.contains(x)).chain(turns).collect();

    let mut lines = head;
    let (most, old) = (size(&mut new, &mut lines, sizes), size(&mut new, &mut lines, sizes + 1));
    let place = table(&mut new, &mut lines, tables);
    set(&mut lines, left, most);
    for x in [resume, stopped] {
        set(&mut lines, x, Given::Natural(0));
    }
    let is_old = call(&mut new, &mut lines, "less_natural", &[thread.into(), old]);
    let (mut back, mut start) = (vec![], vec![]);
    let found = call(&mut new, &mut back, "read_held", &[place, thread.into()]);
    set(&mut back, resume, found);
    set(&mut back, go, Given::Natural(0));
    set(&mut start, go, Given::Natural(1));
    let (mut taken, mut kept) = (vec![], vec![]);
    for (k, &x) in all.iter().enumerate() {
        let of = new.types[x.0 as usize];
        let (read, write) = match of {
            Type::Real => ("read_real_32", "write_real_32"),
            Type::Natural => ("read_held", "write_held"),
            Type::Wide => ("read_wide", "write_wide"),
            Type::Address => unreachable!("the places of the tables are the same in each launch"),
        };
        let from = table(&mut new, &mut taken, tables + 1 + k);
        let found = call(&mut new, &mut taken, read, &[from, thread.into()]);
        set(&mut taken, x, found);
        let to = table(&mut new, &mut kept, tables + 1 + k);
        kept.push(does(write, &[to, thread.into(), x.into()]));
    }
    // A thread that is done holds nothing.
    back.push(when(found, taken));
    lines.push(Line::If { condition: is_old, yes: back, no: start });
    lines.extend(body);
    lines.push(does("write_held", &[place, thread.into(), stopped.into()]));
    kept.push(does("unfinished", &[]));
    lines.push(when(stopped.into(), kept));

    new.lines = first.to_vec();
    new.lines.push(when(*condition, lines));
    let held = std::iter::once(Type::Natural).chain(all.iter().map(|x| new.types[x.0 as usize])).collect();
    let mut set = BTreeSet::new();
    sets(&code.lines, &mut set);
    Some(Cut { code: new, held, loops: loops(&code.lines, &mut BTreeMap::new(), &set) })
}

fn has_loop(line: &Line) -> bool {
    match line {
        Line::Repeat { .. } => true,
        Line::If { yes, no, .. } => yes.iter().chain(no).any(has_loop),
        _ => false,
    }
}

fn does(piece: &str, given: &[Given]) -> Line {
    Line::Call { piece: piece.into(), given: given.to_vec(), to: None }
}
fn call(code: &mut Code, lines: &mut Vec<Line>, piece: &str, given: &[Given]) -> Given {
    let of = crate::runtime::assembler::base::piece(piece).and_then(|x| x.gives).expect("the base has it, and it gives something");
    let to = code.var(of);
    lines.push(Line::Call { piece: piece.into(), given: given.to_vec(), to: Some(to) });
    to.into()
}
fn size(code: &mut Code, lines: &mut Vec<Line>, k: usize) -> Given {
    call(code, lines, "size", &[Given::Natural(k as u64)])
}
fn table(code: &mut Code, lines: &mut Vec<Line>, k: usize) -> Given {
    call(code, lines, "table", &[Given::Natural(k as u64)])
}
fn set(lines: &mut Vec<Line>, to: Var, from: Given) {
    lines.push(Line::Set { to, from });
}
fn when(condition: Given, yes: Vec<Line>) -> Line {
    Line::If { condition, yes, no: vec![] }
}

/// What these lines read and that they did not calculate before. `known` grows with what they calculate for sure.
fn read_first(lines: &[Line], known: &mut BTreeSet<Var>, read: &mut BTreeSet<Var>) {
    let look = |x: &Given, known: &BTreeSet<Var>, read: &mut BTreeSet<Var>| {
        if let Given::Var(x) = x
            && !known.contains(x)
        {
            read.insert(*x);
        }
    };
    for line in lines {
        match line {
            Line::Call { given, to, .. } => {
                given.iter().for_each(|x| look(x, known, read));
                known.extend(to);
            }
            Line::Set { to, from } => {
                look(from, known, read);
                known.insert(*to);
            }
            Line::Repeat { index, count, body } => {
                look(count, known, read);
                let mut inside = known.clone();
                inside.insert(*index);
                read_first(body, &mut inside, read);
            }
            Line::If { condition, yes, no } => {
                look(condition, known, read);
                let (mut a, mut b) = (known.clone(), known.clone());
                read_first(yes, &mut a, read);
                read_first(no, &mut b, read);
                known.extend(a.intersection(&b));
            }
        }
    }
}

struct Cutter {
    code: Code,
    /// Whether the thread calculates. It does not once it stopped, and before it is back where it stopped.
    go: Var,
    /// The loop to go back to, or 0.
    resume: Var,
    /// How many steps are left in this launch.
    left: Var,
    /// The loop where the thread stopped, or 0.
    stopped: Var,
    /// How many loops were met. They count from 1, and a loop comes before those inside of it.
    count: u64,
    read: BTreeSet<Var>,
    /// The turn of each loop.
    turns: Vec<Var>,
    indices: BTreeSet<Var>,
}

impl Cutter {
    fn reads(&mut self, x: Given) {
        if let Given::Var(x) = x {
            self.read.insert(x);
        }
    }

    fn block(&mut self, lines: &[Line]) -> Vec<Line> {
        let mut all = vec![];
        for lines in lines.chunk_by(|a, b| !has_loop(a) && !has_loop(b)) {
            match &lines[0] {
                Line::Repeat { index, count, body } => self.turn(*index, *count, body, &mut all),
                Line::If { condition, yes, no } if has_loop(&lines[0]) => {
                    self.reads(*condition);
                    let first = self.count + 1;
                    let (yes, no) = (self.block(yes), self.block(no));
                    let enters = self.enters(first, &mut all);
                    all.push(when(enters, vec![Line::If { condition: *condition, yes, no }]));
                }
                _ => {
                    read_first(lines, &mut BTreeSet::new(), &mut self.read);
                    all.push(when(self.go.into(), lines.to_vec()));
                }
            }
        }
        all
    }

    /// Whether the thread calculates, or stopped in a loop from `first` to the last one met.
    fn enters(&mut self, first: u64, lines: &mut Vec<Line>) -> Given {
        let resume = self.resume.into();
        let is_after = call(&mut self.code, lines, "less_natural", &[Given::Natural(first - 1), resume]);
        let is_before = call(&mut self.code, lines, "less_natural", &[resume, Given::Natural(self.count + 1)]);
        let is_inside = call(&mut self.code, lines, "multiply_natural", &[is_after, is_before]);
        call(&mut self.code, lines, "add_natural", &[self.go.into(), is_inside])
    }

    fn turn(&mut self, index: Var, count: Given, body: &[Line], lines: &mut Vec<Line>) {
        self.count += 1;
        let me = self.count;
        self.reads(count);
        self.indices.insert(index);
        let [turn, start, k] = [(); 3].map(|_| self.code.var(Type::Natural));
        self.turns.push(turn);
        let is_last = !body.iter().any(has_loop);
        let body = if is_last {
            read_first(body, &mut BTreeSet::from([index]), &mut self.read);
            body.to_vec()
        } else {
            self.block(body)
        };
        let enters = self.enters(me, lines);

        // Where the loop begins. The turn after which the thread stopped is done.
        let mut inside = vec![];
        set(&mut inside, start, Given::Natural(0));
        let (mut back, mut here) = (vec![], vec![]);
        set(&mut back, start, turn.into());
        let is_here = call(&mut self.code, &mut back, "equal_natural", &[self.resume.into(), Given::Natural(me)]);
        let after = call(&mut self.code, &mut here, "add_natural", &[turn.into(), Given::Natural(1)]);
        set(&mut here, start, after);
        set(&mut here, self.resume, Given::Natural(0));
        set(&mut here, self.go, Given::Natural(1));
        back.push(when(is_here, here));
        inside.push(when(self.resume.into(), back));
        let turns = call(&mut self.code, &mut inside, "subtract_natural", &[count, start.into()]);

        let mut each = vec![];
        let now = call(&mut self.code, &mut each, "add_natural", &[k.into(), start.into()]);
        set(&mut each, turn, now);
        set(&mut each, index, now);
        each.extend(body);
        let (mut step, mut stop, mut end) = (vec![], vec![], vec![]);
        let left = call(&mut self.code, &mut step, "subtract_natural", &[self.left.into(), Given::Natural(1)]);
        set(&mut step, self.left, left);
        let is_enough = call(&mut self.code, &mut step, "equal_natural", &[left, Given::Natural(0)]);
        set(&mut stop, self.go, Given::Natural(0));
        set(&mut stop, self.stopped, Given::Natural(me));
        // After its last turn, a loop ends.
        let last = call(&mut self.code, &mut end, "subtract_natural", &[turns, Given::Natural(1)]);
        set(&mut end, k, last);
        if is_last {
            stop.extend(end);
            step.push(when(is_enough, stop));
            each.extend(step);
        } else {
            step.push(when(is_enough, stop));
            each.push(when(self.go.into(), step));
            each.push(Line::If { condition: self.go.into(), yes: vec![], no: end });
        }
        inside.push(Line::Repeat { index: k, count: turns, body: each });
        lines.push(when(enters, inside));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A thread on the processor, for codes that only add whole numbers.
    struct Thread<'a> {
        held: HashMap<Var, u64>,
        sizes: &'a [u64],
        tables: &'a mut HashMap<u64, u64>,
        is_finished: bool,
        /// Turns of the loops.
        turns: u64,
    }
    impl Thread<'_> {
        fn value(&self, x: Given) -> u64 {
            match x {
                Given::Var(x) => self.held.get(&x).copied().unwrap_or(0xDEAD),
                Given::Natural(x) => x,
                _ => unreachable!("only whole numbers"),
            }
        }
        fn run(&mut self, lines: &[Line]) {
            for line in lines {
                match line {
                    Line::Call { piece, given, to } => {
                        let given: Vec<u64> = given.iter().map(|&x| self.value(x)).collect();
                        let x = match piece.as_str() {
                            "thread" => 0,
                            "count" => 1,
                            "table" => given[0],
                            "size" => self.sizes[given[0] as usize],
                            "add_natural" => given[0].wrapping_add(given[1]),
                            "subtract_natural" => given[0].wrapping_sub(given[1]),
                            "multiply_natural" => given[0].wrapping_mul(given[1]),
                            "remainder_natural" => given[0] % given[1],
                            "less_natural" => (given[0] < given[1]) as u64,
                            "equal_natural" => (given[0] == given[1]) as u64,
                            "read_held" => self.tables[&given[0]],
                            "write_held" => *self.tables.entry(given[0]).insert_entry(given[2]).get(),
                            "unfinished" => {
                                self.is_finished = false;
                                0
                            }
                            _ => unreachable!("{piece}"),
                        };
                        if let Some(to) = to {
                            self.held.insert(*to, x);
                        }
                    }
                    Line::Set { to, from } => {
                        let x = self.value(*from);
                        self.held.insert(*to, x);
                    }
                    Line::Repeat { index, count, body } => {
                        let count = self.value(*count);
                        self.held.insert(*index, 0);
                        while self.held[index] < count {
                            self.turns += 1;
                            self.run(body);
                            *self.held.get_mut(index).expect("it was just set") += 1;
                        }
                    }
                    Line::If { condition, yes, no } => {
                        let is = self.value(*condition) != 0;
                        self.run(if is { yes } else { no });
                    }
                }
            }
        }
    }

    /// Loops one inside of another, one after another, inside of a choice, and with a number of turns that depends on the
    /// turn around: whatever the number of steps in a launch, the result is that of the whole code.
    #[test]
    fn a_thread_that_stops_gives_the_same_result() {
        let mut code = Code::default();
        let mut first = vec![];
        let thread = call(&mut code, &mut first, "thread", &[]);
        let count = call(&mut code, &mut first, "count", &[]);
        let is_inside = call(&mut code, &mut first, "less_natural", &[thread, count]);
        let mut lines = vec![];
        let to = table(&mut code, &mut lines, 0);
        let [sum, i, j, k, l] = [(); 5].map(|_| code.var(Type::Natural));
        set(&mut lines, sum, Given::Natural(7));
        // sum = sum × 3 + x, so the order of the turns matters.
        let mix = |code: &mut Code, lines: &mut Vec<Line>, x: Given| {
            let more = call(code, lines, "multiply_natural", &[sum.into(), Given::Natural(3)]);
            let more = call(code, lines, "add_natural", &[more, x]);
            set(lines, sum, more);
        };
        let (mut outer, mut inner, mut choice, mut other, mut last) = (vec![], vec![], vec![], vec![], vec![]);
        let before = call(&mut code, &mut outer, "add_natural", &[i.into(), Given::Natural(10)]);
        let x = call(&mut code, &mut inner, "multiply_natural", &[before, j.into()]);
        mix(&mut code, &mut inner, x);
        outer.push(Line::Repeat { index: j, count: i.into(), body: inner });
        mix(&mut code, &mut choice, k.into());
        mix(&mut code, &mut other, before);
        let is_odd = call(&mut code, &mut outer, "remainder_natural", &[i.into(), Given::Natural(2)]);
        outer.push(Line::If { condition: is_odd, yes: vec![Line::Repeat { index: k, count: Given::Natural(4), body: choice }], no: other });
        mix(&mut code, &mut outer, before);
        lines.push(Line::Repeat { index: i, count: Given::Natural(6), body: outer });
        mix(&mut code, &mut last, l.into());
        lines.push(Line::Repeat { index: l, count: Given::Natural(5), body: last });
        lines.push(Line::Repeat { index: l, count: Given::Natural(0), body: vec![] });
        lines.push(does("write_held", &[to, thread, sum.into()]));
        code.lines = first;
        code.lines.push(when(is_inside, lines));

        let run = |code: &Code, sizes: &[u64], tables: &mut HashMap<u64, u64>| {
            let mut thread = Thread { held: HashMap::new(), sizes, tables, is_finished: true, turns: 0 };
            thread.run(&code.lines);
            (thread.is_finished, thread.turns)
        };
        let mut whole = HashMap::new();
        let (_, turns) = run(&code, &[], &mut whole);
        let cut = cut(&code, 1, 0).expect("it has loops");
        // Threads that are said to end at once do.
        let enough = most_steps(cut.loops.as_ref().expect("numbers say how far each loop goes"), &[]);
        assert!(enough >= turns);
        assert!(run(&cut.code, &[enough + 1, 0], &mut HashMap::new()).0);
        for most in 1..=turns + 1 {
            let (mut tables, mut old) = (HashMap::new(), 0);
            for launches in 1.. {
                let (is_finished, _) = run(&cut.code, &[most, old], &mut tables);
                old = 1;
                if is_finished {
                    break;
                }
                assert!(launches <= turns, "it never ends with {most} steps");
            }
            assert_eq!(tables[&0], whole[&0], "with {most} steps in each launch");
        }
    }
}
