//! `Bytes.*`, `String.bytes`, `String.from_bytes` and the `.bytes` of an
//! interpolation (`vm/bytes.c`, `vm/strings.c`). A Bytes is immutable: every
//! entry returns a new copy, or an argument when the result has its bytes.

use alloc::string::String;
use alloc::vec::Vec;

use micro_diag::Code;
use micro_value::{List, Map, Value};

use crate::convert::INT_RANGE;
use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Byt {
    FromList,
    ToA,
    Length,
    At,
    Slice,
    Take,
    Drop,
    Equal,
    Plus,
    Concat,
    /// `Bytes.concat` of a list literal, or `a + b + c`, with the parts in
    /// registers.
    Parts,
    Index,
    ToI,
    StringBytes,
    FromBytes,
    Interpolated,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Byt> {
    Some(match (key, arity) {
        ("Bytes.from_list", 1) => Byt::FromList,
        ("Bytes.to_a", 1) => Byt::ToA,
        ("Bytes.length", 1) => Byt::Length,
        ("Bytes.at", 2) => Byt::At,
        ("Bytes.slice", 3) => Byt::Slice,
        ("Bytes.take", 2) => Byt::Take,
        ("Bytes.drop", 2) => Byt::Drop,
        ("Bytes.equal", 2) => Byt::Equal,
        ("Bytes.plus", 2) => Byt::Plus,
        ("Bytes.concat", 1) => Byt::Concat,
        ("Bytes.concat.parts", 1..=8) => Byt::Parts,
        ("Bytes.index", 3) => Byt::Index,
        ("Bytes.to_i", 3) => Byt::ToI,
        ("String.bytes", 1) => Byt::StringBytes,
        ("String.from_bytes.bytes", 1) => Byt::FromBytes,
        ("String.interpolated.bytes", 1..=8) => Byt::Interpolated,
        _ => return None,
    })
}

/// The entries that charge by the size of their arguments and result.
pub(crate) fn sized(entry: Byt) -> bool {
    !matches!(
        entry,
        Byt::Length
            | Byt::At
            | Byt::Slice
            | Byt::Take
            | Byt::Drop
            | Byt::Equal
            | Byt::Index
            | Byt::ToI
    )
}

const BAD_INDEX: Outcome = Outcome::FailAtWithMessage(
    Code::RuntimeIndexOutOfRange,
    2,
    "byte index is out of range",
);
const BAD_COUNT: Outcome =
    Outcome::FailAtWithMessage(Code::RuntimeInvalidCount, 2, "count must be nonnegative");

/// The steps of work over `n` bytes (`AGC_COST_BYTES`).
fn byte_work(n: usize) -> usize {
    n / 64
}

fn done(data: Vec<u8>) -> Outcome {
    Value::try_owned_bytes(data).map_or(HEAP, Outcome::Done)
}

fn copied(data: &[u8]) -> Outcome {
    Value::try_bytes(data).map_or(HEAP, Outcome::Done)
}

fn error(kind: &'static str, message: &str) -> Outcome {
    Value::try_string(message).map_or(HEAP, |msg| Outcome::ErrorResult(kind, msg))
}

fn ok(value: Value) -> Outcome {
    Value::try_result(true, value).map_or(HEAP, Outcome::Done)
}

/// The bytes `[from, from + count)`: the argument itself when that is all of
/// it, else a copy charged by what it copies.
fn cut(whole: &Value, data: &[u8], from: usize, count: usize, units: &mut usize) -> Outcome {
    if count == data.len() {
        return Outcome::Done(whole.clone());
    }
    *units = units.saturating_add(byte_work(count));
    from.checked_add(count)
        .and_then(|end| data.get(from..end))
        .map_or(WRONG, copied)
}

/// The range of `slice` and `to_i`, which must lie inside the bytes.
fn range(what: &str, data: &[u8], start: i64, length: i64) -> Result<(usize, usize), Outcome> {
    let from = usize::try_from(start).ok().filter(|s| *s <= data.len());
    let count = usize::try_from(length).ok();
    match (from, count) {
        (Some(from), Some(count)) if count <= data.len().saturating_sub(from) => Ok((from, count)),
        _ => {
            let mut text = String::new();
            if text.try_reserve(80).is_err() {
                return Err(HEAP);
            }
            let written = core::fmt::write(
                &mut text,
                format_args!(
                    "{what} {start},{length} is outside bytes of length {}",
                    data.len()
                ),
            );
            if written.is_err() {
                return Err(WRONG);
            }
            Err(Outcome::FailAtWithText(
                Code::RuntimeIndexOutOfRange,
                0,
                text,
            ))
        }
    }
}

/// The count of `take` and `drop`, clamped to the length.
fn clamped(count: i64, len: usize) -> Option<usize> {
    if count < 0 {
        return None;
    }
    Some(usize::try_from(count).map_or(len, |n| n.min(len)))
}

#[allow(
    clippy::disallowed_methods,
    reason = "capacity for every item reserved first"
)]
fn from_list(items: &List) -> Outcome {
    let mut data = Vec::new();
    if data.try_reserve_exact(items.len()).is_err() {
        return HEAP;
    }
    for (k, item) in items.iter().enumerate() {
        let Some(x) = item.as_int() else {
            return WRONG;
        };
        let Ok(byte) = u8::try_from(x) else {
            let mut text = String::new();
            if text.try_reserve(64).is_err() {
                return HEAP;
            }
            if core::fmt::write(
                &mut text,
                format_args!("item {k} is {x}, not a byte (0 to 255)"),
            )
            .is_err()
            {
                return WRONG;
            }
            return Value::try_owned_string(text)
                .map_or(HEAP, |msg| Outcome::ErrorResult("argument", msg));
        };
        data.push(byte);
    }
    done(data).and_ok()
}

