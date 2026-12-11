//! `LIST`, `LIST_LEN` and `LIST_GET`. An operand of the wrong kind is
//! `WRONG_TAG`; an index outside the list is `RUNTIME-INDEX-OUT-OF-RANGE` at
//! the instruction's span.

use alloc::string::String;
use core::fmt::Write;

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_value::{List, Value};

use super::{Fault, Vm, WRONG_TAG};

impl Vm<'_> {
    pub(super) fn list(&mut self, i: Instr, base: usize) -> Result<(), Fault> {
        let value = match i.op {
            Op::List => {
                let first = base.saturating_add(usize::from(i.b));
                let window = self
                    .state
                    .registers
                    .get(first..first.saturating_add(usize::from(i.c)))
                    .ok_or(WRONG_TAG)?;
                let items = List::try_build(window.len(), window.iter().cloned())
                    .map_err(|_| Code::RuntimeHeapLimit)?;
                Value::try_list(items).map_err(|_| Code::RuntimeHeapLimit)?
            }
            Op::ListLen => {
                let list = self.register(base, usize::from(i.b))?.as_list();
                let len = list.ok_or(WRONG_TAG)?.len();
                Value::int(i64::try_from(len).map_err(|_| super::INTERNAL)?)
            }
            _ => {
                let list = self.register(base, usize::from(i.b))?.as_list();
                let index = self.register(base, usize::from(i.c))?.as_int();
                let (list, index) = (list.ok_or(WRONG_TAG)?, index.ok_or(WRONG_TAG)?);
                let Some(item) = usize::try_from(index).ok().and_then(|at| list.get(at)) else {
                    let len = list.len();
                    let mut message = String::new();
                    message
                        .try_reserve_exact(96)
                        .map_err(|_| Code::RuntimeHeapLimit)?;
                    let _ = write!(message, "index {index} is outside a list of length {len}");
                    self.note = Some(message.into());
                    return Err(Code::RuntimeIndexOutOfRange.into());
                };
                item.clone()
            }
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}
