//! `Int.*` of the profile (§18.5.1), with the errors of `vm/numbers.c`.
//! `Int.times`, `upto` and `downto` call a block and wait for phase 5.

use micro_diag::Code;
use micro_value::Value;

use crate::{Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Int {
    Abs,
    Pow,
    Gcd,
    Clamp,
    BitAnd,
    BitOr,
    BitXor,
    BitNot,
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
    ToUInt64,
    ToUInt64Bang,
    WrapUInt64,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Int> {
    Some(match (key, arity) {
        ("Int.abs", 1) => Int::Abs,
        ("Int.pow", 2) => Int::Pow,
        ("Int.gcd", 2) => Int::Gcd,
        ("Int.clamp", 3) => Int::Clamp,
        ("Int.bit_and", 2) => Int::BitAnd,
        ("Int.bit_or", 2) => Int::BitOr,
        ("Int.bit_xor", 2) => Int::BitXor,
        ("Int.bit_not", 1) => Int::BitNot,
        ("Int.shift_left", 2) => Int::ShiftLeft,
        ("Int.shift_right", 2) => Int::ShiftRight,
        ("Int.shift_right_unsigned", 2) => Int::ShiftRightUnsigned,
        ("Int.to_uint64", 1) => Int::ToUInt64,
        ("Int.to_uint64!", 1) => Int::ToUInt64Bang,
        ("Int.wrap_uint64", 1) => Int::WrapUInt64,
        _ => return None,
    })
}

const OVERFLOW: Outcome = Outcome::FailAt(Code::RuntimeIntegerOverflow, 0);
/// An argument error is reported at the span of the argument, which follows
/// the span of the call: the second argument is two on.
const BAD_COUNT: Outcome = Outcome::FailAtWithMessage(
    Code::RuntimeInvalidCount,
    2,
    "shift count must be nonnegative",
);

fn done(n: i64) -> Outcome {
    Outcome::Done(Value::int(n))
}

pub(crate) fn shift_count(count: i64) -> Result<u32, Outcome> {
    if count < 0 {
        return Err(BAD_COUNT);
    }
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Square and multiply; a base that overflows when squared while exponent bits
/// are left means the result would too (|n| >= 2).
fn pow(mut base: i64, mut exponent: i64) -> Outcome {
    if exponent < 0 {
        return Outcome::FailAtWithMessage(
            Code::RuntimeInvalidCount,
            2,
            "pow needs an exponent >= 0",
        );
    }
    let mut result: i64 = 1;
    while exponent > 0 {
        if exponent & 1 == 1 {
            let Some(next) = result.checked_mul(base) else {
                return OVERFLOW;
            };
            result = next;
        }
        exponent >>= 1;
        if exponent > 0 {
            let Some(next) = base.checked_mul(base) else {
                return OVERFLOW;
            };
            base = next;
        }
    }
    done(result)
}

/// Euclid on the magnitudes, so the least Int has one; only `gcd(least, 0)` and
/// `gcd(least, least)` give 2^63, which is no Int.
fn gcd(a: i64, b: i64) -> Outcome {
    let (mut x, mut y) = (a.unsigned_abs(), b.unsigned_abs());
    while y != 0 {
        (x, y) = (y, x.checked_rem(y).unwrap_or(0));
    }
    i64::try_from(x).map_or(OVERFLOW, done)
}

pub(crate) fn call(entry: Int, args: &[Value]) -> Outcome {
    let int = |i: usize| args.get(i).and_then(Value::as_int);
    let (Some(a), second, third) = (int(0), int(1), int(2)) else {
        return WRONG;
    };
    match (entry, second, third) {
        (Int::Abs, ..) => a.checked_abs().map_or(OVERFLOW, done),
        (Int::BitNot, ..) => done(!a),
        (Int::Pow, Some(b), _) => pow(a, b),
        (Int::Gcd, Some(b), _) => gcd(a, b),
        (Int::BitAnd, Some(b), _) => done(a & b),
        (Int::BitOr, Some(b), _) => done(a | b),
        (Int::BitXor, Some(b), _) => done(a ^ b),
        (Int::Clamp, Some(low), Some(high)) if low > high => {
            Outcome::FailAtWithMessage(Code::RuntimeInvalidRange, 0, "clamp needs min <= max")
        }
        (Int::Clamp, Some(low), Some(high)) => done(a.max(low).min(high)),
        (Int::ShiftLeft, Some(count), _) => match shift_count(count) {
            Ok(c) => done(a.checked_shl(c).unwrap_or(0)),
            Err(failed) => failed,
        },
        (Int::ShiftRight, Some(count), _) => match shift_count(count) {
            Ok(c) => done(a.checked_shr(c).unwrap_or(if a < 0 { -1 } else { 0 })),
            Err(failed) => failed,
        },
        (Int::ShiftRightUnsigned, Some(count), _) => match shift_count(count) {
            Ok(c) => done(a.cast_unsigned().checked_shr(c).unwrap_or(0).cast_signed()),
            Err(failed) => failed,
        },
        (Int::ToUInt64, ..) => crate::uint64::from_int(a, false),
        (Int::ToUInt64Bang, ..) => crate::uint64::from_int(a, true),
        (Int::WrapUInt64, ..) => Outcome::Done(Value::uint64(a.cast_unsigned())),
        _ => WRONG,
    }
}