fn to_a(data: &[u8]) -> Outcome {
    List::try_build(data.len(), data.iter().map(|b| Value::int(i64::from(*b))))
        .and_then(Value::try_list)
        .map_or(HEAP, Outcome::Done)
}

/// The parts joined in one copy; a single part with bytes is returned as it
/// is, and no part with bytes gives the empty value.
fn join<'a>(parts: impl Iterator<Item = &'a Value> + Clone) -> Outcome {
    let mut total = 0usize;
    let mut filled = 0usize;
    let mut last = None;
    for part in parts.clone() {
        let Some(data) = part.as_bytes() else {
            return WRONG;
        };
        if !data.is_empty() {
            total = total.saturating_add(data.len());
            filled = filled.saturating_add(1);
            last = Some(part);
        }
    }
    match (filled, last) {
        (0, _) => copied(&[]),
        (1, Some(part)) => Outcome::Done(part.clone()),
        _ => {
            let mut joined = Vec::new();
            if joined.try_reserve_exact(total).is_err() {
                return HEAP;
            }
            for part in parts {
                joined.extend_from_slice(part.as_bytes().unwrap_or_default());
            }
            done(joined)
        }
    }
}

fn index(data: &[u8], byte: i64, from: i64) -> (Outcome, usize) {
    let len = i64::try_from(data.len()).unwrap_or(i64::MAX);
    let from = if from < 0 {
        from.saturating_add(len)
    } else {
        from
    };
    let (Ok(byte), Ok(from)) = (u8::try_from(byte), usize::try_from(from)) else {
        return (Outcome::Optional(None), 0);
    };
    let Some(rest) = data.get(from..) else {
        return (Outcome::Optional(None), 0);
    };
    match rest.iter().position(|b| *b == byte) {
        Some(at) => {
            let found = i64::try_from(from.saturating_add(at)).unwrap_or(i64::MAX);
            (
                Outcome::Optional(Some(Value::int(found))),
                byte_work(at.saturating_add(1)),
            )
        }
        None => (Outcome::Optional(None), byte_work(rest.len())),
    }
}

/// `[+-]digits`, as `String#to_i` reads a String.
fn to_i(digits: &[u8]) -> Outcome {
    let unsigned = digits
        .strip_prefix(b"+")
        .or_else(|| digits.strip_prefix(b"-"))
        .unwrap_or(digits);
    if unsigned.is_empty() || !unsigned.iter().all(u8::is_ascii_digit) {
        return error("number.parse", "the bytes are not a decimal Int");
    }
    match core::str::from_utf8(digits)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
    {
        Some(n) => ok(Value::int(n)),
        None => error("number.range", INT_RANGE),
    }
}

/// The text of `data` in a Result, or the error of invalid UTF-8.
pub fn from_utf8(data: &[u8]) -> Outcome {
    match core::str::from_utf8(data) {
        Ok(text) => Value::try_string(text).map_or(HEAP, ok),
        Err(e) => utf8_error(e.valid_up_to()),
    }
}

/// The `text.encoding` error of invalid UTF-8, as upstream 0.46.0 makes it
/// (`agc_utf8_error`): the message names the first bad byte and
/// `details["byte"]` holds it, so the valid prefix decodes with
/// `data.slice(0, n)`.
fn utf8_error(at: usize) -> Outcome {
    const PREFIX: &str = "invalid UTF-8 at byte ";
    let mut text = String::new();
    if text.try_reserve(PREFIX.len().saturating_add(20)).is_err()
        || core::fmt::write(&mut text, format_args!("{PREFIX}{at}")).is_err()
    {
        return HEAP;
    }
    let digits = text.get(PREFIX.len()..).unwrap_or_default();
    let message = match Value::try_string(&text) {
        Ok(value) => value,
        Err(_) => return HEAP,
    };
    let key = match Value::try_string("byte") {
        Ok(value) => value,
        Err(_) => return HEAP,
    };
    let value = match Value::try_string(digits) {
        Ok(value) => value,
        Err(_) => return HEAP,
    };
    let map = match Map::try_build([(key, value)].into_iter()) {
        Ok(map) => map,
        Err(_) => return HEAP,
    };
    let details = match Value::try_map(map) {
        Ok(value) => value,
        Err(_) => return HEAP,
    };
    Outcome::ErrorResultWithDetails("text.encoding", message, details)
}

