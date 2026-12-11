//! `String.*` of the profile (§18.5.1). `from_int` and `from_float` give the
//! text form that `puts` and `#{}` print.

use alloc::string::String;

use micro_value::Value;

use crate::{Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Str {
    FromInt,
    FromFloat,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Str> {
    Some(match (key, arity) {
        ("String.from_int", 1) => Str::FromInt,
        ("String.from_float", 1) => Str::FromFloat,
        _ => return None,
    })
}

pub(crate) fn call(entry: Str, args: &[Value]) -> Outcome {
    let Some(arg) = args.first() else {
        return WRONG;
    };
    let right_kind = match entry {
        Str::FromInt => arg.as_int().is_some(),
        Str::FromFloat => arg.as_float().is_some(),
    };
    let mut text = String::new();
    if !right_kind || arg.write_text(&mut text).is_err() {
        return WRONG;
    }
    Outcome::Done(Value::string(text))
}
