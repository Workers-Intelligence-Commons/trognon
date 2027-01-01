//! Calculates a size from other sizes, with the operations of the base and without rounding.

use crate::kernel_selection::trees::{Node, Refused, Tree, one, two};
use std::collections::BTreeMap;
use trognon_user_program::{One, Two};

/// The value of each setting and each size, by its name. A size that is calculated has its own writing for name.
pub type Values = BTreeMap<String, u64>;

/// Why an expression has no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoValue {
    /// The value of a name is missing.
    NotKnown,
    /// It divides by 0, or goes further than 127 bits.
    Never,
}

/// A whole number over another one, which is over 0.
type Exact = (i128, i128);

fn reduced(a: i128, b: i128) -> Option<Exact> {
    let (mut x, mut y) = (a.checked_abs()?, b.checked_abs()?);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    let by = if b < 0 { -x } else { x };
    (b != 0).then(|| (a / by, b / by))
}

fn exact(tree: &Tree, values: &Values) -> Result<Exact, NoValue> {
    let truth = |x: bool| Ok((x as i128, 1));
    match &tree.node {
        Node::Number(x) => Ok((*x as i128, 1)),
        Node::Name(x) => values.get(x).map(|x| (*x as i128, 1)).ok_or(NoValue::NotKnown),
        Node::List(_) => {
            let Some((sign, given)) = tree.call() else { return Err(NoValue::Never) };
            if let ("if", [condition, yes, no]) = (sign, given) {
                return exact(if exact(condition, values)?.0 != 0 { yes } else { no }, values);
            }
            let all = given.iter().map(|x| exact(x, values)).collect::<Result<Vec<Exact>, NoValue>>()?;
            if let (Some(One::Floor), &[(a, b)]) = (one(sign), &all[..]) {
                return Ok((a.div_euclid(b), 1));
            }
            let (Some(what), &[(a, b), (c, d)]) = (two(sign), &all[..]) else { return Err(NoValue::Never) };
            let cross = || Some((a.checked_mul(d)?, c.checked_mul(b)?));
            let over = || b.checked_mul(d);
            let found = match what {
                Two::Add => cross().and_then(|(x, y)| reduced(x.checked_add(y)?, over()?)),
                Two::Subtract => cross().and_then(|(x, y)| reduced(x.checked_sub(y)?, over()?)),
                Two::Multiply => a.checked_mul(c).and_then(|x| reduced(x, over()?)),
                Two::Divide => cross().and_then(|(x, _)| reduced(x, b.checked_mul(c)?)),
                Two::Less => return cross().map_or(Err(NoValue::Never), |(x, y)| truth(x < y)),
                Two::Equal => return truth((a, b) == (c, d)),
            };
            found.ok_or(NoValue::Never)
        }
    }
}

/// The value of this size. It never has one when it is not a whole number from 0.
pub fn size(tree: &Tree, values: &Values) -> Result<u64, NoValue> {
    let (a, b) = exact(tree, values)?;
    if b == 1 { a.try_into().map_err(|_| NoValue::Never) } else { Err(NoValue::Never) }
}
/// Whether this condition holds.
pub fn holds(tree: &Tree, values: &Values) -> Result<bool, NoValue> {
    Ok(exact(tree, values)?.0 != 0)
}

/// Refuses what is not calculated from these names alone without rounding.
pub fn check(tree: &Tree, is_known: &dyn Fn(&str) -> bool) -> Result<(), Refused> {
    match &tree.node {
        Node::Number(x) if x.fract() != 0.0 || x.abs() > u32::MAX as f64 => tree.refuse("a size is calculated from whole numbers of 32 bits"),
        Node::Number(_) => Ok(()),
        Node::Name(x) if !is_known(x) => tree.refuse(format!("{x} is not a size or a setting")),
        Node::Name(_) => Ok(()),
        Node::List(_) => {
            let Some((sign, given)) = tree.call() else { return tree.refuse("an operation comes first in parentheses") };
            let needed = match sign {
                "if" => 3,
                "floor" => 1,
                _ if two(sign).is_some() => 2,
                _ => return tree.refuse(format!("{sign} does not calculate a size")),
            };
            if given.len() != needed {
                return tree.refuse(format!("{sign} takes {needed} numbers"));
            }
            given.iter().try_for_each(|x| check(x, is_known))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_never_rounded() {
        let values: Values = [("a", u32::MAX as u64), ("b", 3), ("zero", 0)].map(|(name, x)| (name.to_owned(), x)).into();
        let of = |text: &str| size(&Tree::read(text).unwrap(), &values);
        assert_eq!(of("(* (* a a) (/ b 3))"), Ok((u32::MAX as u64).pow(2)));
        assert_eq!(of("(* (/ 1 b) 3)"), Ok(1));
        assert_eq!(of("(floor (/ (- zero 1) b))"), Err(NoValue::Never), "it is under 0");
        assert_eq!(of("(+ (floor (/ (- zero 1) b)) 1)"), Ok(0));
        assert_eq!(of("(= (/ 2 6) (/ 1 b))"), Ok(1));
        assert_eq!(of("(/ 1 b)"), Err(NoValue::Never), "it is not whole");
        assert_eq!(of("(/ b zero)"), Err(NoValue::Never));
        assert_eq!(of("(if zero (/ 1 zero) 7)"), Ok(7), "the side that is not chosen is not calculated");
        assert_eq!(of("(+ other 1)"), Err(NoValue::NotKnown));
        assert_eq!(of("(* (* (* a a) (* a a)) (* a a))"), Err(NoValue::Never), "it is too large");
    }
}
