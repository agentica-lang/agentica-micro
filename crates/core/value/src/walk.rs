//! The walks over nested lists, on an explicit work stack: the debug form and
//! deep equality. A million-deep value uses heap, never the call stack. The
//! stack grows with `try_reserve`; when it cannot, the walk fails.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use crate::list::{Iter, List};
use crate::value::{Repr, Value};

/// `[a, b, [c], []]`: the items with `, ` between, a nested list opened in
/// place.
pub(crate) fn write_list(root: &List, out: &mut impl Write) -> fmt::Result {
    let mut open: Vec<(Iter<'_>, bool)> = Vec::new();
    out.write_char('[')?;
    push(&mut open, (root.iter(), false)).ok_or(fmt::Error)?;
    while let Some((items, started)) = open.last_mut() {
        let Some(item) = items.next() else {
            out.write_char(']')?;
            open.pop();
            continue;
        };
        if core::mem::replace(started, true) {
            out.write_str(", ")?;
        }
        match &item.0 {
            Repr::List(list) => {
                out.write_char('[')?;
                push(&mut open, (list.iter(), false)).ok_or(fmt::Error)?;
            }
            _ => item.write_scalar(out)?,
        }
    }
    Ok(())
}

fn push<T>(stack: &mut Vec<T>, item: T) -> Option<()> {
    stack.try_reserve(1).ok()?;
    stack.push(item);
    Some(())
}

/// Two lists being compared. `shared` is the identity of the pair when both
/// have another owner; `last` is the shared pair that the latest child frame
/// found equal.
struct Frame<'a> {
    left: Iter<'a>,
    right: Iter<'a>,
    shared: Option<(usize, usize)>,
    last: Option<(usize, usize)>,
}

/// `Value.equal`. Kinds differ: false. Floats by IEEE 754, so a list with a
/// NaN is not equal to itself. A Void is equal to a Void, as in the C VM.
///
/// A pair of shared lists (both with another owner) is skipped when it is the
/// last equal shared pair among the earlier items of its parent (`[s, 1, s]`
/// skips the second `s`, `[s, t, s]` does not), so `x = [x, x]` repeated costs
/// one walk per level where the plain walk costs two to the power of the
/// depth. Only that one pair of a frame is remembered, so the walk allocates
/// nothing beyond its frames, and an unequal pair ends the walk: the answer is
/// the plain walk's.
pub(crate) fn deep_equal(a: &Value, b: &Value) -> Option<bool> {
    let mut frames: Vec<Frame<'_>> = Vec::new();
    if !compare(a, b, &mut frames)? {
        return Some(false);
    }
    while let Some(frame) = frames.last_mut() {
        match (frame.left.next(), frame.right.next()) {
            (Some(x), Some(y)) => {
                if !compare(x, y, &mut frames)? {
                    return Some(false);
                }
            }
            _ => {
                let done = frames.pop().and_then(|f| f.shared);
                if let (Some(parent), Some(pair)) = (frames.last_mut(), done) {
                    parent.last = Some(pair);
                }
            }
        }
    }
    Some(true)
}

/// One pair: scalars are decided here, two lists of one length are queued.
fn compare<'a>(a: &'a Value, b: &'a Value, frames: &mut Vec<Frame<'a>>) -> Option<bool> {
    match (&a.0, &b.0) {
        (Repr::List(x), Repr::List(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            let shared = (Rc::strong_count(x) > 1 && Rc::strong_count(y) > 1)
                .then(|| (Rc::as_ptr(x).addr(), Rc::as_ptr(y).addr()));
            if shared.is_some() && frames.last().and_then(|f| f.last) == shared {
                return Some(true);
            }
            let frame = Frame {
                left: x.iter(),
                right: y.iter(),
                shared,
                last: None,
            };
            push(frames, frame)?;
            Some(true)
        }
        (Repr::Void, Repr::Void) => Some(true),
        (Repr::Fn(_), Repr::Fn(_)) => None,
        (Repr::List(_) | Repr::Void, _) | (_, Repr::List(_) | Repr::Void) => Some(false),
        _ => Some(a.equal(b).unwrap_or(false)),
    }
}
