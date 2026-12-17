//! `UInt64.*` of `vm/numbers.c` and the Int-to-UInt64 conversions.

use alloc::string::String;
use core::fmt::{Display, Write};

use micro_diag::Code;
use micro_value::Value;

use crate::{HEAP, Outcome, WRONG, int};

const INT_RANGE: &str = "Int, -9223372036854775808 to 9223372036854775807";
const UINT64_RANGE: &str = "UInt64, 0 to 18446744073709551615";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UInt64 {
    ToInt,
    ToIntBang,
    ToFloat,
    FromNarrow,
    BitAnd,
    BitOr,
    BitXor,
    BitNot,
    ShiftLeft,
    ShiftRight,
    WrappingAdd,
    WrappingSub,
    WrappingMul,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<UInt64> {
    Some(match (key, arity) {
        ("UInt64.to_int", 1) => UInt64::ToInt,
        ("UInt64.to_int!", 1) => UInt64::ToIntBang,
        ("UInt64.to_float", 1) => UInt64::ToFloat,
        ("UInt64.from_narrow", 1) => UInt64::FromNarrow,
        ("UInt64.bit_and", 2) => UInt64::BitAnd,
        ("UInt64.bit_or", 2) => UInt64::BitOr,
        ("UInt64.bit_xor", 2) => UInt64::BitXor,
        ("UInt64.bit_not", 1) => UInt64::BitNot,
        ("UInt64.shift_left", 2) => UInt64::ShiftLeft,
        ("UInt64.shift_right", 2) => UInt64::ShiftRight,
        ("UInt64.wrapping_add", 2) => UInt64::WrappingAdd,
        ("UInt64.wrapping_sub", 2) => UInt64::WrappingSub,
        ("UInt64.wrapping_mul", 2) => UInt64::WrappingMul,
        _ => return None,
    })
}

fn done(n: u64) -> Outcome {
    Outcome::Done(Value::uint64(n))
}

fn out_of_range(value: impl Display, range: &str, bang: bool) -> Outcome {
    let mut message = String::new();
    if message
        .try_reserve_exact(range.len().saturating_add(32))
        .is_err()
    {
        return HEAP;
    }
    if write!(message, "{value} is outside {range}").is_err() {
        return WRONG;
    }
    if bang {
        Outcome::FailAtWithText(Code::RuntimeIntegerOverflow, 0, message)
    } else {
        Value::try_owned_string(message)
            .map_or(HEAP, |msg| Outcome::ErrorResult("number.range", msg))
    }
}

pub(crate) fn from_int(n: i64, bang: bool) -> Outcome {
    match u64::try_from(n) {
        Ok(u) if bang => done(u),
        Ok(u) => Value::try_result(true, Value::uint64(u)).map_or(HEAP, Outcome::Done),
        Err(_) => out_of_range(n, UINT64_RANGE, bang),
    }
}

fn to_int(n: u64, bang: bool) -> Outcome {
    match i64::try_from(n) {
        Ok(i) if bang => Outcome::Done(Value::int(i)),
        Ok(i) => Value::try_result(true, Value::int(i)).map_or(HEAP, Outcome::Done),
        Err(_) => out_of_range(n, INT_RANGE, bang),
    }
}

#[allow(clippy::cast_precision_loss)] // rounding to nearest binary64 is the rule
pub(crate) fn call(entry: UInt64, args: &[Value]) -> Outcome {
    if matches!(entry, UInt64::FromNarrow) {
        let Some(n) = args.first().and_then(Value::as_int) else {
            return WRONG;
        };
        return done(n.cast_unsigned());
    }
    let Some(a) = args.first().and_then(Value::as_uint64) else {
        return WRONG;
    };
    if matches!(entry, UInt64::ShiftLeft | UInt64::ShiftRight) {
        let Some(count) = args.get(1).and_then(Value::as_int) else {
            return WRONG;
        };
        return match int::shift_count(count) {
            Ok(c) if matches!(entry, UInt64::ShiftLeft) => done(a.checked_shl(c).unwrap_or(0)),
            Ok(c) => done(a.checked_shr(c).unwrap_or(0)),
            Err(failed) => failed,
        };
    }
    let b = args.get(1).and_then(Value::as_uint64);
    match (entry, b) {
        (UInt64::ToInt, _) => to_int(a, false),
        (UInt64::ToIntBang, _) => to_int(a, true),
        (UInt64::ToFloat, _) => Outcome::Done(Value::float(a as f64)),
        (UInt64::BitNot, _) => done(!a),
        (UInt64::BitAnd, Some(b)) => done(a & b),
        (UInt64::BitOr, Some(b)) => done(a | b),
        (UInt64::BitXor, Some(b)) => done(a ^ b),
        (UInt64::WrappingAdd, Some(b)) => done(a.wrapping_add(b)),
        (UInt64::WrappingSub, Some(b)) => done(a.wrapping_sub(b)),
        (UInt64::WrappingMul, Some(b)) => done(a.wrapping_mul(b)),
        _ => WRONG,
    }
}
