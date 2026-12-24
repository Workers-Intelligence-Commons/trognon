//! Builds a program with one call for each thing that it does, as the functions of the C interface
//! do (ADR 0049).
//!
//! The result of a formula is calculated only once something reads it, because what reads it says
//! how it is stored. Formulas that read one another become one, in 32 bits. When something else reads
//! the result, it is stored in 16 bits, and everything reads the stored numbers.

use crate::{
    build::{At, Builder, Fault, Taken, Target, formula_operation},
    formula::{DEEPEST, Formula, Function, Sign, Written},
    mistake::{MistakeKind, MistakeKind::*, Side},
    operation::{Operation, Role},
    program::{Applied, Id, Program, Rows, Value, View},
    schedule::Kind,
    text::Sizes,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The most values that a formula made from others reads, and the most numbers, values, signs and
/// functions that it holds. Past this, one of the others is stored first, in 32 bits.
const MOST_VALUES: usize = 12;
const MOST_PARTS: usize = 256;

/// What a variable of the software stands for.
#[derive(Debug, Clone)]
enum Meaning {
    /// A formula without any value, such as a number.
    Number(Written),
    Value(Id, View),
}

/// A variable of the software, by its number.
pub type Variable = usize;

#[derive(Default)]
pub struct Calls {
    build: Builder,
    variables: Vec<Meaning>,
    /// The results of formulas whose format nobody asked for.
    loose: BTreeSet<Id>,
    /// The values that something else than a formula reads.
    read: BTreeSet<Id>,
}

/// A whole program, and the value of each variable that stands for one from its start to its end,
/// when the program still has this value.
pub struct Ended {
    pub program: Program,
    pub values: Vec<Option<Id>>,
}

fn kind_of(fault: Fault) -> MistakeKind {
    fault.kind
}

/// A decimal number as formulas and operations write it.
fn written(number: f64) -> Result<String, MistakeKind> {
    // Rust never writes an exponent here.
    let text = number.to_string();
    let fits = number >= 0.0 && (number as f32).is_finite();
    fits.then_some(text.clone()).ok_or(WrongNumber(text))
}

/// How many numbers, values, signs and functions a formula holds, and how deep they go.
fn measure(formula: &Written) -> (usize, usize) {
    match formula {
        Formula::Number(_) | Formula::Value(_) => (1, 1),
        Formula::Of(_, a) => {
            let (parts, deep) = measure(a);
            (parts + 1, deep + 1)
        }
        Formula::Pair(a, _, b) => {
            let (a, b) = (measure(a), measure(b));
            (a.0 + b.0 + 1, a.1.max(b.1) + 1)
        }
    }
}

/// The formula where each value gives way to another formula.
fn replaced(formula: &Written, by: &dyn Fn(usize) -> Written) -> Written {
    let of = |f: &Written| Box::new(replaced(f, by));
    match formula {
        Formula::Number(number) => Formula::Number(number.clone()),
        Formula::Value(i) => by(*i),
        Formula::Of(function, a) => Formula::Of(*function, of(a)),
        Formula::Pair(a, sign, b) => Formula::Pair(of(a), *sign, of(b)),
    }
}

impl Calls {
    /// How many variables the calls made so far. Their numbers follow one another from 0.
    pub fn count(&self) -> usize {
        self.variables.len()
    }

    fn variable(&mut self, meaning: Meaning) -> Variable {
        self.variables.push(meaning);
        self.variables.len() - 1
    }

    /// The value behind a variable, for something else than a formula.
    fn value(&mut self, variable: Variable, name: &str) -> Result<(Id, View), MistakeKind> {
        match &self.variables[variable] {
            Meaning::Number(_) => Err(OnlyNumbers(name.to_string())),
            Meaning::Value(id, view) => {
                self.read.insert(*id);
                Ok((*id, *view))
            }
        }
    }

    /// Adds a value that comes from outside. `powers` multiply its numbers.
    pub fn give(
        &mut self,
        kind: Kind,
        [row, rows]: [u32; 2],
        below: Option<u32>,
        powers: Option<Variable>,
    ) -> Result<Variable, MistakeKind> {
        let sizes = [(Some(row), "row"), (Some(rows), "rows"), (below, "below")];
        if let Some((_, name)) = sizes.into_iter().find(|s| s.0 == Some(0)) {
            return Err(Zero(name.to_string()));
        }
        let scaled = match powers {
            None => None,
            Some(powers) => {
                if !matches!(kind, Kind::Quarter | Kind::Eighth) {
                    return Err(NotScaled(kind));
                }
                Builder::can_share(row)?;
                let (id, view) = self.value(powers, "powers")?;
                if !view.is_whole() {
                    return Err(NotWhole("powers".to_string()));
                }
                let powers = (id, "powers");
                self.build.can_scale(powers, "the new value", [row, rows])?;
                Some(self.build.program.values[id].name.clone())
            }
        };
        let value = Value {
            name: format!("value_{}", self.build.program.values.len()),
            kind,
            row,
            rows,
            below,
            scaled,
        };
        let id = self.build.give(value, "the new value")?;
        Ok(self.variable(Meaning::Value(id, View::default())))
    }

    pub fn want(&mut self, value: Variable) -> Result<(), MistakeKind> {
        let (id, view) = self.value(value, "value")?;
        if !view.is_whole() {
            return Err(OnlyPart("value".to_string()));
        }
        self.build.want(id);
        Ok(())
    }

    /// The numbers `from` to `to` of each row.
    pub fn part(&mut self, x: Variable, from: u32, to: u32) -> Result<Variable, MistakeKind> {
        let (id, mut view) = self.value(x, "x")?;
        if view.columns.is_some() {
            return Err(ChosenTwice("x".to_string()));
        }
        self.build.part((id, "x"), &mut view, from, to)?;
        self.seen(id, view)
    }

    /// The numbers at chosen places of each row.
    pub fn columns(&mut self, x: Variable, chosen: Variable) -> Result<Variable, MistakeKind> {
        self.choose(x, chosen, Side::Row, 1)
    }

    /// The rows at chosen places, where a place counts for `together` rows.
    pub fn rows(
        &mut self,
        x: Variable,
        chosen: Variable,
        together: u32,
    ) -> Result<Variable, MistakeKind> {
        if together == 0 {
            return Err(Zero("together".to_string()));
        }
        self.choose(x, chosen, Side::Rows, together)
    }

    /// Each row several times, one after the other.
    pub fn repeated(&mut self, x: Variable, times: u32) -> Result<Variable, MistakeKind> {
        if times == 0 {
            return Err(Zero("times".to_string()));
        }
        let (id, mut view) = self.value(x, "x")?;
        self.can_choose_rows(&view)?;
        view.rows = Some(Rows::Repeated(times));
        self.seen(id, view)
    }

    fn choose(
        &mut self,
        x: Variable,
        chosen: Variable,
        side: Side,
        of: u32,
    ) -> Result<Variable, MistakeKind> {
        let ((id, mut view), (by, places)) = (self.value(x, "x")?, self.value(chosen, "chosen")?);
        if !places.is_whole() {
            return Err(NotWhole("chosen".to_string()));
        }
        if side == Side::Rows {
            self.can_choose_rows(&view)?;
        } else if view.columns.is_some() {
            return Err(ChosenTwice("x".to_string()));
        }
        let (x, chosen) = ((id, "x"), (by, "chosen"));
        self.build
            .choose(x, &mut view, side, chosen, of, "this choice")?;
        self.seen(id, view)
    }

    /// Rows are chosen before the numbers in them. When each row has places of its own, the order
    /// matters.
    fn can_choose_rows(&self, view: &View) -> Result<(), MistakeKind> {
        let own = |id: Id| self.build.program.values[id].rows != 1;
        let columns = View {
            rows: None,
            ..*view
        };
        if view.rows.is_some() || columns.places().any(own) {
            return Err(ChosenTwice("x".to_string()));
        }
        Ok(())
    }

    fn seen(&mut self, id: Id, view: View) -> Result<Variable, MistakeKind> {
        self.build.can_see((id, "x"), &view, Some("chosen"))?;
        Ok(self.variable(Meaning::Value(id, view)))
    }

    /// Puts a result in a value that comes from outside, or in chosen rows of it.
    pub fn put(&mut self, memory: Variable, x: Variable) -> Result<(), MistakeKind> {
        let (id, target) = self.value(memory, "memory")?;
        if target.columns.is_some() || matches!(target.rows, Some(Rows::Repeated(_))) {
            return Err(NotRows("memory".to_string()));
        }
        let (from, view) = self.value(x, "x")?;
        let kind = self.build.program.values[from].kind;
        // A value cannot be read while it is written, so what is read goes elsewhere first.
        let reads = from == id || view.places().any(|p| p == id);
        let mut taken = Taken {
            id: from,
            view,
            name: "x".to_string(),
        };
        if reads {
            let copy = self.copy(taken, kind, Target::New(String::new()))?;
            taken = Taken {
                id: copy,
                view: View::default(),
                name: "x".to_string(),
            };
        }
        self.copy(taken, kind, Target::In(id, target, "memory".to_string()))?;
        self.build.want(id);
        Ok(())
    }

    /// Stores the numbers that are read somewhere else.
    fn copy(&mut self, taken: Taken, kind: Kind, to: Target) -> Result<Id, MistakeKind> {
        let same = Formula::Value(0);
        let taken = [taken];
        let operation = self.build.formula(same, &taken, kind, false);
        let operation = operation.map_err(kind_of)?;
        let made = self.build.apply(operation, Sizes::new(), &taken, &[to]);
        Ok(made.map_err(kind_of)?.0[0])
    }

    pub fn number(&mut self, number: f64) -> Result<Variable, MistakeKind> {
        let size = Formula::Number(written(number.abs())?);
        let formula = match number < 0.0 {
            false => size,
            true => Formula::Pair(
                Box::new(Formula::Number("0".to_string())),
                Sign::Minus,
                Box::new(size),
            ),
        };
        Ok(self.variable(Meaning::Number(formula)))
    }

    /// Calculates on each number of these values. `formula` says how.
    fn formula(
        &mut self,
        inputs: &[(Variable, &str)],
        formula: impl Fn(Vec<Written>) -> Written,
    ) -> Result<Variable, MistakeKind> {
        let (mut taken, mut parts): (Vec<Taken>, Vec<Written>) = (vec![], vec![]);
        for (variable, name) in inputs {
            parts.push(match &self.variables[*variable] {
                Meaning::Number(formula) => replaced(formula, &Formula::Value),
                Meaning::Value(id, view) => {
                    let same = |t: &Taken| (t.id, t.view) == (*id, *view);
                    let at = taken.iter().position(same).unwrap_or_else(|| {
                        taken.push(Taken {
                            id: *id,
                            view: *view,
                            name: name.to_string(),
                        });
                        taken.len() - 1
                    });
                    Formula::Value(at)
                }
            });
        }
        let formula = formula(parts);
        if taken.is_empty() {
            let (parts, deep) = measure(&formula);
            if parts > MOST_PARTS || deep > DEEPEST {
                return Err(TooDeep);
            }
            return Ok(self.variable(Meaning::Number(formula)));
        }
        let id = self.store(formula, &taken, Kind::Half, false)?;
        self.loose.insert(id);
        Ok(self.variable(Meaning::Value(id, View::default())))
    }

    fn store(
        &mut self,
        formula: Written,
        taken: &[Taken],
        kind: Kind,
        adds: bool,
    ) -> Result<Id, MistakeKind> {
        let operation = self.build.formula(formula, taken, kind, adds);
        let new = [Target::New(String::new())];
        let made = operation.and_then(|o| self.build.apply(o, Sizes::new(), taken, &new));
        Ok(made.map_err(kind_of)?.0[0])
    }

    pub fn pair(&mut self, a: Variable, sign: Sign, b: Variable) -> Result<Variable, MistakeKind> {
        self.formula(&[(a, "a"), (b, "b")], |mut parts| {
            let b = Box::new(parts.remove(1));
            Formula::Pair(Box::new(parts.remove(0)), sign, b)
        })
    }

    pub fn opposite(&mut self, x: Variable) -> Result<Variable, MistakeKind> {
        self.formula(&[(x, "x")], |mut parts| {
            let zero = Box::new(Formula::Number("0".to_string()));
            Formula::Pair(zero, Sign::Minus, Box::new(parts.remove(0)))
        })
    }

    pub fn of(&mut self, function: Function, x: Variable) -> Result<Variable, MistakeKind> {
        self.formula(&[(x, "x")], |mut parts| {
            Formula::Of(function, Box::new(parts.remove(0)))
        })
    }

    /// What a formula reads, when it has to be a value.
    fn taken(&self, x: Variable) -> Result<Taken, MistakeKind> {
        let name = "x".to_string();
        match &self.variables[x] {
            Meaning::Number(_) => Err(OnlyNumbers(name)),
            Meaning::Value(id, view) => Ok(Taken {
                id: *id,
                view: *view,
                name,
            }),
        }
    }

    /// The sum of each row.
    pub fn sum(&mut self, x: Variable) -> Result<Variable, MistakeKind> {
        let taken = self.taken(x)?;
        let sum = self.store(Formula::Value(0), &[taken], Kind::Single, true)?;
        let sum = self.variable(Meaning::Value(sum, View::default()));
        // What reads the sum says how it is stored, as for any formula.
        self.formula(&[(sum, "x")], |mut parts| parts.remove(0))
    }

    /// The same numbers in this format, whatever reads them.
    pub fn stored(&mut self, kind: Kind, x: Variable) -> Result<Variable, MistakeKind> {
        let taken = self.taken(x)?;
        let id = self.store(Formula::Value(0), &[taken], kind, false)?;
        Ok(self.variable(Meaning::Value(id, View::default())))
    }

    /// Applies an operation, and gives its results. The numbers left out are the usual ones.
    pub fn apply(
        &mut self,
        operation: &Arc<Operation>,
        values: &[Variable],
        numbers: &[f64],
    ) -> Result<Vec<Variable>, MistakeKind> {
        let takes = operation.ports.iter().filter(|p| p.role != Role::Gives);
        let takes: Vec<String> = takes.map(|p| p.name.clone()).collect();
        if takes.len() != values.len() {
            return Err(WrongCount {
                operation: operation.name.clone(),
                takes,
                found: values.len(),
            });
        }
        if numbers.len() > operation.numbers.len() {
            return Err(TooManyNumbers {
                operation: operation.name.clone(),
                numbers: operation.numbers.iter().map(|n| n.0.clone()).collect(),
                found: numbers.len(),
            });
        }
        let mut sizes = Sizes::new();
        for (i, (name, usual)) in operation.numbers.iter().enumerate() {
            let number = match numbers.get(i) {
                Some(number) => Some(written(*number)?),
                None => usual.clone(),
            };
            let number = number.ok_or_else(|| MissingNumber {
                operation: operation.name.clone(),
                name: name.clone(),
            })?;
            sizes.insert(name.clone(), number);
        }
        let mut taken = vec![];
        for (variable, name) in values.iter().zip(takes) {
            let (id, view) = self.value(*variable, &name)?;
            taken.push(Taken { id, view, name });
        }
        let sizes = self.build.fit(operation, &taken, &sizes);
        let sizes = sizes.map_err(kind_of)?;
        let count = operation.with(Role::Gives).count();
        let targets = vec![Target::New(String::new()); count];
        let made = self.build.apply(operation.clone(), sizes, &taken, &targets);
        let (results, changed) = made.map_err(kind_of)?;
        // What was changed is in memory whatever happens, so it is always a result.
        changed.into_iter().for_each(|id| self.build.want(id));
        let whole = |id| Meaning::Value(id, View::default());
        Ok(results
            .into_iter()
            .map(|id| self.variable(whole(id)))
            .collect())
    }

    /// The program, with its formulas joined and what nobody needs left out.
    pub fn end(self) -> Result<Ended, MistakeKind> {
        let mut program = self.build.end()?;
        let loose: BTreeSet<Id> = self.loose.difference(&self.read).copied().collect();
        join_formulas(&mut program, &loose);
        remove_unused(&mut program);
        put_directly(&mut program);
        let new = store_in_single(program, &loose)?;
        let values = self.variables.iter().map(|meaning| match meaning {
            Meaning::Value(id, view) if view.is_whole() => new.1.get(id).copied(),
            _ => None,
        });
        Ok(Ended {
            values: values.collect(),
            program: new.0,
        })
    }
}

/// Whether an operation between these two changes one of these values.
fn changes(program: &Program, between: std::ops::Range<usize>, values: &[Id]) -> bool {
    let mut between = program.operations[between].iter();
    between.any(|o| o.writes().iter().any(|w| values.contains(w)))
}

/// Puts each formula in those that read its result, when only formulas read it. The numbers that it
/// reads must still be there.
fn join_formulas(program: &mut Program, loose: &BTreeSet<Id>) {
    let mut makers: BTreeMap<Id, usize> = BTreeMap::new();
    for at in 0..program.operations.len() {
        if program.operations[at].operation.formula.is_some() {
            let mut next = 0;
            while next + 1 < program.operations[at].values.len() {
                let value = program.operations[at].values[next];
                let maker = makers.get(&value).filter(|_| loose.contains(&value));
                let joined = maker.and_then(|maker| {
                    let reads = program.operations[*maker].reads();
                    (!changes(program, maker + 1..at, &reads))
                        .then(|| joined(program, *maker, at, next))
                        .flatten()
                });
                match joined {
                    // Another value now has this place.
                    Some(joined) => program.operations[at] = joined,
                    None => next += 1,
                }
            }
        }
        for value in program.operations[at].writes() {
            makers.insert(value, at);
        }
    }
}

/// The formula `to`, where the formula `from` stands in place of the value `at` that it reads.
fn joined(program: &Program, from: usize, to: usize, at: usize) -> Option<Applied> {
    let (from, to) = (&program.operations[from], &program.operations[to]);
    let (inside, outside) = (
        from.operation.formula.as_ref()?,
        to.operation.formula.as_ref()?,
    );
    let mut reads: Vec<(Id, View)> = vec![];
    let mut place = |id: Id, view: View| {
        let known = reads.iter().position(|r| *r == (id, view));
        known.unwrap_or_else(|| {
            reads.push((id, view));
            reads.len() - 1
        })
    };
    let count = to.values.len() - 1;
    let others: Vec<usize> = (0..count)
        .map(|i| match i == at {
            true => 0,
            false => place(to.values[i], to.views[i]),
        })
        .collect();
    let own: Vec<usize> = (0..from.values.len() - 1)
        .map(|i| place(from.values[i], from.views[i]))
        .collect();
    let formula = replaced(&outside.formula, &|i| match i == at {
        true => replaced(&inside.formula, &|i| Formula::Value(own[i])),
        false => Formula::Value(others[i]),
    });
    let (parts, deep) = measure(&formula);
    if parts > MOST_PARTS || deep > DEEPEST || reads.len() > MOST_VALUES {
        return None;
    }
    let result = (to.values[count], to.views[count]);
    let port = to.operation.ports.last()?;
    let size = |e: &crate::text::Expression| e.size(&to.sizes);
    let result_size = [size(&port.row)?, size(&port.rows)?];
    let takes = reads.iter().map(|(id, view)| {
        let value = &program.values[*id];
        let [row, rows] = program.viewed(*id, view);
        Some((value.kind, [row?, rows?], value.below))
    });
    let takes = takes.collect::<Option<Vec<_>>>()?;
    let made = (port.kind, result_size);
    let operation = formula_operation(formula, outside.added, &takes, made);
    let (values, views) = reads.into_iter().chain([result]).unzip();
    Some(Applied {
        operation: Arc::new(operation),
        values,
        views,
        sizes: Sizes::new(),
    })
}

/// Removes the operations whose results nobody reads or wants.
fn remove_unused(program: &mut Program) {
    let mut needed: BTreeSet<Id> = program.results.iter().copied().collect();
    let mut kept = vec![];
    for operation in std::mem::take(&mut program.operations).into_iter().rev() {
        if operation.writes().iter().any(|w| needed.contains(w)) {
            needed.extend(operation.reads());
            kept.push(operation);
        }
    }
    kept.reverse();
    program.operations = kept;
}

/// When a result is only copied in a value that comes from outside, the operation that makes it puts
/// it there itself.
fn put_directly(program: &mut Program) {
    let mut at = 0;
    while at < program.operations.len() {
        match directly(program, at) {
            Some((maker, port)) => {
                let copy = program.operations.remove(at);
                let maker = &mut program.operations[maker];
                maker.values[port] = copy.values[1];
                maker.views[port] = copy.views[1];
            }
            None => at += 1,
        }
    }
}

/// The operation that can do the work of this copy, and which of its values it is.
fn directly(program: &Program, at: usize) -> Option<(usize, usize)> {
    let copy = &program.operations[at];
    let own = copy.operation.formula.as_ref()?;
    let same = matches!(own.formula, Formula::Value(0)) && own.added.is_none();
    let (&[value, memory], [view, target]) = (&copy.values[..], &copy.views[..]) else {
        return None;
    };
    let outside = |id: &Id| program.given.contains(id);
    let uses = program.operations.iter();
    let uses = uses.filter(|o| o.touches().contains(&value)).count();
    if !same
        || !view.is_whole()
        || !outside(&memory)
        || outside(&value)
        || program.results.contains(&value)
        || uses != 2
        || program.values[value].kind != program.values[memory].kind
    {
        return None;
    }
    let maker = (0..at).find(|o| program.operations[*o].writes().contains(&value))?;
    let port = program.operations[maker]
        .values
        .iter()
        .position(|v| *v == value)?;
    let made = &program.operations[maker];
    // Nothing between them can see the memory, or make the places where the rows go.
    let mut between = program.operations[maker + 1..at].iter();
    let places: Vec<Id> = target.places().collect();
    let is_free = !between.any(|o| o.touches().contains(&memory))
        && !changes(program, maker..at, &places)
        && !made.writes().contains(&memory);
    // A formula reads each number before it writes it.
    let in_place = made.operation.formula.is_some() && target.is_whole() && made.is_whole(memory);
    let reads = made.reads().contains(&memory);
    (is_free && (!reads || in_place)).then_some((maker, port))
}

/// Stores in 32 bits the results that only formulas read. Then leaves out the values that nothing
/// uses, and says the new number of each one that stays.
fn store_in_single(
    mut program: Program,
    loose: &BTreeSet<Id>,
) -> Result<(Program, BTreeMap<Id, Id>), MistakeKind> {
    for id in loose {
        program.values[*id].kind = Kind::Single;
    }
    let mut used: BTreeSet<Id> = program
        .given
        .iter()
        .chain(&program.results)
        .copied()
        .collect();
    used.extend(program.operations.iter().flat_map(Applied::touches));
    for id in &used {
        Builder::can_store(&program.values[*id], "the result of a formula")?;
    }
    let new: BTreeMap<Id, Id> = used
        .iter()
        .enumerate()
        .map(|(new, old)| (*old, new))
        .collect();
    for applied in &mut program.operations {
        if applied.operation.formula.is_some() {
            let operation = Arc::make_mut(&mut applied.operation);
            for (port, value) in operation.ports.iter_mut().zip(&applied.values) {
                let kind = program.values[*value].kind;
                port.kind = if port.role == Role::Gives {
                    kind
                } else {
                    kind.read_as()
                };
            }
        }
        applied.values.iter_mut().for_each(|v| *v = new[v]);
        applied
            .views
            .iter_mut()
            .for_each(|v| *v = v.renumbered(&|id| new[&id]));
    }
    let renumbered = |ids: &[Id]| ids.iter().map(|id| new[id]).collect();
    let program = Program {
        given: renumbered(&program.given),
        results: renumbered(&program.results),
        values: used.iter().map(|id| program.values[*id].clone()).collect(),
        operations: program.operations,
    };
    Ok((program, new))
}
