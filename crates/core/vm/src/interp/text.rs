//! `CONCAT`, `TO_TEXT` and `INSPECT`. A Void has no text, and `CONCAT` joins
//! Strings only: any other operand is a wrong tag, as in the C VM.

use alloc::string::String;

use micro_format::{Instr, Op};
use micro_value::Value;

use super::{Fault, Vm, WRONG_TAG};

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
                // `try_reserve` covers the join buffer only: the copy into an
                // `Rc<str>` and the other text copies come with the heap limit.
                let mut joined = String::new();
                joined
                    .try_reserve_exact(x.len().saturating_add(y.len()))
                    .map_err(|_| micro_diag::Code::RuntimeHeapLimit)?;
                joined.push_str(x);
                joined.push_str(y);
                Value::string(joined)
            }
            Op::ToText => {
                let v = self.register(base, usize::from(i.b))?;
                if v.as_str().is_some() {
                    v.clone()
                } else {
                    let mut text = String::new();
                    v.write_text(&mut text).map_err(|_| WRONG_TAG)?;
                    Value::string(text)
                }
            }
            _ => {
                let v = self.register(base, usize::from(i.b))?;
                let mut text = String::new();
                v.write_debug(&mut text).map_err(|_| WRONG_TAG)?;
                Value::string(text)
            }
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}
