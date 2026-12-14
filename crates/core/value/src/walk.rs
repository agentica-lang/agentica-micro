//! The walks over nested lists, on an explicit work stack: the debug form and
//! deep equality. A million-deep value uses heap, never the call stack. The
//! stack grows with `try_reserve`; when it cannot, the walk fails.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::{self, Vec};
use core::fmt::{self, Write};
use core::slice;

use crate::json::JsonNode;
use crate::list::{Iter, List};
use crate::map::{Entry, Map};
use crate::result::{LOCATION, Shown, printed};
use crate::value::{Repr, Value};

/// Why a debug form could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugError {
    /// The heap cannot hold a frame of the walk or the order of a map.
    Heap,
    /// The sink failed, or the value has no text (a Void).
    Sink,
}

impl From<fmt::Error> for DebugError {
    fn from(_: fmt::Error) -> Self {
        Self::Sink
    }
}

/// The items of an open list, map, set, struct, enum or Result value.
enum Items<'a> {
    List(Iter<'a>),
    /// A map in insertion order: key and value.
    Pairs(vec::IntoIter<&'a Entry>),
    /// A set in insertion order.
    Keys(vec::IntoIter<&'a Entry>),
    /// The fields of a struct, each with its name.
    Fields(core::iter::Zip<slice::Iter<'a, String>, slice::Iter<'a, Value>>),
    Payload(slice::Iter<'a, Value>),
    /// The fields of an Error that print.
    Shown(Shown<'a>),
}

/// What is written before an item: a map key or a field name.
enum Label<'a> {
    Key(&'a Value),
    Name(&'a str),
}

impl<'a> Items<'a> {
    fn next(&mut self) -> Option<(Option<Label<'a>>, &'a Value)> {
        match self {
            Items::List(items) => items.next().map(|v| (None, v)),
            Items::Pairs(entries) => entries
                .next()
                .map(|e| (Some(Label::Key(e.key())), e.value())),
            Items::Keys(entries) => entries.next().map(|e| (None, e.key())),
            Items::Fields(fields) => fields.next().map(|(n, v)| (Some(Label::Name(n)), v)),
            Items::Payload(items) => items.next().map(|v| (None, v)),
            Items::Shown(shown) => shown.next().map(|(n, v)| (n.map(Label::Name), v)),
        }
    }
}

struct Open<'a> {
    items: Items<'a>,
    started: bool,
    close: char,
}

/// Writes the opening of a list, a map, a set, a struct or an enum value and
/// queues its items; a value with no items is written whole. `Err` when the
/// heap cannot hold the frame or the order of a map.
fn open<'a>(
    v: &'a Value,
    out: &mut impl Write,
    stack: &mut Vec<Open<'a>>,
) -> Result<(), DebugError> {
    let (items, text, close) = match &printed(v).0 {
        Repr::List(list) => (Items::List(list.iter()), "[", ']'),
        Repr::Map(map) => (Items::Pairs(ordered(map)?), "{", '}'),
        Repr::Set(set) => (Items::Keys(ordered(set)?), "Set[", ']'),
        Repr::Struct(s) if s.ty.is_error() => {
            out.write_str("error")?;
            (Items::Shown(Shown::new(s)), "(", ')')
        }
        Repr::Struct(s) => {
            out.write_str(s.ty.name())?;
            let names = s.ty.fields().iter().zip(s.fields.iter());
            (Items::Fields(names), "(", ')')
        }
        Repr::Enum(e) => {
            let ty = &e.ty;
            if ty.is_optional() {
                out.write_str(if e.payload.is_empty() { "none" } else { "some" })?;
            } else {
                write!(out, "{}.{}", ty.owner(), ty.name())?;
            }
            if e.payload.is_empty() {
                return Ok(());
            }
            // A lone Void is the payload of a variant written without one.
            let nothing: &[Value] = &[];
            let hidden = matches!(&*e.payload, [only] if only.is_void());
            let shown = if hidden { nothing } else { &e.payload };
            (Items::Payload(shown.iter()), "(", ')')
        }
        Repr::Result(r) => {
            out.write_str(if r.ok { "ok" } else { "error" })?;
            // ok() holds a Void, which prints nothing
            let hidden = r.ok && r.value.is_void();
            let shown = if hidden {
                &[]
            } else {
                slice::from_ref(&r.value)
            };
            (Items::Payload(shown.iter()), "(", ')')
        }
        _ => return Err(DebugError::Sink),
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
    .ok_or(DebugError::Heap)
}

fn ordered(map: &Map) -> Result<vec::IntoIter<&Entry>, DebugError> {
    Ok(map.entries().map_err(|_| DebugError::Heap)?.into_iter())
}

fn compound(v: &Value) -> bool {
    matches!(
        v.0,
        Repr::List(_)
            | Repr::Map(_)
            | Repr::Set(_)
            | Repr::Struct(_)
            | Repr::Enum(_)
            | Repr::Result(_)
    )
}

/// `[a, b, [c], []]`, `{k: v}`, `Set[a, b]`, `Point(x: 1, y: 2)` and
/// `Shape.Circle(3)`, `ok(1)` and `error("m")`: the items with `, ` between, a nested one opened in
/// place, a map in the order of insertion.
pub(crate) fn write_compound(
    root: &Value,
    out: &mut impl Write,
    units: &mut usize,
) -> Result<(), DebugError> {
    let mut stack = Vec::new();
    open(root, out, &mut stack)?;
    while let Some(top) = stack.last_mut() {
        let Some((label, item)) = top.items.next() else {
            out.write_char(top.close)?;
            stack.pop();
            continue;
        };
        if core::mem::replace(&mut top.started, true) {
            out.write_str(", ")?;
        }
        match label {
            Some(Label::Key(key)) => {
                *units = units.saturating_add(key.byte_units());
                key.write_scalar(out)?;
                out.write_str(": ")?;
            }
            Some(Label::Name(name)) => {
                out.write_str(name)?;
                out.write_str(": ")?;
            }
            None => {}
        }
        if compound(item) {
            open(item, out, &mut stack)?;
        } else {
            item.write_scalar(out)?;
        }
    }
    Ok(())
}

#[allow(
    clippy::disallowed_methods,
    reason = "a slot is reserved before pushing"
)]
fn push<T>(stack: &mut Vec<T>, item: T) -> Option<()> {
    stack.try_reserve(1).ok()?;
    stack.push(item);
    Some(())
}

/// What a frame is walking: two lists at once, or the entries of a map with
/// the entry of each key in the other.
enum Cursor<'a> {
    Lists(Iter<'a>, Iter<'a>, bool),
    Items(slice::Iter<'a, Value>, slice::Iter<'a, Value>),
    Maps(vec::IntoIter<&'a Entry>, &'a Map, bool),
}

enum Step<'a> {
    Pair(&'a Value, &'a Value),
    Done,
    /// A key that the other map lacks.
    Differ,
}

