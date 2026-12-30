//! How many steps a code can have before the driver of this machine prepares two halves of it faster (ADR 0064).

use super::{Sequential, Stop};
use std::time::{Duration, Instant, SystemTime};
use crate::kernel_selection::assembler::{Code, Given as Value, Line, Type, base::PIECES, long::cuts};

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

impl Sequential {
    /// Chooses where to cut the codes of this program, once.
    pub(super) fn cut_long_codes(&mut self) -> Result<(), Stop> {
        if std::mem::replace(&mut self.is_cut, true) {
            return Ok(());
        }
        // Every code comes with the whole base, so one with fewer steps than the base has pieces is never long.
        let mut most = PIECES.len();
        let mut found = cuts(&self.program, most);
        if found.is_empty() {
            return Ok(());
        }
        let mut half = self.time_to_prepare(most)?;
        while !found.is_empty() {
            let whole = self.time_to_prepare(2 * most)?;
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

    /// Cuts the codes at this many steps, whatever this machine would choose. Only the tests need it.
    pub fn cut_codes_at(&mut self, most: usize) {
        self.is_cut = true;
        self.at_once = most;
        self.written.cuts = cuts(&self.program, most);
    }

    fn time_to_prepare(&mut self, count: usize) -> Result<Duration, Stop> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let code = additions(count, 1.0 + now.subsec_nanos() as f32 / 1e9);
        let start = Instant::now();
        let prepared = self.backend.prepare(&code)?;
        let time = start.elapsed();
        self.backend.free_prepared(prepared);
        Ok(time)
    }
}
