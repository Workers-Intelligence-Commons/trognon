//! How many steps a code can have before the driver of this machine prepares two halves of it faster (ADR 0064).

use super::{Planner, Stop};
use crate::kernel_selection::basic_operations::{Code, Given as Value, Line, Type};
use crate::kernel_selection::basic_operations::base::PIECES;
use crate::kernel_selection::basic_operations::long::cuts;

/// A code of this many additions, one after the other. `with` is a number that the driver has not seen, because a driver
/// can keep on the disk what it prepared before.
fn additions(count: usize, with: f32) -> Code {
    let mut code = Code::default();
    let mut lines = vec![];
    let mut call = |piece: &str, given: &[Value], of: Option<Type>| {
        let to = of.map(|of| code.var(of));
        lines.push(Line::Call { piece: piece.into(), given: given.to_vec(), to });
        to.map_or(Value::Natural(0), Value::Var)
    };
    let table = call("table", &[Value::Natural(0)], Some(Type::Address));
    let thread = call("thread", &[], Some(Type::Natural));
    let mut x = call("read_real_32", &[table, thread], Some(Type::Real));
    for _ in 0..count {
        x = call("add", &[x, Value::Real(with)], Some(Type::Real));
    }
    call("write_real_32", &[table, thread, x], None);
    code.lines = lines;
    code
}

impl Planner {
    /// Chooses where to cut the codes of this program, once.
    pub(super) async fn cut_long_codes(&mut self) -> Result<(), Stop> {
        if std::mem::replace(&mut self.is_cut, true) {
            return Ok(());
        }
        // Every code comes with the whole base, so one with fewer steps than the base has pieces is never long.
        let mut most = PIECES.len();
        let mut found = cuts(&self.program, most);
        if found.is_empty() {
            return Ok(());
        }
        let mut half = self.asks.time_to_prepare(additions, most).await?;
        while !found.is_empty() {
            let whole = self.asks.time_to_prepare(additions, 2 * most).await?;
            if whole > 2 * half {
                break;
            }
            (most, half) = (2 * most, whole);
            found = cuts(&self.program, most);
        }
        self.written.cuts = found;
        self.at_once = most;
        Ok(())
    }
}
