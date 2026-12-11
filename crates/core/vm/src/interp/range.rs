//! `RANGE` and `RANGE_BOUNDS`. An operand of the wrong kind is `WRONG_TAG`.
//! A range is its two ends and its kind, so none of this allocates.

use micro_format::{Instr, Op};
use micro_value::Value;

use super::{Fault, Vm, WRONG_TAG};

impl Vm<'_> {
    pub(super) fn range(&mut self, i: Instr, base: usize) -> Result<(), Fault> {
        let (a, b) = (usize::from(i.a), usize::from(i.b));
        if i.op == Op::Range {
            let start = self.register(base, b)?.as_int();
            let end = self.register(base, b.saturating_add(1))?.as_int();
            let range = Value::range(start.ok_or(WRONG_TAG)?, end.ok_or(WRONG_TAG)?, i.c != 0);
            *self.register_mut(base, a)? = range;
            return Ok(());
        }
        let bounds = {
            let range = self.register(base, b)?;
            if !range.is_range() {
                return Err(WRONG_TAG);
            }
            range.range_bounds()
        };
        let (first, last) = bounds.unwrap_or((0, 0));
        for (k, value) in [
            Value::int(first),
            Value::int(last),
            Value::bool(bounds.is_some()),
        ]
        .into_iter()
        .enumerate()
        {
            *self.register_mut(base, a.saturating_add(k))? = value;
        }
        Ok(())
    }
}
