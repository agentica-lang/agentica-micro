//! `String.to_int!`, `to_float!`, `multiply` and `replace`, with the grammar
//! and the limits of `vm/strings.c`. A result is sized first and reserved
//! with `try_reserve_exact`, so a heap that cannot hold it is
//! `RUNTIME-HEAP-LIMIT`, not an abort.

use alloc::string::String;
use alloc::vec::Vec;

use micro_diag::Code;
use micro_value::{Value, write_quoted};

use crate::{HEAP, Outcome, WRONG};

const REPEAT_TOO_LONG: Outcome = Outcome::FailAtWithMessage(
    Code::RuntimeInvalidCount,
    2,
    "the repeated string would be over 268435456 bytes",
);
pub(crate) const INT_RANGE: &str = "Int result is outside the 64-bit range";
/// The count is the second argument, two spans after the call.
const BAD_COUNT: Outcome =
    Outcome::FailAtWithMessage(Code::RuntimeInvalidCount, 2, "count must be nonnegative");

/// The longest result of `multiply`.
const REPEAT_MAX_BYTES: usize = 256 * 1024 * 1024;

pub(crate) fn text(s: String) -> Outcome {
    Value::try_owned_string(s).map_or(HEAP, Outcome::Done)
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn unsigned(s: &str) -> &str {
    s.strip_prefix(['+', '-']).unwrap_or(s)
}

/// `[+-]digits`, ASCII only: no space, no underscore, no base prefix.
pub(crate) fn to_int(s: &str, bang: bool) -> Outcome {
    if !digits(unsigned(s)) {
        return invalid_number(s, " to Int", bang);
    }
    match s.parse::<i64>() {
        Ok(n) if bang => Outcome::Done(Value::int(n)),
        Ok(n) => Value::try_result(true, Value::int(n)).map_or(HEAP, Outcome::Done),
        Err(_) if bang => Outcome::FailAt(Code::RuntimeIntegerOverflow, 0),
        Err(_) => Value::try_string(INT_RANGE)
            .map_or(HEAP, |msg| Outcome::ErrorResult("number.range", msg)),
    }
}

fn invalid_number(s: &str, suffix: &str, bang: bool) -> Outcome {
    let prefix = "cannot convert ";
    let mut message = String::new();
    let capacity = s
        .len()
        .saturating_mul(6)
        .saturating_add(prefix.len())
        .saturating_add(suffix.len())
        .saturating_add(2);
    if message.try_reserve_exact(capacity).is_err() {
        return HEAP;
    }
    message.push_str(prefix);
    if write_quoted(&mut message, s).is_err() {
        return WRONG;
    }
    message.push_str(suffix);
    if bang {
        Outcome::FailAtWithText(Code::RuntimeInvalidNumber, 0, message)
    } else {
        Value::try_owned_string(message)
            .map_or(HEAP, |value| Outcome::ErrorResult("number.parse", value))
    }
}

/// `[+-]digits[.digits][(e|E)[+-]digits]`, or one of the three texts a Float
/// prints for an infinity and NaN. Whether the text has neither a point nor an
/// exponent is `Some(true)`.
fn float_grammar(s: &str) -> Option<bool> {
    let (mantissa, exponent) = match unsigned(s).split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned(s), None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let ok = digits(whole)
        && fraction.is_none_or(digits)
        && exponent.is_none_or(|e| digits(unsigned(e)));
    ok.then_some(fraction.is_none() && exponent.is_none())
}

pub(crate) fn to_float(s: &str, bang: bool) -> Outcome {
    let x = match s {
        "+inf.0" => f64::INFINITY,
        "-inf.0" => f64::NEG_INFINITY,
        "+nan.0" => f64::NAN,
        _ => {
            let Some(integer) = float_grammar(s) else {
                return invalid_number(s, " to Float", bang);
            };
            let Ok(x) = s.parse::<f64>() else {
                return invalid_number(s, " to Float", bang);
            };
            if integer && x == 0.0 { 0.0 } else { x }
        }
    };
    let value = Value::float(x);
    if bang {
        Outcome::Done(value)
    } else {
        Value::try_result(true, value).map_or(HEAP, Outcome::Done)
    }
}

pub(crate) fn multiply(whole: &Value, s: &str, count: i64) -> Outcome {
    if count < 0 {
        return BAD_COUNT;
    }
    if count == 0 || s.is_empty() {
        return text(String::new());
    }
    if count == 1 {
        return Outcome::Done(whole.clone());
    }
    let Ok(count) = usize::try_from(count) else {
        return REPEAT_TOO_LONG;
    };
    if REPEAT_MAX_BYTES
        .checked_div(s.len())
        .is_none_or(|room| count > room)
    {
        return REPEAT_TOO_LONG;
    }
    let Some(size) = s.len().checked_mul(count) else {
        return REPEAT_TOO_LONG;
    };
    let mut out: Vec<u8> = Vec::new();
    if out.try_reserve_exact(size).is_err() {
        return HEAP;
    }
    out.extend_from_slice(s.as_bytes());
    while out.len() < size {
        let step = out.len().min(size.saturating_sub(out.len()));
        out.extend_from_within(..step);
    }
    String::from_utf8(out).map_or(WRONG, text)
}

/// Every non-overlapping match of `from` becomes `to`; an empty `from` matches
/// before each character and at the end.
pub(crate) fn replace(whole: &Value, s: &str, from: &str, to: &str) -> Outcome {
    let matches = s.matches(from).count();
    if matches == 0 {
        return Outcome::Done(whole.clone());
    }
    let size = matches
        .checked_mul(from.len())
        .and_then(|removed| s.len().checked_sub(removed))
        .zip(matches.checked_mul(to.len()))
        .and_then(|(kept, added)| kept.checked_add(added));
    let mut out = String::new();
    if size.is_none_or(|size| out.try_reserve_exact(size).is_err()) {
        return HEAP;
    }
    let mut last = 0;
    for (at, found) in s.match_indices(from) {
        let Some(before) = s.get(last..at) else {
            return WRONG;
        };
        out.push_str(before);
        out.push_str(to);
        last = at.saturating_add(found.len());
    }
    let Some(rest) = s.get(last..) else {
        return WRONG;
    };
    out.push_str(rest);
    text(out)
}
