//! The walks over nested lists, on an explicit work stack: the debug form and
//! deep equality. A million-deep value uses heap, never the call stack. The
//! stack grows with `try_reserve`; when it cannot, the walk fails.

use alloc::collections::BTreeSet;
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

/// Two lists being compared, and the identity of the pair when both are shared.
struct Frame<'a> {
    left: Iter<'a>,
    right: Iter<'a>,
    shared: Option<(usize, usize)>,
}

/// `Value.equal`. Kinds differ: false. Floats by IEEE 754, so a list with a
/// NaN is not equal to itself. A Void is equal to a Void, as in the C VM.
///
/// A pair of lists that was found equal is not walked again. Both must have
/// another owner to turn up twice, so unshared values pay nothing, and a
/// value built as `x = [x, x]` repeatedly costs one walk per level where the
/// plain walk costs two to the power of the depth. Only equal pairs are kept,
/// and an unequal one ends the walk, so the answer is the plain walk's.
pub(crate) fn deep_equal(a: &Value, b: &Value) -> Option<bool> {
    let mut frames: Vec<Frame<'_>> = Vec::new();
    let mut known: BTreeSet<(usize, usize)> = BTreeSet::new();
    if !compare(a, b, &mut frames, &known)? {
        return Some(false);
    }
    while let Some(frame) = frames.last_mut() {
        match (frame.left.next(), frame.right.next()) {
            (Some(x), Some(y)) => {
                if !compare(x, y, &mut frames, &known)? {
                    return Some(false);
                }
            }
            _ => {
                if let Some(pair) = frame.shared {
                    known.insert(pair);
                }
                frames.pop();
            }
        }
    }
    Some(true)
}

/// One pair: scalars are decided here, two lists of one length are queued.
fn compare<'a>(
    a: &'a Value,
    b: &'a Value,
    frames: &mut Vec<Frame<'a>>,
    known: &BTreeSet<(usize, usize)>,
) -> Option<bool> {
    match (&a.0, &b.0) {
        (Repr::List(x), Repr::List(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            let both_shared = Rc::strong_count(x) > 1 && Rc::strong_count(y) > 1;
            let pair = (Rc::as_ptr(x).addr(), Rc::as_ptr(y).addr());
            if both_shared && known.contains(&pair) {
                return Some(true);
            }
            let frame = Frame {
                left: x.iter(),
                right: y.iter(),
                shared: both_shared.then_some(pair),
            };
            push(frames, frame)?;
            Some(true)
        }
        (Repr::Void, Repr::Void) => Some(true),
        (Repr::List(_) | Repr::Void, _) | (_, Repr::List(_) | Repr::Void) => Some(false),
        _ => Some(a.equal(b).unwrap_or(false)),
    }
}
