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
    let written = if debug {
        value.try_debug(&mut sink)
    } else {
        value.try_text(&mut sink)
    };
    written.map_err(|err| match err {
        micro_value::DebugError::Heap => Fault::from(Code::RuntimeHeapLimit),
        micro_value::DebugError::Sink if sink.full => Code::RuntimeHeapLimit.into(),
        micro_value::DebugError::Sink => WRONG_TAG,
    })?;
    Value::try_owned_string(sink.text).map_err(|_| Code::RuntimeHeapLimit.into())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
mod tests {
    use super::*;
    use micro_testkit::Counting;
    use micro_value::List;

    #[global_allocator]
    static COUNTING: Counting = Counting;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn compound_text_failure_preserves_its_source() {
        let bytes = include_bytes!("../../../../../fixtures/conformance/system-exit-zero.agcb");
        for op in [Op::ToText, Op::Inspect] {
            let item = Value::try_string("abcdefghijklmnopqrstuvwxyz0123456789").unwrap();
            let source =
                Value::try_list(List::try_build(10, core::iter::repeat_n(item, 10)).unwrap())
                    .unwrap();
            let mut vm = Vm::load(bytes).unwrap();
            vm.state.registers = alloc::vec![Value::nil(), source.clone()];
            let instruction = Instr {
                op,
                a: 0,
                b: 1,
                c: 0,
            };
            let baseline = Counting::live();
            let failed = Counting::with_limit(128, || vm.text(instruction, 0));
            assert_eq!(
                failed.err().map(|error| error.code),
                Some(Code::RuntimeHeapLimit)
            );
            assert_eq!(Counting::live(), baseline);
            assert!(vm.register(0, 0).is_ok_and(Value::is_nil));
            let held = vm.register(0, 1).ok().and_then(Value::as_list).unwrap();
            assert_eq!(held.len(), 10);
            assert!(
                held.iter()
                    .all(|item| item.as_str() == Some("abcdefghijklmnopqrstuvwxyz0123456789"))
            );
        }
    }
}
