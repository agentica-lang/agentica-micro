//! `Result` values (`ok(x)` and `error(x)`) and the builtin `Error` record: a
//! Result holds its kind and one value, and an Error is a struct that prints
//! as the call that builds it (`vm/text.c`).

use alloc::collections::TryReserveError;
#[cfg(any(test, feature = "testkit"))]
use alloc::rc::Rc;

use crate::drop::DropNode;
use crate::object::StructVal;
use crate::value::{Repr, Value, try_rc};

/// The first field of an `Error` that is not shown unless it differs from its
/// default.
const KIND: usize = 0;
const MESSAGE: usize = 1;
const CODE: usize = 2;
const DETAILS: usize = 3;
const CAUSE: usize = 4;
/// Where the error was made: it never prints and equality ignores it.
pub(crate) const LOCATION: usize = 5;

#[derive(Debug)]
pub(crate) struct ResultVal {
    pub(crate) ok: bool,
    pub(crate) value: Value,
}

impl Value {
    #[cfg(any(test, feature = "testkit"))]
    #[allow(clippy::disallowed_methods)]
    pub fn result(ok: bool, value: Value) -> Self {
        Self(Repr::Result(Rc::new(DropNode::new(ResultVal {
            ok,
            value,
        }))))
    }

    pub fn try_result(ok: bool, value: Value) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::Result(try_rc(DropNode::new(ResultVal {
            ok,
            value,
        }))?)))
    }

    /// Whether a Result is ok, and the value it holds (the error's value for
    /// an error).
    pub fn as_result(&self) -> Option<(bool, &Value)> {
        match &self.0 {
            Repr::Result(r) => Some((r.ok, &r.value)),
            _ => None,
        }
    }

    /// The message of an `Error` record, when it is one whose message is a
    /// String: the String itself, shared.
    pub fn error_message(&self) -> Option<&Value> {
        match &self.0 {
            Repr::Struct(s) if s.ty.is_error() => {
                s.fields.get(MESSAGE).filter(|m| m.as_str().is_some())
            }
            _ => None,
        }
    }

    /// Where an `Error` record was made (`path:line:col`, or empty), when it
    /// is one whose location is a String.
    pub fn error_location(&self) -> Option<&str> {
        match &self.0 {
            Repr::Struct(s) if s.ty.is_error() => s.fields.get(LOCATION)?.as_str(),
            _ => None,
        }
    }

    /// The kind of an `Error` record, when it is one whose kind is a String.
    pub fn error_kind(&self) -> Option<&str> {
        match &self.0 {
            Repr::Struct(s) if s.ty.is_error() => s.fields.get(KIND)?.as_str(),
            _ => None,
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(&self.0, Repr::Struct(s) if s.ty.is_error())
    }
}

/// The text that a halt on an error Result gives (`agc_error_halt_text`): the
/// message of an Error with its kind in parentheses unless the kind is
/// `error`; the String itself for any other payload. `Err` when the payload
/// is neither, and when the sink fails.
pub fn write_halt_text(payload: &Value, out: &mut impl core::fmt::Write) -> core::fmt::Result {
    if let Some(text) = payload.as_str() {
        return out.write_str(text);
    }
    let message = payload.error_message().and_then(Value::as_str);
    let (Some(message), Some(kind)) = (message, payload.error_kind()) else {
        return Err(core::fmt::Error);
    };
    out.write_str(message)?;
    if kind != "error" {
        write!(out, " ({kind})")?;
    }
    Ok(())
}

/// A failed Result that holds an Error prints as the Error alone, which is
/// already the `error(...)` call: not `error(error(...))`.
pub(crate) fn printed(v: &Value) -> &Value {
    match &v.0 {
        Repr::Result(r) if !r.ok && r.value.is_error() => &r.value,
        _ => v,
    }
}

/// The fields of an Error that print, in the order of the arguments of the
/// call: the message, then each of kind, code, details and cause that is not
/// its default, with code and cause out of their `some(...)`. The first has
/// no name.
pub(crate) struct Shown<'a> {
    fields: &'a StructVal,
    at: usize,
}

impl<'a> Shown<'a> {
    pub(crate) fn new(fields: &'a StructVal) -> Self {
        Self { fields, at: 0 }
    }

    pub(crate) fn next(&mut self) -> Option<(Option<&'a str>, &'a Value)> {
        const ORDER: [usize; 5] = [MESSAGE, KIND, CODE, DETAILS, CAUSE];
        while let Some(&field) = ORDER.get(self.at) {
            self.at = self.at.saturating_add(1);
            let value = self.fields.fields.get(field)?;
            if field == MESSAGE {
                return Some((None, value));
            }
            let shown = match field {
                KIND => !matches!(value.as_str(), Some("error")),
                DETAILS => !matches!(value.as_map(), Some(m) if m.is_empty()),
                _ => !is_none(value),
            };
            if !shown {
                continue;
            }
            let name = self.fields.ty.fields().get(field).map(|n| &**n);
            let value = match (field, &value.0) {
                (CODE | CAUSE, Repr::Enum(e)) if e.ty.is_optional() && e.payload.len() == 1 => {
                    e.payload.first().unwrap_or(value)
                }
                _ => value,
            };
            return Some((name, value));
        }
        None
    }
}

fn is_none(v: &Value) -> bool {
    matches!(&v.0, Repr::Enum(e) if e.ty.is_optional() && e.payload.is_empty())
}
