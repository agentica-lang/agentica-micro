//! `MAP` and `MAP_GET`. An operand of the wrong kind, and a key that is
//! neither an Int nor a String, is `WRONG_TAG`; a key that is not in the map
//! is `RUNTIME-KEY-NOT-FOUND` at the instruction's span.

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_value::{Map, Value};

use super::{Fault, Vm, WRONG_TAG};

impl Vm<'_> {
    pub(super) fn map(&mut self, i: Instr, base: usize) -> Result<(), Fault> {
        let value = if i.op == Op::Map {
            let first = base.saturating_add(usize::from(i.b));
            let count = usize::from(i.c);
            let window = self
                .registers
                .get(first..first.saturating_add(count.saturating_mul(2)))
                .ok_or(WRONG_TAG)?;
            let mut map = Map::new();
            for [key, value] in window.as_chunks::<2>().0 {
                map = map.put(key.clone(), value.clone()).map_err(|_| WRONG_TAG)?;
            }
            Value::map(map)
        } else {
            let map = self
                .register(base, usize::from(i.b))?
                .as_map()
                .ok_or(WRONG_TAG)?;
            let key = self.register(base, usize::from(i.c))?;
            map.get(key)
                .map_err(|_| WRONG_TAG)?
                .ok_or(Code::RuntimeKeyNotFound)?
                .clone()
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}
