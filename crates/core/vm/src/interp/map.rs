//! `MAP` and `MAP_GET`. An operand of the wrong kind, and a key that is
//! neither an Int nor a String, is `WRONG_TAG`; a key that is not in the map
//! is `RUNTIME-KEY-NOT-FOUND` at the instruction's span.

use alloc::string::String;
use core::fmt::Write;

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_value::{BuildError, Map, Value};

use super::{Fault, Vm, WRONG_TAG, object::Sink};

impl Vm<'_> {
    pub(super) fn map(&mut self, i: Instr, base: usize) -> Result<usize, Fault> {
        let mut units = 0usize;
        let value = if i.op == Op::Map {
            let first = base.saturating_add(usize::from(i.b));
            let count = usize::from(i.c);
            let window = self
                .state
                .registers
                .get(first..first.saturating_add(count.saturating_mul(2)))
                .ok_or(WRONG_TAG)?;
            let mut map = Map::new();
            for [key, value] in window.as_chunks::<2>().0 {
                units = units.saturating_add(map.key_units(key));
                map = map
                    .try_put(key.clone(), value.clone())
                    .map_err(|e| match e {
                        BuildError::Heap => Fault::from(Code::RuntimeHeapLimit),
                        BuildError::BadKey => WRONG_TAG,
                    })?;
            }
            Value::try_map(map).map_err(|_| Code::RuntimeHeapLimit)?
        } else {
            let map = self
                .register(base, usize::from(i.b))?
                .as_map()
                .ok_or(WRONG_TAG)?;
            let key = self.register(base, usize::from(i.c))?;
            let Some(value) = map.get(key).map_err(|_| WRONG_TAG)? else {
                let mut sink = Sink {
                    text: String::new(),
                    full: false,
                };
                sink.write_str("key ").map_err(|_| Code::RuntimeHeapLimit)?;
                key.try_debug(&mut sink).map_err(|err| match err {
                    micro_value::DebugError::Heap => Fault::from(Code::RuntimeHeapLimit),
                    micro_value::DebugError::Sink if sink.full => Code::RuntimeHeapLimit.into(),
                    micro_value::DebugError::Sink => WRONG_TAG,
                })?;
                sink.write_str(" is not in the map")
                    .map_err(|_| Code::RuntimeHeapLimit)?;
                self.note = Some(sink.text.into());
                return Err(Code::RuntimeKeyNotFound.into());
            };
            units = map.key_units(key);
            value.clone()
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(units)
    }
}
