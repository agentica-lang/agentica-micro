//! The walks over nested lists, on an explicit work stack: the debug form and
//! deep equality. A million-deep value uses heap, never the call stack. The
//! stack grows with `try_reserve`; when it cannot, the walk fails.

use alloc::rc::Rc;
use alloc::vec::{self, Vec};
use core::fmt::{self, Write};

use crate::list::Iter;
use crate::map::{Entry, Map, Walk};
use crate::value::{Repr, Value};

/// The items of an open list, map or set.
enum Items<'a> {
    List(Iter<'a>),
    /// A map in insertion order: key and value.
    Pairs(vec::IntoIter<&'a Entry>),
    /// A set in insertion order.
    Keys(vec::IntoIter<&'a Entry>),
}

impl<'a> Items<'a> {
    fn next(&mut self) -> Option<(Option<&'a Value>, &'a Value)> {
        match self {
            Items::List(items) => items.next().map(|v| (None, v)),
            Items::Pairs(entries) => entries.next().map(|e| (Some(e.key()), e.value())),
            Items::Keys(entries) => entries.next().map(|e| (None, e.key())),
        }
    }
}

struct Open<'a> {
    items: Items<'a>,
    started: bool,
    close: char,
}

/// Writes the opening of a list, a map or a set and queues its items; `Err`
/// when the heap cannot hold the frame or the order of a map.
fn open<'a>(v: &'a Value, out: &mut impl Write, stack: &mut Vec<Open<'a>>) -> fmt::Result {
    let (items, text, close) = match &v.0 {
        Repr::List(list) => (Items::List(list.iter()), "[", ']'),
        Repr::Map(map) => (Items::Pairs(ordered(map)?), "{", '}'),
        Repr::Set(set) => (Items::Keys(ordered(set)?), "Set[", ']'),
        _ => return Err(fmt::Error),
    };
    out.write_str(text)?;
    push(
        stack,
        Open {
            items,
            started: false,
            close,
        },
    )
    .ok_or(fmt::Error)
}

fn ordered(map: &Map) -> Result<vec::IntoIter<&Entry>, fmt::Error> {
    Ok(map.entries().map_err(|_| fmt::Error)?.into_iter())
}

fn compound(v: &Value) -> bool {
    matches!(v.0, Repr::List(_) | Repr::Map(_) | Repr::Set(_))
}

/// `[a, b, [c], []]`, `{k: v}` and `Set[a, b]`: the items with `, ` between,
/// a nested list, map or set opened in place, a map in the order of insertion.
pub(crate) fn write_compound(root: &Value, out: &mut impl Write) -> fmt::Result {
    let mut stack = Vec::new();
    open(root, out, &mut stack)?;
    while let Some(top) = stack.last_mut() {
        let Some((key, item)) = top.items.next() else {
            out.write_char(top.close)?;
            stack.pop();
            continue;
        };
        if core::mem::replace(&mut top.started, true) {
            out.write_str(", ")?;
        }
        if let Some(key) = key {
            key.write_scalar(out)?;
            out.write_str(": ")?;
        }
        if compound(item) {
            open(item, out, &mut stack)?;
        } else {
            item.write_scalar(out)?;
        }
    }
    Ok(())
}

fn push<T>(stack: &mut Vec<T>, item: T) -> Option<()> {
    stack.try_reserve(1).ok()?;
    stack.push(item);
    Some(())
}

/// What a frame is walking: two lists at once, or the entries of a map with
/// the entry of each key in the other.
enum Cursor<'a> {
    Lists(Iter<'a>, Iter<'a>),
    Maps(Walk<'a>, &'a Map),
}

enum Step<'a> {
    Pair(&'a Value, &'a Value),
    Done,
    /// A key that the other map lacks.
    Differ,
}

impl<'a> Cursor<'a> {
    fn next(&mut self) -> Step<'a> {
        match self {
            Cursor::Lists(left, right) => match (left.next(), right.next()) {
                (Some(x), Some(y)) => Step::Pair(x, y),
                _ => Step::Done,
            },
            Cursor::Maps(walk, other) => match walk.next() {
                None => Step::Done,
                Some(e) => match other.get(e.key()) {
                    Ok(Some(y)) => Step::Pair(e.value(), y),
                    _ => Step::Differ,
                },
            },
        }
    }
}

