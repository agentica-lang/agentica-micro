//! `String.*` of the profile (§18.5.1), with the errors of `vm/strings.c`.
//! A String counts and indexes by character (`length`, `at`, `slice`,
//! `code`, `reverse`); `bytesize` counts its UTF-8 bytes, and `compare` orders
//! by them, which is the order of the code points. `upcase` and `downcase` map
//! with the Unicode tables of the toolchain, which are checked against Python's
//! `str` (`text.tsv`) and, locally, the pinned C binary: final sigma and the
//! multi-character mappings included. `from_int` and `from_float` give the text
//! form that `puts` and `#{}` print.

use alloc::string::String;
use core::cmp::Ordering;
use core::fmt::Write;

use micro_diag::Code;
use micro_value::{List, Value};

use crate::{HEAP, Outcome, WRONG, convert};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Str {
    FromInt,
    FromFloat,
    Length,
    Bytesize,
    Slice,
    At,
    Compare,
    Reverse,
    Code,
    FromCode,
    Contains,
    IndexOf,
    StartsWith,
    EndsWith,
    Upcase,
    Downcase,
    Trim,
    ToInt,
    ToIntBang,
    ToFloat,
    ToFloatBang,
    Multiply,
    Replace,
    Split,
    Join,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Str> {
    Some(match (key, arity) {
        ("String.from_int", 1) => Str::FromInt,
        ("String.from_float", 1) => Str::FromFloat,
        ("String.length", 1) => Str::Length,
        ("String.bytesize", 1) => Str::Bytesize,
        ("String.slice", 3) => Str::Slice,
        ("String.at", 2) => Str::At,
        ("String.compare", 2) => Str::Compare,
        ("String.reverse", 1) => Str::Reverse,
        ("String.code", 1) => Str::Code,
        ("String.from_code", 1) => Str::FromCode,
        ("String.contains?", 2) => Str::Contains,
        ("String.index_of.optional", 2) => Str::IndexOf,
        ("String.starts_with?", 2) => Str::StartsWith,
        ("String.ends_with?", 2) => Str::EndsWith,
        ("String.upcase", 1) => Str::Upcase,
        ("String.downcase", 1) => Str::Downcase,
        ("String.trim", 1) => Str::Trim,
        ("String.to_int", 1) => Str::ToInt,
        ("String.to_int!", 1) => Str::ToIntBang,
        ("String.to_float", 1) => Str::ToFloat,
        ("String.to_float!", 1) => Str::ToFloatBang,
        ("String.multiply", 2) => Str::Multiply,
        ("String.replace", 3) => Str::Replace,
        ("String.split", 2) => Str::Split,
        ("String.join", 2) => Str::Join,
        _ => return None,
    })
}

/// An argument error is reported at the span of the argument, which follows
/// the span of the call: the second argument is two on, a lone one is one on.
/// A slice is reported at the call.
const BAD_INDEX: Outcome = Outcome::FailAtWithMessage(
    Code::RuntimeIndexOutOfRange,
    2,
    "string index is out of range",
);

fn count(n: usize) -> Value {
    Value::int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn text(s: &str) -> Outcome {
    Value::try_string(s).map_or(HEAP, Outcome::Done)
}

fn order(o: Ordering) -> Value {
    Value::int(match o {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    })
}

/// What `trim` removes: ASCII space, tab, newline, form feed and return, but
/// not a vertical tab nor any Unicode space.
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')
}

fn char_text(c: char) -> Outcome {
    text(c.encode_utf8(&mut [0; 4]))
}

/// One walk: the byte offsets of the characters and then the end of the
/// string, so the offset of character `start` and of `start + length` are two
/// `nth` calls, and a slice past the end runs the iterator out.
fn slice(s: &str, start: i64, length: i64) -> Outcome {
    let bad_slice = || {
        let mut message = String::new();
        if message.try_reserve_exact(128).is_err() {
            return HEAP;
        }
        let len = s.chars().count();
        let _ = write!(
            message,
            "slice {start},{length} is outside a string of length {len}"
        );
        Outcome::FailAtWithText(Code::RuntimeIndexOutOfRange, 0, message)
    };
    let (Ok(start), Ok(length)) = (usize::try_from(start), usize::try_from(length)) else {
        return bad_slice();
    };
    let mut offsets = s
        .char_indices()
        .map(|(at, _)| at)
        .chain(core::iter::once(s.len()));
    let Some(from) = offsets.nth(start) else {
        return bad_slice();
    };
    let to = match length.checked_sub(1) {
        None => from,
        Some(more) => match offsets.nth(more) {
            Some(to) => to,
            None => return bad_slice(),
        },
    };
    s.get(from..to).map_or(WRONG, text)
}

fn at(s: &str, index: i64) -> Outcome {
    usize::try_from(index)
        .ok()
        .and_then(|n| s.chars().nth(n))
        .map_or(BAD_INDEX, char_text)
}

/// The text of `s` with `map` applied to each character, in one exact
/// reservation: a failed one is `RUNTIME-HEAP-LIMIT`, not an abort.
#[allow(
    clippy::disallowed_methods,
    reason = "capacity covers the UTF-8 bytes of the mapping"
)]
fn mapped<I: Iterator<Item = char>>(s: &str, map: fn(char) -> I) -> Outcome {
    let size: usize = s.chars().flat_map(map).map(char::len_utf8).sum();
    let mut out = String::new();
    if out.try_reserve_exact(size).is_err() {
        return HEAP;
    }
    out.extend(s.chars().flat_map(map));
    convert::text(out)
}

