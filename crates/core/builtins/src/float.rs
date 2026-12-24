//! `Float.*` and `Math.*` of the profile (§18.5.1), with the errors of
//! `vm/numbers.c`. `trunc` is exact. `sqrt`, which is correctly rounded,
//! `exp`, `log`, `log10`, `sin` and `cos` use `libm`.

use micro_diag::Code;
use micro_value::Value;

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Float {
    FromInt,
    ToInt,
    ToIntBang,
    Abs,
    Floor,
    Ceil,
    Round,
    Clamp,
    Sqrt,
    Exp,
    Log,
    Log10,
    Sin,
    Cos,
    ToBits64,
    FromBits64,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Float> {
    Some(match (key, arity) {
        ("Float.from_int", 1) => Float::FromInt,
        ("Float.to_int", 1) => Float::ToInt,
        ("Float.to_int!", 1) => Float::ToIntBang,
        ("Float.abs", 1) => Float::Abs,
        ("Float.floor", 1) => Float::Floor,
        ("Float.ceil", 1) => Float::Ceil,
        ("Float.round", 1) => Float::Round,
        ("Float.clamp", 3) => Float::Clamp,
        ("Math.sqrt", 1) => Float::Sqrt,
        ("Math.exp", 1) => Float::Exp,
        ("Math.log", 1) => Float::Log,
        ("Math.log10", 1) => Float::Log10,
        ("Math.sin", 1) => Float::Sin,
        ("Math.cos", 1) => Float::Cos,
        ("Float.to_bits64", 1) => Float::ToBits64,
        ("Float.from_bits64", 1) => Float::FromBits64,
        _ => return None,
    })
}

const FRACTION_BITS: u32 = 52;
const EXPONENT_MASK: u64 = 0x7ff;
const FRACTION_MASK: u64 = (1 << FRACTION_BITS) - 1;
const CANONICAL_NAN64: u64 = 0x7ff8_0000_0000_0000;

fn float(x: f64) -> Outcome {
    Outcome::Done(Value::float(x))
}

/// The integer part (the sign of a zero result is not kept: every caller
/// converts to an Int). NaN, the infinities and every value
/// of 2^52 or more are returned as they are.
#[allow(clippy::arithmetic_side_effects)] // the exponent is 11 bits
fn trunc(x: f64) -> f64 {
    let bits = x.to_bits();
    let exponent = i64::try_from((bits >> FRACTION_BITS) & EXPONENT_MASK).unwrap_or(0) - 1023;
    if exponent >= i64::from(FRACTION_BITS) {
        return x;
    }
    if exponent < 0 {
        return 0.0;
    }
    let fraction = FRACTION_MASK
        .checked_shr(u32::try_from(exponent).unwrap_or(0))
        .unwrap_or(0);
    f64::from_bits(bits & !fraction)
}

fn floor(x: f64) -> f64 {
    let t = trunc(x);
    if x < t { t - 1.0 } else { t }
}

fn ceil(x: f64) -> f64 {
    let t = trunc(x);
    if x > t { t + 1.0 } else { t }
}

/// Halves away from zero, as C `round`. `x - t` is exact below 2^52, so the
/// largest value under 0.5 does not round up.
fn round(x: f64) -> f64 {
    let t = trunc(x);
    if (x - t).abs() >= 0.5 {
        t + if x < 0.0 { -1.0 } else { 1.0 }
    } else {
        t
    }
}

fn sqrt(x: f64) -> Outcome {
    if x < 0.0 {
        return Outcome::FailAtWithMessage(
            Code::RuntimeInvalidNumber,
            1,
            "Math.sqrt of a negative number",
        );
    }
    if x.is_nan() {
        return float(x);
    }
    float(libm::sqrt(x))
}

fn log(x: f64, compute: fn(f64) -> f64, message: &'static str) -> Outcome {
    if x < 0.0 {
        return Outcome::FailAtWithMessage(Code::RuntimeInvalidNumber, 1, message);
    }
    float(compute(x))
}

/// An Int from an integral `x`, or the error that C `float_value_to_int`
/// gives: NaN and the infinities are `RUNTIME-INVALID-NUMBER`, a value outside
/// Int is `RUNTIME-INTEGER-OVERFLOW`.
#[allow(clippy::cast_possible_truncation)] // the range is checked on the line before
fn to_int(x: f64, bang: bool) -> Outcome {
    if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&x) {
        let value = Value::int(x as i64);
        return if bang {
            Outcome::Done(value)
        } else {
            Value::try_result(true, value).map_or(crate::HEAP, Outcome::Done)
        };
    }
    let (code, message) = if x.is_finite() {
        (Code::RuntimeIntegerOverflow, crate::convert::INT_RANGE)
    } else {
        let message = if x.is_nan() {
            "cannot convert +nan.0 to Int"
        } else if x.is_sign_positive() {
            "cannot convert +inf.0 to Int"
        } else {
            "cannot convert -inf.0 to Int"
        };
        (Code::RuntimeInvalidNumber, message)
    };
    if bang {
        Outcome::FailAtWithMessage(code, 0, message)
    } else {
        Value::try_string(message).map_or(HEAP, |msg| Outcome::ErrorResult("number.range", msg))
    }
}