/// Two lists or two maps being compared. `shared` is the identity of the pair
/// when both have another owner; `last` is the shared pair that the latest
/// child frame found equal.
struct Frame<'a> {
    cursor: Cursor<'a>,
    shared: Option<(usize, usize)>,
    last: Option<(usize, usize)>,
}

/// `Value.equal`. Kinds differ: false. Floats by IEEE 754, so a list with a
/// NaN is not equal to itself. A Void is equal to a Void, as in the C VM. Two
/// maps are equal when they have the same keys, in any order, with equal
/// values; two sets when they have the same members.
///
/// A pair of shared lists or maps (both with another owner) is skipped when it
/// is the last equal shared pair among the earlier items of its parent (`[s, 1,
/// s]` skips the second `s`, `[s, t, s]` does not), so `x = [x, x]` repeated
/// costs one walk per level where the plain walk costs two to the power of the
/// depth. Only that one pair of a frame is remembered, so the walk allocates
/// nothing beyond its frames, and an unequal pair ends the walk: the answer is
/// the plain walk's.
pub(crate) fn deep_equal(a: &Value, b: &Value) -> Option<bool> {
    let mut frames: Vec<Frame<'_>> = Vec::new();
    if !compare(a, b, &mut frames)? {
        return Some(false);
    }
    while let Some(frame) = frames.last_mut() {
        match frame.cursor.next() {
            Step::Pair(x, y) => {
                if !compare(x, y, &mut frames)? {
                    return Some(false);
                }
            }
            Step::Differ => return Some(false),
            Step::Done => {
                let done = frames.pop().and_then(|f| f.shared);
                if let (Some(parent), Some(pair)) = (frames.last_mut(), done) {
                    parent.last = Some(pair);
                }
            }
        }
    }
    Some(true)
}

/// A pair of containers of one size is queued unless it is the repeat of a
/// shared pair; `shared` says whether both have another owner.
fn queue<'a>(
    frames: &mut Vec<Frame<'a>>,
    cursor: Cursor<'a>,
    shared: Option<(usize, usize)>,
) -> Option<bool> {
    if shared.is_some() && frames.last().and_then(|f| f.last) == shared {
        return Some(true);
    }
    push(
        frames,
        Frame {
            cursor,
            shared,
            last: None,
        },
    )?;
    Some(true)
}

fn shared_pair<T: ?Sized>(x: &Rc<T>, y: &Rc<T>) -> Option<(usize, usize)> {
    (Rc::strong_count(x) > 1 && Rc::strong_count(y) > 1)
        .then(|| (Rc::as_ptr(x).addr(), Rc::as_ptr(y).addr()))
}

/// One pair: scalars and sets are decided here, two lists or two maps of one
/// size are queued.
fn compare<'a>(a: &'a Value, b: &'a Value, frames: &mut Vec<Frame<'a>>) -> Option<bool> {
    match (&a.0, &b.0) {
        (Repr::List(x), Repr::List(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            queue(frames, Cursor::Lists(x.iter(), y.iter()), shared_pair(x, y))
        }
        (Repr::Map(x), Repr::Map(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            queue(frames, Cursor::Maps(x.walk(), y), shared_pair(x, y))
        }
        (Repr::Set(x), Repr::Set(y)) => {
            Some(x.len() == y.len() && x.walk().all(|e| matches!(y.get(e.key()), Ok(Some(_)))))
        }
        (Repr::Void, Repr::Void) => Some(true),
        (Repr::Fn(_), Repr::Fn(_)) => None,
        (Repr::List(_) | Repr::Map(_) | Repr::Set(_) | Repr::Void, _)
        | (_, Repr::List(_) | Repr::Map(_) | Repr::Set(_) | Repr::Void) => Some(false),
        _ => Some(a.equal(b).unwrap_or(false)),
    }
}
