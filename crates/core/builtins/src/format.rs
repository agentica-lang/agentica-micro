//! `Format.int`, `Format.float` and `Format.text`: the conversions that
//! `format(...)` lowers to (`vm/strings.c`). The bytecode may come from
//! anywhere, so each number is checked again. The text is built in a buffer
//! of the exact size, reserved first (`RUNTIME-HEAP-LIMIT` when the heap
//! cannot hold it).

use alloc::string::String;
use core::fmt::{self, Write};

use micro_diag::Code;
use micro_value::Value;

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    Int,
    Float,
    Text,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Fmt> {
    Some(match (key, arity) {
        ("Format.int", 3) => Fmt::Int,
        ("Format.float", 4) => Fmt::Float,
        ("Format.text", 3) => Fmt::Text,
        _ => return None,
    })
}

const MAX_WIDTH: i64 = 1000;
const MAX_PRECISION: i64 = 50;
const LEFT: i64 = 1;
const ZERO: i64 = 2;
const HEX: i64 = 4;
const FLAGS: i64 = 7;

/// A sign, the 309 digits of the largest Float, the point and 50 digits.
const FLOAT_MAX_BYTES: usize = 400;

/// The numbers of a conversion are `args[at]`, reported at the span of the
/// argument: `at` spans after the call.
fn number(args: &[Value], at: usize, max: i64) -> Result<i64, Outcome> {
    let n = args.get(at).and_then(Value::as_int).ok_or(WRONG)?;
    if (0..=max).contains(&n) {
        return Ok(n);
    }
    Err(Outcome::FailAtWithMessage(
        Code::RuntimeInvalidCount,
        u32::try_from(at.saturating_add(1)).unwrap_or(u32::MAX),
        "a format width, precision or flag is out of range",
    ))
}

/// A fixed buffer for the text of a number, so a conversion allocates once,
/// for the result.
struct Digits {
    bytes: [u8; FLOAT_MAX_BYTES],
    len: usize,
}

impl Digits {
    fn new() -> Self {
        Self {
            bytes: [0; FLOAT_MAX_BYTES],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or_default()
    }
}

impl Write for Digits {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len.checked_add(s.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// `text` padded to `width` characters: spaces on the right with `LEFT`, zeros
/// after the first `sign` bytes with `ZERO`, else spaces on the left.
#[allow(
    clippy::disallowed_methods,
    reason = "capacity covers text and ASCII padding"
)]
fn padded(text: &str, chars: usize, width: i64, flags: i64, sign: usize) -> Outcome {
    let pad = usize::try_from(width).unwrap_or(0).saturating_sub(chars);
    let mut out = String::new();
    if out
        .try_reserve_exact(text.len().saturating_add(pad))
        .is_err()
    {
        return HEAP;
    }
    let fill = |out: &mut String, c: char| out.extend(core::iter::repeat_n(c, pad));
    if flags & LEFT != 0 {
        out.push_str(text);
        fill(&mut out, ' ');
    } else if flags & ZERO != 0 {
        let Some((head, tail)) = text.split_at_checked(sign) else {
            return WRONG;
        };
        out.push_str(head);
        fill(&mut out, '0');
        out.push_str(tail);
    } else {
        fill(&mut out, ' ');
        out.push_str(text);
    }
    Value::try_owned_string(out).map_or(HEAP, Outcome::Done)
}

/// A negative number is `-` and the digits of its magnitude, in hex too.
fn int(args: &[Value]) -> Result<Outcome, Outcome> {
    let n = args.first().and_then(Value::as_int).ok_or(WRONG)?;
    let width = number(args, 1, MAX_WIDTH)?;
    let flags = number(args, 2, FLAGS)?;
    let mut digits = Digits::new();
    let sign = if n < 0 { "-" } else { "" };
    let magnitude = n.unsigned_abs();
    let written = if flags & HEX != 0 {
        write!(digits, "{sign}{magnitude:x}")
    } else {
        write!(digits, "{sign}{magnitude}")
    };
    written.map_err(|_| WRONG)?;
    let text = digits.as_str();
    Ok(padded(text, text.len(), width, flags, sign.len()))
}

/// Fixed point with `precision` digits, rounded from the exact binary value as
/// C's `%.*f`; `NaN`, `Inf` and `-Inf` are padded with spaces only.
fn float(args: &[Value]) -> Result<Outcome, Outcome> {
    let x = args.first().and_then(Value::as_float).ok_or(WRONG)?;
    let precision = number(args, 1, MAX_PRECISION)?;
    let width = number(args, 2, MAX_WIDTH)?;
    let mut flags = number(args, 3, FLAGS)?;
    let mut digits = Digits::new();
    let written = if x.is_nan() {
        flags &= !ZERO;
        digits.write_str("NaN")
    } else if x.is_infinite() {
        flags &= !ZERO;
        digits.write_str(if x > 0.0 { "Inf" } else { "-Inf" })
    } else {
        write!(
            digits,
            "{x:.precision$}",
            precision = usize::try_from(precision).unwrap_or(0)
        )
    };
    written.map_err(|_| WRONG)?;
    let text = digits.as_str();
    let sign = usize::from(text.starts_with('-'));
    Ok(padded(text, text.len(), width, flags, sign))
}

/// The text padded with spaces; the width counts characters, as
/// `String.length` does, and a text that is wide enough is returned as it is.
fn text(args: &[Value]) -> Result<Outcome, Outcome> {
    let whole = args.first().ok_or(WRONG)?;
    let s = whole.as_str().ok_or(WRONG)?;
    let width = number(args, 1, MAX_WIDTH)?;
    let flags = number(args, 2, FLAGS)?;
    let chars = s.chars().count();
    if usize::try_from(width).is_ok_and(|w| w <= chars) {
        return Ok(Outcome::Done(whole.clone()));
    }
    Ok(padded(s, chars, width, flags & LEFT, 0))
}

pub(crate) fn call(entry: Fmt, args: &[Value]) -> Outcome {
    match entry {
        Fmt::Int => int(args),
        Fmt::Float => float(args),
        Fmt::Text => text(args),
    }
    .unwrap_or_else(|outcome| outcome)
}
