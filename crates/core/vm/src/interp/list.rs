//! `LIST`, `LIST_LEN` and `LIST_GET`. An operand of the wrong kind is
//! `WRONG_TAG`; an index outside the list is `RUNTIME-INDEX-OUT-OF-RANGE` at
//! the instruction's span.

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
                    .registers
                    .get(first..first.saturating_add(usize::from(i.c)))
                    .ok_or(WRONG_TAG)?;
                let items = List::try_build(window.len(), window.iter().cloned())
                    .map_err(|_| Code::RuntimeHeapLimit)?;
                Value::list(items)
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
                usize::try_from(index)
                    .ok()
                    .and_then(|at| list.get(at))
                    .ok_or(Code::RuntimeIndexOutOfRange)?
                    .clone()
            }
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}
