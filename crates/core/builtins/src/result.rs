//! `ok`, `error`, `Result.*` and `Error.is_a?` (`vm/builtins.c`). A Result is
//! made here and read by `TRY`, `IS_OK` and `RESULT_VALUE`. `error` of a
//! String makes the program's `Error` record when it has one (the `ErrorKit`
//! of the run) and else keeps the String as the error.

use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::string::String;
use micro_diag::Code;
use micro_value::{Map, StructType, Value};

use crate::{HEAP, Outcome, WRONG};

/// What the run has to make an `Error`: its struct type and the values every
/// error shares (none, the kind `error` and the empty details).
#[derive(Debug)]
pub struct ErrorKit {
    ty: Rc<StructType>,
    none: Value,
    kind: Value,
    argument: Value,
    details: Value,
}

impl ErrorKit {
    /// `ty` is the program's `Error` (`StructType::new_error`) and `none` the
    /// value `none` of its `Optional`.
    pub fn try_new(ty: Rc<StructType>, none: Value) -> Result<Self, TryReserveError> {
        Ok(Self {
            ty,
            none,
            kind: Value::try_string("error")?,
            argument: Value::try_string("argument")?,
            details: Value::try_map(Map::new())?,
        })
    }

    /// An `Error` of kind `argument` (a bad argument of a builtin), made at
    /// `place`.
    pub fn argument(&self, message: Value, place: &str) -> Result<Value, Outcome> {
        self.build(&self.argument, message, &self.none, &self.details, place)
    }

    pub fn builtin_failure(&self, kind: &str, message: Value, place: &str) -> Result<Value, Code> {
        self.builtin_failure_with_details(kind, message, None, place)
    }

    /// `details` is the Map of the Error, or `None` for the empty one.
    pub fn builtin_failure_with_details(
        &self,
        kind: &str,
        message: Value,
        details: Option<Value>,
        place: &str,
    ) -> Result<Value, Code> {
        self.system_failure(kind, message, None, details, place)
    }

    /// `code` is an Optional with the system's error number, or `None` for
    /// `none`.
    pub fn system_failure(
        &self,
        kind: &str,
        message: Value,
        code: Option<Value>,
        details: Option<Value>,
        place: &str,
    ) -> Result<Value, Code> {
        let kind = Value::try_string(kind).map_err(|_| Code::RuntimeHeapLimit)?;
        let code = code.as_ref().unwrap_or(&self.none);
        let details = details.as_ref().unwrap_or(&self.details);
        self.build(&kind, message, code, details, place)
            .and_then(|error| Value::try_result(false, error).map_err(|_| HEAP))
            .map_err(|_| Code::RuntimeHeapLimit)
    }

    fn build(
        &self,
        kind: &Value,
        message: Value,
        code: &Value,
        details: &Value,
        place: &str,
    ) -> Result<Value, Outcome> {
        let fields = [
            kind.clone(),
            message,
            code.clone(),
            details.clone(),
            self.none.clone(),
            located(place)?,
        ];
        Value::try_struct(&self.ty, fields.into_iter()).map_err(|_| HEAP)
    }

    /// The same `Error` placed at `place`.
    fn placed(&self, error: &Value, place: &str) -> Result<Value, Outcome> {
        error
            .try_with(&self.ty, [(5, located(place)?)].into_iter())
            .map_err(|_| HEAP)
    }
}

/// The location field: the place, whose copy is asked of the heap first.
fn located(place: &str) -> Result<Value, Outcome> {
    let mut text = String::new();
    text.try_reserve_exact(place.len()).map_err(|_| HEAP)?;
    text.push_str(place);
    Value::try_owned_string(text).map_err(|_| HEAP)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Res {
    Ok0,
    Ok1,
    Error,
    IsOk,
    Unwrap,
    UnwrapOr,
    Message,
    IsA,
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
        ("Error.is_a?", 2) => Res::IsA,
        _ => return None,
    })
}

impl Res {
    /// Whether the entry makes an `Error`, which records the place of the
    /// call.
    pub fn needs_place(self) -> bool {
        self == Res::Error
    }

    /// Runs the entry. `error` is what makes an `Error` when the program has
    /// the record, and `place` where the call is (`path:line:col`).
    pub fn call(self, args: &[Value], error: Option<&ErrorKit>, place: &str) -> Outcome {
        match run(self, args, error, place) {
            Ok(value) => Outcome::Done(value),
            Err(outcome) => outcome,
        }
    }
}

/// `family` names the kind or a family above it: `db` takes `db` and
/// `db.constraint` but not `dbx`.
fn in_family(kind: &str, family: &str) -> bool {
    kind.strip_prefix(family)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

fn run(
    entry: Res,
    args: &[Value],
    error: Option<&ErrorKit>,
    place: &str,
) -> Result<Value, Outcome> {
    match (entry, args) {
        (Res::Ok0, []) => Value::try_result(true, Value::void()).map_err(|_| HEAP),
        (Res::Ok1, [value]) => Value::try_result(true, value.clone()).map_err(|_| HEAP),
        (Res::Error, [value]) => made(value, error, place),
        (Res::IsA, [error, family]) => {
            let kind = error.error_kind().ok_or(WRONG)?;
            let family = family.as_str().ok_or(WRONG)?;
            Ok(Value::bool(in_family(kind, family)))
        }
        (Res::IsOk, [result]) => Ok(Value::bool(result.as_result().ok_or(WRONG)?.0)),
        (Res::Unwrap, [result]) => match result.as_result().ok_or(WRONG)? {
            (true, value) => Ok(value.clone()),
            (false, _) => Err(Outcome::FailAt(Code::RuntimeUnwrapError, 0)),
        },
        (Res::UnwrapOr, [result, default]) => match result.as_result().ok_or(WRONG)? {
            (true, value) => Ok(value.clone()),
            (false, _) => Ok(default.clone()),
        },
        (Res::Message, [result]) => match result.as_result().ok_or(WRONG)? {
            (true, _) => Value::try_string("").map_err(|_| HEAP),
            (false, payload) => payload
                .error_message()
                .or_else(|| payload.as_str().map(|_| payload))
                .cloned()
                .ok_or(WRONG),
        },
        _ => Err(WRONG),
    }
}

/// `error(x)`: an Error is kept (re-raised), given the place of the call when
/// it has none; a String becomes an Error of kind `error` when the program has
/// the record, and stays the String when it has not.
fn made(value: &Value, kit: Option<&ErrorKit>, place: &str) -> Result<Value, Outcome> {
    let Some(kit) = kit else {
        value.as_str().ok_or(WRONG)?;
        return Value::try_result(false, value.clone()).map_err(|_| HEAP);
    };
    let error = if value.is_error() {
        if value.error_location().ok_or(WRONG)?.is_empty() {
            kit.placed(value, place)?
        } else {
            value.clone()
        }
    } else {
        value.as_str().ok_or(WRONG)?;
        kit.build(&kit.kind, value.clone(), &kit.none, &kit.details, place)?
    };
    Value::try_result(false, error).map_err(|_| HEAP)
}