/// A NaN `x` is returned as it is; a NaN bound is no range.
fn clamp(x: f64, low: f64, high: f64) -> Outcome {
    if low.partial_cmp(&high).is_none_or(|order| order.is_gt()) {
        return Outcome::FailAtWithMessage(
            Code::RuntimeInvalidRange,
            0,
            "clamp needs min <= max, and no NaN bound",
        );
    }
    float(if x < low {
        low
    } else if x > high {
        high
    } else {
        x
    })
}

#[allow(clippy::cast_precision_loss)] // the round to nearest even is the rule
pub(crate) fn call(entry: Float, args: &[Value]) -> Outcome {
    let float_at = |i: usize| args.get(i).and_then(Value::as_float);
    if matches!(entry, Float::FromBits64) {
        let Some(bits) = args.first().and_then(Value::as_uint64) else {
            return WRONG;
        };
        let x = f64::from_bits(bits);
        return float(if x.is_nan() {
            f64::from_bits(CANONICAL_NAN64)
        } else {
            x
        });
    }
    match (entry, args.first().and_then(Value::as_int), float_at(0)) {
        (Float::FromInt, Some(n), _) => float(n as f64),
        (Float::ToBits64, _, Some(x)) => Outcome::Done(Value::uint64(if x.is_nan() {
            CANONICAL_NAN64
        } else {
            x.to_bits()
        })),
        (Float::ToIntBang, _, Some(x)) => to_int(x, true),
        (Float::ToInt, _, Some(x)) => to_int(x, false),
        (Float::Abs, _, Some(x)) => float(x.abs()),
        (Float::Floor, _, Some(x)) => to_int(floor(x), true),
        (Float::Ceil, _, Some(x)) => to_int(ceil(x), true),
        (Float::Round, _, Some(x)) => to_int(round(x), true),
        (Float::Sqrt, _, Some(x)) => sqrt(x),
        (Float::Exp, _, Some(x)) => float(libm::exp(x)),
        (Float::Log, _, Some(x)) => log(x, libm::log, "Math.log of a negative number"),
        (Float::Log10, _, Some(x)) => log(x, libm::log10, "Math.log10 of a negative number"),
        (Float::Sin, _, Some(x)) => float(libm::sin(x)),
        (Float::Cos, _, Some(x)) => float(libm::cos(x)),
        (Float::Clamp, _, Some(x)) => match (float_at(1), float_at(2)) {
            (Some(low), Some(high)) => clamp(x, low, high),
            _ => WRONG,
        },
        _ => WRONG,
    }
}