/// The texts of the parts first, then one copy of their total, as C does.
fn interpolated(parts: &[Value], units: &mut usize) -> Outcome {
    let mut printed: [String; 8] = Default::default();
    if parts.len() > printed.len() {
        return WRONG;
    }
    let mut total = 0usize;
    for (part, slot) in parts.iter().zip(printed.iter_mut()) {
        if part.as_str().is_none() {
            match crate::stdio::text_of(part, units) {
                Ok(text) => *slot = text,
                Err(outcome) => return outcome,
            }
            *units = units.saturating_add(part.text_units(false, slot.len()));
        }
        let len = part.as_str().map_or(slot.len(), str::len);
        let Some(sum) = total.checked_add(len) else {
            return HEAP;
        };
        total = sum;
    }
    let mut joined = Vec::new();
    if joined.try_reserve_exact(total).is_err() {
        return HEAP;
    }
    for (part, slot) in parts.iter().zip(printed.iter()) {
        joined.extend_from_slice(part.as_str().unwrap_or(slot).as_bytes());
    }
    done(joined)
}

trait AndOk {
    fn and_ok(self) -> Outcome;
}

impl AndOk for Outcome {
    /// A done value as `ok(value)`.
    fn and_ok(self) -> Outcome {
        match self {
            Outcome::Done(value) => ok(value),
            other => other,
        }
    }
}

pub(crate) fn call(entry: Byt, args: &[Value], units: &mut usize) -> Outcome {
    let bytes = |k: usize| args.get(k).and_then(Value::as_bytes);
    let int = |k: usize| args.get(k).and_then(Value::as_int);
    match entry {
        Byt::FromList => args
            .first()
            .and_then(Value::as_list)
            .map_or(WRONG, from_list),
        Byt::ToA => bytes(0).map_or(WRONG, to_a),
        Byt::Length => bytes(0).map_or(WRONG, |data| {
            Outcome::Done(Value::int(i64::try_from(data.len()).unwrap_or(i64::MAX)))
        }),
        Byt::At => match (bytes(0), int(1)) {
            (Some(data), Some(i)) => usize::try_from(i)
                .ok()
                .and_then(|i| data.get(i))
                .map_or(BAD_INDEX, |b| Outcome::Done(Value::int(i64::from(*b)))),
            _ => WRONG,
        },
        Byt::Slice => match (args.first(), bytes(0), int(1), int(2)) {
            (Some(whole), Some(data), Some(start), Some(length)) => {
                match range("slice", data, start, length) {
                    Ok((from, count)) => cut(whole, data, from, count, units),
                    Err(outcome) => outcome,
                }
            }
            _ => WRONG,
        },
        Byt::Take | Byt::Drop => match (args.first(), bytes(0), int(1)) {
            (Some(whole), Some(data), Some(count)) => match clamped(count, data.len()) {
                None => BAD_COUNT,
                Some(k) if entry == Byt::Take => cut(whole, data, 0, k, units),
                Some(k) => cut(whole, data, k, data.len().saturating_sub(k), units),
            },
            _ => WRONG,
        },
        Byt::Equal => match (bytes(0), bytes(1)) {
            (Some(a), Some(b)) => {
                if a.len() == b.len() && !core::ptr::eq(a.as_ptr(), b.as_ptr()) {
                    *units = units.saturating_add(byte_work(a.len()));
                }
                Outcome::Done(Value::bool(a == b))
            }
            _ => WRONG,
        },
        Byt::Plus | Byt::Parts => join(args.iter()),
        Byt::Concat => args
            .first()
            .and_then(Value::as_list)
            .map_or(WRONG, |parts| join(parts.iter())),
        Byt::Index => match (bytes(0), int(1), int(2)) {
            (Some(data), Some(byte), Some(from)) => {
                let (outcome, work) = index(data, byte, from);
                *units = units.saturating_add(work);
                outcome
            }
            _ => WRONG,
        },
        Byt::ToI => match (bytes(0), int(1), int(2)) {
            (Some(data), Some(start), Some(length)) => match range("to_i", data, start, length) {
                Ok((from, count)) => {
                    *units = units.saturating_add(byte_work(count));
                    data.get(from..from.saturating_add(count))
                        .map_or(WRONG, to_i)
                }
                Err(outcome) => outcome,
            },
            _ => WRONG,
        },
        Byt::StringBytes => args
            .first()
            .and_then(Value::as_str)
            .map_or(WRONG, |text| copied(text.as_bytes())),
        Byt::FromBytes => bytes(0).map_or(WRONG, from_utf8),
        Byt::Interpolated => interpolated(args, units),
    }
}