fn upcase(s: &str) -> Outcome {
    mapped(s, char::to_uppercase)
}

/// A capital sigma maps by the characters around it (final sigma). Its
/// result has the exact same byte length as the char-wise lowercase mapping
/// (sigma and final sigma take two bytes each), so we reserve `size` once and
/// write into it directly.
#[allow(
    clippy::disallowed_methods,
    reason = "capacity covers the lowercase mapping including final sigma"
)]
fn downcase(s: &str) -> Outcome {
    if !s.contains('\u{3a3}') {
        return mapped(s, char::to_lowercase);
    }
    let size: usize = s
        .chars()
        .flat_map(char::to_lowercase)
        .map(char::len_utf8)
        .sum();
    let mut out = String::new();
    if out.try_reserve_exact(size).is_err() {
        return HEAP;
    }
    for (at, c) in s.char_indices() {
        if c == '\u{3a3}' && crate::case_ignorable::is_final_sigma(s, at) {
            out.push('\u{3c2}');
        } else {
            out.extend(c.to_lowercase());
        }
    }
    convert::text(out)
}

#[allow(
    clippy::disallowed_methods,
    reason = "reversal preserves the byte length reserved above"
)]
fn reverse(s: &str) -> Outcome {
    let mut out = String::new();
    if out.try_reserve_exact(s.len()).is_err() {
        return HEAP;
    }
    out.extend(s.chars().rev());
    convert::text(out)
}

fn code(s: &str) -> Outcome {
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Outcome::Done(Value::int(i64::from(u32::from(c)))),
        _ => Outcome::FailAtWithMessage(
            Code::RuntimeInvalidCharacter,
            1,
            "String.code needs exactly one character",
        ),
    }
}

fn from_code(n: i64) -> Outcome {
    u32::try_from(n).ok().and_then(char::from_u32).map_or(
        Outcome::FailAtWithMessage(
            Code::RuntimeInvalidCharacter,
            1,
            "not a Unicode scalar value",
        ),
        char_text,
    )
}

fn list_of(size: usize, items: impl Iterator<Item = Value>) -> Outcome {
    List::try_build(size, items)
        .and_then(Value::try_list)
        .map_or(HEAP, Outcome::Done)
}

#[allow(
    clippy::disallowed_methods,
    reason = "capacity reserves one entry per piece"
)]
fn split_into(
    count: usize,
    pieces: impl Iterator<Item = Result<Value, alloc::collections::TryReserveError>>,
) -> Outcome {
    let mut items = alloc::vec::Vec::new();
    if items.try_reserve_exact(count).is_err() {
        return HEAP;
    }
    for piece in pieces {
        let Ok(value) = piece else {
            return HEAP;
        };
        items.push(value);
    }
    list_of(items.len(), items.into_iter())
}

/// The pieces between the matches of `sep`, or each character for an empty
/// `sep`; a text with no match is the list of itself. The list is sized
/// first, so a heap that cannot hold it is `RUNTIME-HEAP-LIMIT`.
fn split(whole: &Value, s: &str, sep: &str) -> Outcome {
    if sep.is_empty() {
        let chars = s
            .chars()
            .map(|c| Value::try_string(c.encode_utf8(&mut [0; 4])));
        return split_into(s.chars().count(), chars);
    }
    match s.matches(sep).count() {
        0 => list_of(1, core::iter::once(whole.clone())),
        found => split_into(found.saturating_add(1), s.split(sep).map(Value::try_string)),
    }
}

