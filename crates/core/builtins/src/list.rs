//! `List.*` of the profile that call no block (`vm/builtins.c`, `vm/list.c`).
//! `List.sort` and the block entries wait for later phases. A list is
//! immutable: every entry returns a new list that shares what it can.

use alloc::vec::Vec;

use micro_diag::Code;
use micro_value::{List, Value};

use crate::{Outcome, WRONG};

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
        _ => return None,
    })
}

/// The most items `List.repeat` makes (`AGC_MAX_LIST_COUNT`).
const MAX_COUNT: usize = 1 << 20;

/// An argument error is reported at the span of the argument, which follows
/// the span of the call: the second argument is two on.
const BAD_INDEX: Outcome = Outcome::FailAt(Code::RuntimeIndexOutOfRange, 2);
const BAD_COUNT: Outcome = Outcome::FailAt(Code::RuntimeInvalidCount, 2);
const HEAP: Outcome = Outcome::FailAt(Code::RuntimeHeapLimit, 0);

fn list(items: List) -> Outcome {
    Outcome::Done(Value::list(items))
}

/// `n` items from `items`, the room reserved first.
fn built<'a>(n: usize, items: impl Iterator<Item = &'a Value>) -> Outcome {
    let mut out = Vec::new();
    if out.try_reserve_exact(n).is_err() {
        return HEAP;
    }
    out.extend(items.take(n).cloned());
    list(List::from(out))
}

/// How many items `take` and `drop` move: a count past the end is the end.
fn clipped(count: i64, len: usize) -> Option<usize> {
    let count = usize::try_from(count).ok()?;
    Some(count.min(len))
}

fn repeat(item: &Value, count: i64) -> Outcome {
    let Ok(count) = usize::try_from(count) else {
        return BAD_COUNT;
    };
    if count > MAX_COUNT {
        return BAD_COUNT;
    }
    built(count, core::iter::repeat_n(item, count))
}

pub(crate) fn call(entry: Lst, args: &[Value]) -> Outcome {
    let (Some(first), second) = (args.first(), args.get(1)) else {
        return WRONG;
    };
    if entry == Lst::Repeat {
        return second
            .and_then(Value::as_int)
            .map_or(WRONG, |n| repeat(first, n));
    }
    let Some(items) = first.as_list() else {
        return WRONG;
    };
    let index = || second.and_then(Value::as_int);
    match entry {
        Lst::Size => Outcome::Done(Value::int(i64::try_from(items.len()).unwrap_or(i64::MAX))),
        Lst::Reverse if items.len() < 2 => Outcome::Done(first.clone()),
        Lst::Reverse => {
            let mut out = Vec::new();
            if out.try_reserve_exact(items.len()).is_err() {
                return HEAP;
            }
            out.extend(items.iter().cloned());
            out.reverse();
            list(List::from(out))
        }
        Lst::Append => second.map_or(WRONG, |item| list(items.push(item.clone()))),
        Lst::Concat => match second.map(|other| (other, other.as_list())) {
            Some((_, Some(other))) if other.is_empty() => Outcome::Done(first.clone()),
            Some((other, Some(_))) if items.is_empty() => Outcome::Done(other.clone()),
            Some((_, Some(other))) => list(
                other
                    .iter()
                    .fold(items.clone(), |all, item| all.push(item.clone())),
            ),
            _ => WRONG,
        },
        Lst::At => match index() {
            None => WRONG,
            Some(i) => usize::try_from(i)
                .ok()
                .and_then(|at| items.get(at))
                .map_or(BAD_INDEX, |item| Outcome::Done(item.clone())),
        },
        Lst::Set => match (index(), args.get(2)) {
            (Some(i), Some(item)) => usize::try_from(i)
                .ok()
                .and_then(|at| items.set(at, item.clone()))
                .map_or(BAD_INDEX, list),
            _ => WRONG,
        },
        Lst::Repeat => WRONG,
        Lst::Take => match index() {
            None => WRONG,
            Some(n) => clipped(n, items.len()).map_or(BAD_COUNT, |k| list(items.take(k))),
        },
        Lst::Drop => match index() {
            None => WRONG,
            Some(n) => match clipped(n, items.len()) {
                None => BAD_COUNT,
                Some(0) => Outcome::Done(first.clone()),
                Some(k) => built(items.len().saturating_sub(k), items.iter().skip(k)),
            },
        },
    }
}
