//! `TRY` (18.4.3). An operand that is not a Result is `WRONG_TAG`. `TRY` of an
//! error returns it from the frame like `RETURN`, so it ends a block that a
//! native builtin called as it ends any function.

use micro_format::Instr;

use super::{Fault, Flow, INTERNAL, Turn, Vm, WRONG_TAG};

impl Vm<'_> {
    pub(super) fn try_result(
        &mut self,
        i: Instr,
        base: usize,
        turn: &mut Turn,
        host: &mut impl micro_ports::Host,
    ) -> Result<Flow, Fault> {
        let (a, b) = (usize::from(i.a), usize::from(i.b));
        let (ok, value) = self.register(base, b)?.as_result().ok_or(WRONG_TAG)?;
        if ok {
            let value = value.clone();
            *self.register_mut(base, a)? = value;
            return Ok(Flow::Next);
        }
        if self.state.frames.len() == 1 && self.state.spawn_span.is_none() {
            return Err(INTERNAL.into());
        }
        self.ret(base, b, turn, host)
    }
}