/// The parts one after the other with `sep` between; the size is summed first
/// (a sum that overflows cannot be held either).
fn join(parts: &List, sep: &str) -> Outcome {
    let mut size = parts.len().saturating_sub(1).checked_mul(sep.len());
    for part in parts.iter() {
        let Some(part) = part.as_str() else {
            return WRONG;
        };
        size = size.and_then(|so_far| so_far.checked_add(part.len()));
    }
    let mut out = String::new();
    if size.is_none_or(|size| out.try_reserve_exact(size).is_err()) {
        return HEAP;
    }
    for (k, part) in parts.iter().enumerate() {
        if k > 0 {
            out.push_str(sep);
        }
        out.push_str(part.as_str().unwrap_or_default());
    }
    convert::text(out)
}

fn write_number_text(value: &Value) -> Outcome {
    struct StackBuf {
        buf: [u8; 64],
        len: usize,
    }
    impl core::fmt::Write for StackBuf {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let end = self.len.checked_add(s.len()).ok_or(core::fmt::Error)?;
            let dst = self.buf.get_mut(self.len..end).ok_or(core::fmt::Error)?;
            dst.copy_from_slice(s.as_bytes());
            self.len = end;
            Ok(())
        }
    }
    let mut out = StackBuf {
        buf: [0; 64],
        len: 0,
    };
    if value.write_text(&mut out).is_err() {
        return HEAP;
    }
    let text = out
        .buf
        .get(..out.len)
        .and_then(|b| core::str::from_utf8(b).ok())
        .unwrap_or("");
    Value::try_string(text).map_or(HEAP, Outcome::Done)
}

fn run(entry: Str, args: &[Value]) -> Option<Outcome> {
    Some(match (entry, args) {
        (Str::FromInt, [n]) => {
            n.as_int()?;
            write_number_text(n)
        }
        (Str::FromFloat, [x]) => {
            x.as_float()?;
            write_number_text(x)
        }
        (Str::Length, [s]) => Outcome::Done(count(s.as_str()?.chars().count())),
        (Str::Bytesize, [s]) => Outcome::Done(count(s.as_str()?.len())),
        (Str::Reverse, [s]) => reverse(s.as_str()?),
        (Str::Upcase, [s]) => upcase(s.as_str()?),
        (Str::Downcase, [s]) => downcase(s.as_str()?),
        (Str::Trim, [s]) => text(s.as_str()?.trim_matches(is_blank)),
        (Str::ToInt, [s]) => convert::to_int(s.as_str()?, false),
        (Str::ToIntBang, [s]) => convert::to_int(s.as_str()?, true),
        (Str::ToFloat, [s]) => convert::to_float(s.as_str()?, false),
        (Str::ToFloatBang, [s]) => convert::to_float(s.as_str()?, true),
        (Str::Multiply, [s, n]) => convert::multiply(s, s.as_str()?, n.as_int()?),
        (Str::Replace, [s, from, to]) => {
            convert::replace(s, s.as_str()?, from.as_str()?, to.as_str()?)
        }
        (Str::Split, [s, sep]) => split(s, s.as_str()?, sep.as_str()?),
        (Str::Join, [parts, sep]) => join(parts.as_list()?, sep.as_str()?),
        (Str::Code, [s]) => code(s.as_str()?),
        (Str::FromCode, [n]) => from_code(n.as_int()?),
        (Str::At, [s, i]) => at(s.as_str()?, i.as_int()?),
        (Str::Slice, [s, start, length]) => slice(s.as_str()?, start.as_int()?, length.as_int()?),
        (Str::Compare, [a, b]) => Outcome::Done(order(a.as_str()?.cmp(b.as_str()?))),
        (Str::IndexOf, [a, b]) => {
            let (s, part) = (a.as_str()?, b.as_str()?);
            let before = s.find(part).and_then(|at| s.get(..at));
            Outcome::Optional(before.map(|text| count(text.chars().count())))
        }
        (Str::Contains, [a, b]) => Outcome::Done(Value::bool(a.as_str()?.contains(b.as_str()?))),
        (Str::StartsWith, [a, b]) => {
            Outcome::Done(Value::bool(a.as_str()?.starts_with(b.as_str()?)))
        }
        (Str::EndsWith, [a, b]) => Outcome::Done(Value::bool(a.as_str()?.ends_with(b.as_str()?))),
        _ => return None,
    })
}

pub(crate) fn call(entry: Str, args: &[Value]) -> Outcome {
    run(entry, args).unwrap_or(WRONG)
}
