//! `LIST`: the items of a window of registers. A window past the registers is
//! `WRONG_TAG`.

use micro_diag::Code;
use micro_format::Instr;
use micro_value::{List, Value};

use super::{Fault, Vm, WRONG_TAG};

impl Vm<'_> {
    pub(super) fn list(&mut self, i: Instr, base: usize) -> Result<(), Fault> {
        let first = base.saturating_add(usize::from(i.b));
        let window = self
            .state
            .registers
            .get(first..first.saturating_add(usize::from(i.c)))
            .ok_or(WRONG_TAG)?;
        let items = List::try_build(window.len(), window.iter().cloned())
            .map_err(|_| Code::RuntimeHeapLimit)?;
        let value = Value::try_list(items).map_err(|_| Code::RuntimeHeapLimit)?;
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}