impl<'a> Cursor<'a> {
    fn next(&mut self, units: &mut usize) -> Step<'a> {
        match self {
            Cursor::Lists(left, right, skip_scalars) => next_pair(left, right, *skip_scalars),
            Cursor::Items(left, right) => next_pair(left, right, true),
            Cursor::Maps(walk, other, json) => {
                match if *json { walk.next() } else { walk.next_back() } {
                    None => Step::Done,
                    Some(e) => {
                        let cost = if *json {
                            e.key().byte_units()
                        } else {
                            other.key_match_units(e.key())
                        };
                        *units = units.saturating_add(cost);
                        match other.get(e.key()) {
                            Ok(Some(y)) => Step::Pair(e.value(), y),
                            _ => Step::Differ,
                        }
                    }
                }
            }
        }
    }
}

fn next_pair<'a>(
    left: &mut impl Iterator<Item = &'a Value>,
    right: &mut impl Iterator<Item = &'a Value>,
    skip_scalars: bool,
) -> Step<'a> {
    left.zip(right)
        .find(|(a, _)| !skip_scalars || !scalar(a))
        .map_or(Step::Done, |(x, y)| Step::Pair(x, y))
}

/// Two lists or two maps being compared. `shared` is the identity of the pair
/// when both have another owner; `last` is the shared pair that the latest
/// child frame found equal.
struct Frame<'a> {
    cursor: Cursor<'a>,
    shared: Option<(usize, usize)>,
    last: Option<((usize, usize), usize)>,
    start: usize,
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
pub(crate) fn deep_equal(a: &Value, b: &Value, units: &mut usize) -> Option<bool> {
    let mut frames: Vec<Frame<'_>> = Vec::new();
    if !compare(a, b, &mut frames, units)? {
        return Some(false);
    }
    while let Some(frame) = frames.last_mut() {
        match frame.cursor.next(units) {
            Step::Pair(x, y) => {
                if !compare(x, y, &mut frames, units)? {
                    return Some(false);
                }
            }
            Step::Differ => return Some(false),
            Step::Done => {
                let done = frames
                    .pop()
                    .and_then(|f| f.shared.map(|pair| (pair, units.saturating_sub(f.start))));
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
    units: &mut usize,
) -> Option<bool> {
    if let Some((pair, saved)) = frames.last().and_then(|f| f.last)
        && shared == Some(pair)
    {
        *units = units.saturating_add(saved);
        return Some(true);
    }
    push(
        frames,
        Frame {
            cursor,
            shared,
            last: None,
            start: *units,
        },
    )?;
    Some(true)
}

fn shared_pair<T: ?Sized>(x: &Rc<T>, y: &Rc<T>) -> Option<(usize, usize)> {
    (Rc::strong_count(x) > 1 && Rc::strong_count(y) > 1)
        .then(|| (Rc::as_ptr(x).addr(), Rc::as_ptr(y).addr()))
}

fn scalar(value: &Value) -> bool {
    matches!(
        &value.0,
        Repr::Void
            | Repr::Nil
            | Repr::Bool(_)
            | Repr::UInt64(_)
            | Repr::Float32(_)
            | Repr::Int(_)
            | Repr::Float(_)
            | Repr::String(_)
            | Repr::OwnedString(..)
            | Repr::Bytes(_)
            | Repr::Range { .. }
    )
}

fn same_kind(a: &Value, b: &Value) -> bool {
    match (&a.0, &b.0) {
        (Repr::String(_) | Repr::OwnedString(..), Repr::String(_) | Repr::OwnedString(..)) => true,
        (x, y) => core::mem::discriminant(x) == core::mem::discriminant(y),
    }
}

fn compare_group<'a>(
    left: impl Iterator<Item = &'a Value> + Clone,
    right: impl Iterator<Item = &'a Value> + Clone,
    frames: &mut Vec<Frame<'a>>,
    units: &mut usize,
) -> Option<bool> {
    for (a, b) in left.clone().zip(right.clone()).filter(|(a, _)| scalar(a)) {
        if !same_kind(a, b) || !compare(a, b, frames, units)? {
            return Some(false);
        }
    }
    Some(left.zip(right).all(|(a, b)| scalar(a) || same_kind(a, b)))
}

/// One pair: scalars and sets are decided here, two lists or two maps of one
/// size are queued.
fn compare<'a>(
    a: &'a Value,
    b: &'a Value,
    frames: &mut Vec<Frame<'a>>,
    units: &mut usize,
) -> Option<bool> {
    if same_kind(a, b) {
        *units = units.saturating_add(1).saturating_add(a.equality_units(b));
    }
    match (&a.0, &b.0) {
        (Repr::Json(x), Repr::Json(y)) => match (&x.data, &y.data) {
            (JsonNode::Array(a), JsonNode::Array(b)) if a.len() == b.len() => queue(
                frames,
                Cursor::Items(a.iter(), b.iter()),
                shared_pair(x, y),
                units,
            ),
            (JsonNode::Object(a), JsonNode::Object(b)) if a.len() == b.len() => queue(
                frames,
                Cursor::Maps(a.entries().ok()?.into_iter(), b, true),
                shared_pair(x, y),
                units,
            ),
            (a, b) => Some(a.scalar_equal(b, units)),
        },
        (Repr::List(x), Repr::List(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            if x.packed_ints() && y.packed_ints() {
                if Rc::ptr_eq(x, y) {
                    return Some(true);
                }
                let mismatch = x
                    .iter()
                    .zip(y.iter())
                    .position(|(a, b)| a.as_int() != b.as_int());
                *units = units.saturating_add(
                    mismatch.map_or(x.len(), |index| List::int_chunk_end(index, x.len())),
                );
                return Some(mismatch.is_none());
            }
            let short = x.len() <= 3;
            if short && !compare_group(x.iter(), y.iter(), frames, units)? {
                return Some(false);
            }
            queue(
                frames,
                Cursor::Lists(x.iter(), y.iter(), short),
                shared_pair(x, y),
                units,
            )
        }
        (Repr::Map(x), Repr::Map(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            queue(
                frames,
                Cursor::Maps(x.entries().ok()?.into_iter(), y, false),
                shared_pair(x, y),
                units,
            )
        }
        (Repr::Set(x), Repr::Set(y)) => {
            if Rc::ptr_eq(x, y) {
                return Some(true);
            }
            if x.len() != y.len() {
                return Some(false);
            }
            *units = units.saturating_add(x.len());
            Some(x.subset_metered(y, units))
        }
        (Repr::Struct(x), Repr::Struct(y)) => {
            if x.ty.index() != y.ty.index() || x.fields.len() != y.fields.len() {
                return Some(false);
            }
            // an Error is equal whatever its location (the last field)
            let n = if x.ty.is_error() {
                LOCATION
            } else {
                x.fields.len()
            };
            let left = x.fields.get(..n)?.iter();
            let right = y.fields.get(..n)?.iter();
            if !compare_group(left.clone(), right.clone(), frames, units)? {
                return Some(false);
            }
            let cursor = Cursor::Items(left, right);
            queue(frames, cursor, shared_pair(x, y), units)
        }
        (Repr::Result(x), Repr::Result(y)) => {
            if x.ok != y.ok {
                return Some(false);
            }
            let left = slice::from_ref(&x.value).iter();
            let right = slice::from_ref(&y.value).iter();
            if !compare_group(left.clone(), right.clone(), frames, units)? {
                return Some(false);
            }
            let cursor = Cursor::Items(left, right);
            queue(frames, cursor, shared_pair(x, y), units)
        }
        (Repr::Enum(x), Repr::Enum(y)) => {
            if x.ty.index() != y.ty.index() || x.payload.len() != y.payload.len() {
                return Some(false);
            }
            let left = x.payload.iter();
            let right = y.payload.iter();
            if !compare_group(left.clone(), right.clone(), frames, units)? {
                return Some(false);
            }
            let cursor = Cursor::Items(left, right);
            queue(frames, cursor, shared_pair(x, y), units)
        }
        (Repr::Bytes(x), Repr::Bytes(y)) => Some(x == y),
        (Repr::Void, Repr::Void) => Some(true),
        (Repr::Fn(_), Repr::Fn(_)) => None,
        (
            Repr::List(_)
            | Repr::Map(_)
            | Repr::Set(_)
            | Repr::Struct(_)
            | Repr::Enum(_)
            | Repr::Result(_)
            | Repr::Void,
            _,
        )
        | (
            _,
            Repr::List(_)
            | Repr::Map(_)
            | Repr::Set(_)
            | Repr::Struct(_)
            | Repr::Enum(_)
            | Repr::Result(_)
            | Repr::Void,
        ) => Some(false),
        _ => Some(a.equal(b).unwrap_or(false)),
    }
}
