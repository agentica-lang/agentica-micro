//! `CONCAT`, `TO_TEXT` and `INSPECT`. A Void has no text, and `CONCAT` joins
//! Strings only: any other operand is a wrong tag, as in the C VM.

use alloc::string::String;

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_value::Value;

use super::{Fault, Vm, WRONG_TAG, object::Sink};

impl Vm<'_> {
    fn string(&self, base: usize, r: u16) -> Result<&str, Fault> {
        self.register(base, usize::from(r))?
            .as_str()
            .ok_or(WRONG_TAG)
    }

    pub(super) fn text(&mut self, i: Instr, base: usize) -> Result<(), Fault> {
        let value = match i.op {
            Op::Concat => {
                let (x, y) = (self.string(base, i.b)?, self.string(base, i.c)?);
                let mut joined = String::new();
                joined
                    .try_reserve_exact(x.len().saturating_add(y.len()))
                    .map_err(|_| Code::RuntimeHeapLimit)?;
                joined.push_str(x);
                joined.push_str(y);
                Value::try_owned_string(joined).map_err(|_| Code::RuntimeHeapLimit)?
            }
            Op::ToText => {
                let v = self.register(base, usize::from(i.b))?;
                if v.as_str().is_some() {
                    v.clone()
                } else {
                    make_text(v, false)?
                }
            }
            _ => {
                let v = self.register(base, usize::from(i.b))?;
                make_text(v, true)?
            }
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}

fn make_text(value: &Value, debug: bool) -> Result<Value, Fault> {
    let mut sink = Sink {
        text: String::new(),
        full: false,
    };
    if debug || !value.is_error() {
        value.try_debug(&mut sink).map_err(|err| match err {
            micro_value::DebugError::Heap => Fault::from(Code::RuntimeHeapLimit),
            micro_value::DebugError::Sink if sink.full => Code::RuntimeHeapLimit.into(),
            micro_value::DebugError::Sink => WRONG_TAG,
        })?;
    } else {
        value.write_text(&mut sink).map_err(|_| {
            if sink.full {
                Code::RuntimeHeapLimit.into()
            } else {
                WRONG_TAG
            }
        })?;
    }
    Value::try_owned_string(sink.text).map_err(|_| Code::RuntimeHeapLimit.into())
}
