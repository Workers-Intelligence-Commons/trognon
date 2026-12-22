//! A calculation on each number of some values, written as a formula with the four signs and a few
//! functions. Each number of the result depends only on the numbers at the same place.

use crate::numbers::*;
use vstd::prelude::*;

verus! {

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sign {
    Plus,
    Minus,
    Times,
    Over,
    Largest,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Function {
    Exp,
    Log,
    Sqrt,
    Tanh,
}

/// `C` is how the numbers written in the formula are kept.
pub enum Formula<C> {
    Number(C),
    /// One of the values, by its place in their list.
    Value(usize),
    Pair(Box<Formula<C>>, Sign, Box<Formula<C>>),
    Of(Function, Box<Formula<C>>),
}

pub open spec fn paired(a: real, sign: Sign, b: real, r: real) -> bool {
    match sign {
        Sign::Plus => r == a + b,
        Sign::Minus => r == a - b,
        Sign::Times => r == a * b,
        Sign::Over => b != 0real && r == a / b,
        Sign::Largest => r == if a > b { a } else { b },
    }
}

/// A logarithm and a root are the numbers that give `a` back, and only one number does.
pub open spec fn applied(function: Function, a: real, r: real) -> bool {
    match function {
        Function::Exp => r == exp(a),
        Function::Log => exp(r) == a,
        Function::Sqrt => is_root(r, a) || (a == 0real && r == 0real),
        Function::Tanh => is_tanh(r, a),
    }
}

/// Whether the formula gives `r` on these values.
pub open spec fn gives<C: Num>(formula: Formula<C>, values: Seq<real>, r: real) -> bool
    decreases formula,
{
    match formula {
        Formula::Number(n) => r == n.val(),
        Formula::Value(i) => i < values.len() && r == values[i as int],
        Formula::Pair(a, sign, b) => exists|x: real, y: real|
            #[trigger] paired(x, sign, y, r) && gives(*a, values, x) && gives(*b, values, y),
        Formula::Of(function, a) => exists|x: real| #[trigger] applied(function, x, r) && gives(*a, values, x),
    }
}

/// Nothing where the formula has no result, such as a division by zero, or names a value that
/// is not there.
pub fn formula_reference<C: Num>(formula: &Formula<C>, values: &Vec<C>) -> (r: Option<C>)
    ensures r matches Some(r) ==> gives(*formula, vals(values@), r.val()),
    decreases formula,
{
    match formula {
        Formula::Number(n) => {
            assert(gives(*formula, vals(values@), n.val()));
            Some(*n)
        }
        Formula::Value(i) => {
            if *i < values.len() {
                assert(gives(*formula, vals(values@), values[*i as int].val()));
                Some(values[*i])
            } else {
                None
            }
        }
        Formula::Pair(a, sign, b) => {
            let x = formula_reference(a, values)?;
            let y = formula_reference(b, values)?;
            let r = match sign {
                Sign::Plus => x.add(y),
                Sign::Minus => x.sub(y),
                Sign::Times => x.mul(y),
                Sign::Over => {
                    if !y.gt(C::zero()) && !C::zero().gt(y) {
                        return None;
                    }
                    x.div(y)
                }
                Sign::Largest => if x.gt(y) { x } else { y },
            };
            assert(gives(**a, vals(values@), x.val()) && gives(**b, vals(values@), y.val()));
            assert(paired(x.val(), *sign, y.val(), r.val()));
            assert(gives(*formula, vals(values@), r.val()));
            Some(r)
        }
        Formula::Of(function, a) => {
            let x = formula_reference(a, values)?;
            let r = match function {
                Function::Exp => x.exp(),
                Function::Tanh => x.tanh(),
                Function::Log => {
                    if !x.gt(C::zero()) {
                        return None;
                    }
                    x.log()
                }
                Function::Sqrt => {
                    if C::zero().gt(x) {
                        return None;
                    }
                    if x.gt(C::zero()) { x.sqrt() } else { C::zero() }
                }
            };
            assert(gives(**a, vals(values@), x.val()));
            assert(applied(*function, x.val(), r.val()));
            assert(gives(*formula, vals(values@), r.val()));
            Some(r)
        }
    }
}

} // verus!

// Nothing below is proved: it only copies and compares formulas.
impl<C> Formula<C> {
    /// The same formula, with its numbers kept in another way.
    pub fn with<D>(&self, number: &impl Fn(&C) -> D) -> Formula<D> {
        match self {
            Formula::Number(n) => Formula::Number(number(n)),
            Formula::Value(i) => Formula::Value(*i),
            Formula::Pair(a, sign, b) => {
                Formula::Pair(Box::new(a.with(number)), *sign, Box::new(b.with(number)))
            }
            Formula::Of(function, a) => Formula::Of(*function, Box::new(a.with(number))),
        }
    }
}

impl<C: Clone> Clone for Formula<C> {
    fn clone(&self) -> Formula<C> {
        self.with(&C::clone)
    }
}

impl<C: PartialEq> PartialEq for Formula<C> {
    fn eq(&self, other: &Formula<C>) -> bool {
        match (self, other) {
            (Formula::Number(a), Formula::Number(b)) => a == b,
            (Formula::Value(a), Formula::Value(b)) => a == b,
            (Formula::Pair(a, sign, b), Formula::Pair(c, other, d)) => {
                sign == other && a == c && b == d
            }
            (Formula::Of(function, a), Formula::Of(other, b)) => function == other && a == b,
            _ => false,
        }
    }
}

impl<C: std::fmt::Debug> std::fmt::Debug for Formula<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Formula::Number(n) => write!(f, "{n:?}"),
            Formula::Value(i) => write!(f, "value {i}"),
            Formula::Pair(a, sign, b) => write!(f, "{sign:?}({a:?}, {b:?})"),
            Formula::Of(function, a) => write!(f, "{function:?}({a:?})"),
        }
    }
}
