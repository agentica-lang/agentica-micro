//! `ok`, `error` and `Result.*` (`vm/builtins.c`). A Result is made here and
//! read by `TRY`, `IS_OK` and `RESULT_VALUE`. `error` of a String is the
//! program's own error without an `Error` record; one with a record is built
//! with the record (not in this VM yet: the interpreter does not link `error`
//! for it).

use alloc::string::String;
use micro_diag::Code;
use micro_value::Value;

use crate::{Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Res {
    Ok0,
    Ok1,
    Error,
    IsOk,
    Unwrap,
    UnwrapOr,
    Message,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Res> {
    Some(match (key, arity) {
        ("ok", 0) => Res::Ok0,
        ("ok", 1) => Res::Ok1,
        ("error", 1) => Res::Error,
        ("Result.ok?", 1) => Res::IsOk,
        ("Result.unwrap!", 1) => Res::Unwrap,
        ("Result.unwrap_or", 2) => Res::UnwrapOr,
        ("Result.message", 1) => Res::Message,
        _ => return None,
    })
}

pub(crate) fn call(entry: Res, args: &[Value]) -> Outcome {
    match (entry, args) {
        (Res::Ok0, []) => done(Value::result(true, Value::void())),
        (Res::Ok1, [value]) => done(Value::result(true, value.clone())),
        (Res::Error, [value]) if value.as_str().is_some() => {
            done(Value::result(false, value.clone()))
        }
        (Res::IsOk, [result]) => result
            .as_result()
            .map_or(WRONG, |(ok, _)| done(Value::bool(ok))),
        (Res::Unwrap, [result]) => match result.as_result() {
            Some((true, value)) => done(value.clone()),
            Some((false, _)) => Outcome::FailAt(Code::RuntimeUnwrapError, 0),
            None => WRONG,
        },
        (Res::UnwrapOr, [result, default]) => match result.as_result() {
            Some((true, value)) => done(value.clone()),
            Some((false, _)) => done(default.clone()),
            None => WRONG,
        },
        (Res::Message, [result]) => match result.as_result() {
            Some((true, _)) => done(Value::string(String::new())),
            Some((false, payload)) => payload
                .error_message()
                .or_else(|| payload.as_str().map(|_| payload))
                .map_or(WRONG, |text| done(text.clone())),
            None => WRONG,
        },
        _ => WRONG,
    }
}

fn done(value: Value) -> Outcome {
    Outcome::Done(value)
}
