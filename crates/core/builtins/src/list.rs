//! `List.*` of the profile that call no block (`vm/builtins.c`, `vm/list.c`).
//! The block entries wait for later phases. A list is immutable: every entry
//! returns a new list that shares what it can.

use micro_diag::Code;
use micro_value::{List, Value};

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lst {
    Concat,
    Size,
    Append,
    At,
    Set,
    Repeat,
    Take,
    Drop,
    Reverse,
    Sort,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Lst> {
    Some(match (key, arity) {
        ("List.concat", 2) => Lst::Concat,
        ("List.size", 1) => Lst::Size,
        ("List.append", 2) => Lst::Append,
        ("List.at", 2) => Lst::At,
        ("List.set", 3) => Lst::Set,
        ("List.repeat", 2) => Lst::Repeat,
        ("List.take", 2) => Lst::Take,
        ("List.drop", 2) => Lst::Drop,
        ("List.reverse", 1) => Lst::Reverse,
        ("List.sort", 1) => Lst::Sort,
        _ => return None,
    })
}

/// The most items `List.repeat` makes (`AGC_MAX_LIST_COUNT`).
pub(crate) const MAX_COUNT: usize = 1 << 20;

/// An argument error is reported at the span of the argument, which follows
/// the span of the call: the second argument is two on.
const BAD_INDEX: Outcome = Outcome::FailAtWithMessage(
    Code::RuntimeIndexOutOfRange,
    2,
    "list index is out of range",
);
const BAD_COUNT: Outcome =
    Outcome::FailAtWithMessage(Code::RuntimeInvalidCount, 2, "count must be nonnegative");

fn list(items: List) -> Outcome {
    Value::try_list(items).map_or(HEAP, Outcome::Done)
}

/// `n` items of `items` as a list; the heap is asked for them first.
fn built(n: usize, items: impl Iterator<Item = Value>) -> Outcome {
    List::try_build(n, items).map_or(HEAP, list)
}

/// How many items `take` and `drop` move: a count past the end is the end.
fn clipped(count: i64, len: usize) -> Option<usize> {
    clipped_for::<usize>(count, len, |n| n)
}

fn clipped_for<U: TryFrom<i64>>(
    count: i64,
    len: usize,
    to_usize: impl FnOnce(U) -> usize,
) -> Option<usize> {
    if count < 0 {
        return None;
    }
    Some(U::try_from(count).map_or(len, |n| to_usize(n).min(len)))
}

fn repeat(item: &Value, count: i64) -> Outcome {
    let Some(count) = usize::try_from(count).ok().filter(|n| *n <= MAX_COUNT) else {
        return Outcome::FailAtWithMessage(
            Code::RuntimeInvalidCount,
            2,
            "count must be between 0 and 1048576",
        );
    };
    built(count, core::iter::repeat_n(item.clone(), count))
}

pub(crate) fn call(entry: Lst, args: &[Value]) -> Outcome {
    let (Some(first), second) = (args.first(), args.get(1)) else {
        return WRONG;
    };
    let index = || second.and_then(Value::as_int);
    match (entry, first.as_list()) {
        (Lst::Repeat, _) => index().map_or(WRONG, |n| repeat(first, n)),
        (_, None) => WRONG,
        (Lst::Size, Some(items)) => {
            Outcome::Done(Value::int(i64::try_from(items.len()).unwrap_or(i64::MAX)))
        }
        (Lst::Reverse, Some(items)) if items.len() < 2 => Outcome::Done(first.clone()),
        (Lst::Reverse, Some(items)) => items.try_reverse().map_or(HEAP, list),
        (Lst::Sort, Some(_)) => crate::sort::sort_list(first).map_or_else(|err| err, Outcome::Done),
        (Lst::Append, Some(items)) => second.map_or(WRONG, |item| {
            items.try_push(item.clone()).map_or(HEAP, list)
        }),
        (Lst::Concat, Some(items)) => match second.and_then(Value::as_list) {
            None => WRONG,
            Some(other) => items.concat(other).map_or(HEAP, list),
        },
        (Lst::At, Some(items)) => match index() {
            None => WRONG,
            Some(i) => usize::try_from(i)
                .ok()
                .and_then(|at| items.get(at))
                .map_or(BAD_INDEX, |item| Outcome::Done(item.clone())),
        },
        (Lst::Set, Some(items)) => match (index(), args.get(2)) {
            (Some(i), Some(item)) => match usize::try_from(i) {
                Ok(at) => match items.try_set(at, item.clone()) {
                    Ok(Some(updated)) => list(updated),
                    Ok(None) => BAD_INDEX,
                    Err(_) => HEAP,
                },
                Err(_) => BAD_INDEX,
            },
            _ => WRONG,
        },
        (Lst::Take, Some(items)) => match index() {
            None => WRONG,
            Some(n) => match clipped(n, items.len()) {
                Some(k) => items.try_take(k).map_or(HEAP, list),
                None => BAD_COUNT,
            },
        },
        (Lst::Drop, Some(items)) => match index() {
            None => WRONG,
            Some(n) => match clipped(n, items.len()) {
                None => BAD_COUNT,
                Some(0) => Outcome::Done(first.clone()),
                Some(k) => items.try_drop(k).map_or(HEAP, list),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_clamps_nonnegative_counts_above_32_bit_usize_to_len() {
        assert_eq!(clipped(-1, 3), None);
        assert_eq!(clipped(0, 3), Some(0));
        assert_eq!(clipped(2, 3), Some(2));
        assert_eq!(clipped(i64::MAX, 3), Some(3));
        assert_eq!(
            clipped_for::<u32>(i64::from(u32::MAX).saturating_add(1), 3, |n| {
                usize::try_from(n).unwrap_or(3)
            }),
            Some(3)
        );
    }
}
