//! `Enum.name`, `Enum.parse` and `__fail_arg`: the builtins that read the
//! program's tables or choose the span of a failure, so the interpreter
//! answers them (`vm/builtins.c`).

use alloc::string::String;
use core::fmt::Write;

use micro_builtins::Builtin;
use micro_diag::Code;
use micro_value::Value;

use super::object::Sink;
use super::{At, Fault, INTERNAL, Turn, Vm, WRONG_TAG};

/// How many names the error of `Enum.parse` lists; a wider enum ends the list
/// with `...`.
const MAX_LISTED_NAMES: usize = 20;

/// A RUNTIME code that a prelude function raises: `RUNTIME-` and then
/// capitals, digits and dashes, at most 64 bytes.
fn valid_code(code: &str) -> bool {
    code.len() > "RUNTIME-".len()
        && code.len() <= 64
        && code.starts_with("RUNTIME-")
        && code
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
}

impl Vm<'_> {
    pub(super) fn vm_builtin(
        &mut self,
        entry: Builtin,
        start: usize,
        arity: usize,
        turn: &mut Turn,
    ) -> Result<Value, Fault> {
        self.answer(entry, start, arity, turn)
            .map_err(|(fault, note)| {
                self.note = note.map(Into::into);
                fault
            })
    }

    /// The value of the entry, or the failure and the words it carries.
    fn answer(
        &self,
        entry: Builtin,
        start: usize,
        arity: usize,
        turn: &mut Turn,
    ) -> Result<Value, (Fault, Option<String>)> {
        let args = self
            .state
            .registers
            .get(start..start.saturating_add(arity))
            .ok_or((INTERNAL.into(), None))?;
        match (entry, args) {
            (Builtin::EnumName, [value]) => {
                let (ty, _) = value.as_variant().ok_or((WRONG_TAG, None))?;
                Value::try_string(ty.name()).map_err(|_| (Code::RuntimeHeapLimit.into(), None))
            }
            (Builtin::EnumParse, [first, shown, text]) => {
                let wrong = || (WRONG_TAG, None);
                let first = first.as_int().ok_or_else(wrong)?;
                let (shown, text) = (
                    shown.as_str().ok_or_else(wrong)?,
                    text.as_str().ok_or_else(wrong)?,
                );
                self.enum_parse(first, shown, text, turn)
                    .map_err(|f| (f, None))
            }
            (Builtin::FailArg, [code, index, message]) => {
                let wrong = || (WRONG_TAG, None);
                let code = code.as_str().ok_or_else(wrong)?;
                let index = index.as_int().ok_or_else(wrong)?;
                let message = message.as_str().ok_or_else(wrong)?;
                Err(self.fail_arg(code, index, message))
            }
            _ => Err((WRONG_TAG, None)),
        }
    }

    /// `ok(the variant called text)` of the enum that variant `first` belongs
    /// to, else an error that lists the first names. Only a variant without a
    /// payload is a name.
    fn enum_parse(
        &self,
        first: i64,
        shown: &str,
        text: &str,
        turn: &mut Turn,
    ) -> Result<Value, Fault> {
        let variant = usize::try_from(first)
            .ok()
            .and_then(|k| self.program.variants.get(k))
            .ok_or(INTERNAL)?;
        let owner = usize::try_from(variant.owner).map_err(|_| INTERNAL)?;
        let def = self.program.enums.get(owner).ok_or(INTERNAL)?;
        let from = usize::try_from(def.first_variant).map_err(|_| INTERNAL)?;
        let count = usize::try_from(def.variant_count).map_err(|_| INTERNAL)?;
        let defs = self
            .program
            .variants
            .get(from..from.saturating_add(count))
            .ok_or(INTERNAL)?;
        let slots = self
            .variants
            .get(from..from.saturating_add(count))
            .ok_or(INTERNAL)?;
        turn.charge(shown.len() / 64);
        turn.charge(text.len() / 64);
        for (v, slot) in defs.iter().zip(slots) {
            if v.arity != 0 || v.name.len() != text.len() {
                continue;
            }
            turn.charge(text.len() / 64);
            if v.name == text {
                let shared = slot.shared().cloned().ok_or(INTERNAL)?;
                return Value::try_result(true, shared).map_err(|_| Code::RuntimeHeapLimit.into());
            }
        }
        let mut sink = Sink {
            text: String::new(),
            full: false,
        };
        let mut names = defs.iter().filter(|v| v.arity == 0);
        let listed = names.by_ref().take(MAX_LISTED_NAMES);
        let wrote = (|| {
            sink.write_str("unknown name ")?;
            micro_value::write_quoted(&mut sink, text)?;
            write!(sink, " for {shown}; valid names: ")?;
            for (k, v) in listed.enumerate() {
                if k > 0 {
                    sink.write_str(", ")?;
                }
                sink.write_str(v.name)?;
            }
            Ok::<(), core::fmt::Error>(())
        })();
        if wrote.is_err() {
            return Err(Code::RuntimeHeapLimit.into());
        }
        if names.next().is_some() {
            sink.write_str(", ...")
                .map_err(|_| Code::RuntimeHeapLimit)?;
        }
        let message = Value::try_owned_string(sink.text).map_err(|_| Code::RuntimeHeapLimit)?;
        let error = match &self.error_kit {
            None => message,
            Some(kit) => kit
                .argument(message, &self.call_place()?)
                .map_err(|_| Code::RuntimeHeapLimit)?,
        };
        Value::try_result(false, error).map_err(|_| Code::RuntimeHeapLimit.into())
    }

    /// A failure with the code the prelude names, reported at argument
    /// `index` of the call the user wrote, with the words of the message.
    fn fail_arg(&self, code: &str, index: i64, message: &str) -> (Fault, Option<String>) {
        if !valid_code(code) {
            return (INTERNAL.into(), None);
        }
        let mut text = String::new();
        if text.try_reserve(message.len()).is_err() {
            return (Code::RuntimeHeapLimit.into(), None);
        }
        text.push_str(message);
        let code = Code::from_name(code).unwrap_or(INTERNAL);
        let Ok(span) = self.span() else {
            return (INTERNAL.into(), None);
        };
        let at = At::Exact(self.reported(span, index));
        (Fault { code, at }, Some(text))
    }

    /// `RUNTIME-UNWRAP-ERROR` for the error Result in the first argument
    /// register of the call, worded with the text of its error.
    pub(super) fn unwrap_failure(&mut self, start: usize) -> Result<Fault, Fault> {
        let payload = self
            .state
            .registers
            .get(start)
            .and_then(Value::as_result)
            .map(|(_, payload)| payload)
            .ok_or(WRONG_TAG)?;
        let mut sink = Sink {
            text: String::new(),
            full: false,
        };
        if micro_value::write_halt_text(payload, &mut sink).is_err() {
            return Err(if sink.full {
                Code::RuntimeHeapLimit.into()
            } else {
                WRONG_TAG
            });
        }
        self.note = Some(sink.text.into());
        Ok(Code::RuntimeUnwrapError.into())
    }
}
