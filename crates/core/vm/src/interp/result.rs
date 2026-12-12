//! `TRY`, `IS_OK` and `RESULT_VALUE` (18.4.3). An operand that is not a
//! Result is `WRONG_TAG`. `TRY` of an error returns it from the frame like
//! `RETURN`, so it ends a block that a native builtin called as it ends any
//! function.

use micro_format::{Instr, Op};
use micro_value::Value;

use super::{Fault, Flow, INTERNAL, Turn, Vm, WRONG_TAG};

impl Vm<'_> {
    pub(super) fn result_op(
        &mut self,
        i: Instr,
        base: usize,
        turn: &mut Turn,
        host: &mut impl micro_ports::Host,
    ) -> Result<Flow, Fault> {
        let (a, b) = (usize::from(i.a), usize::from(i.b));
        let (ok, value) = self
            .register(base, b)?
            .as_result()
            .map(|(ok, value)| (ok, value.clone()))
            .ok_or(WRONG_TAG)?;
        match i.op {
            Op::IsOk => *self.register_mut(base, a)? = Value::bool(ok),
            Op::ResultValue => *self.register_mut(base, a)? = value,
            _ if ok => *self.register_mut(base, a)? = value,
            _ if self.state.frames.len() == 1 && self.state.spawn_span.is_none() => {
                return Err(INTERNAL.into());
            }
            _ => return self.ret(base, b, turn, host),
        }
        Ok(Flow::Next)
    }
}
