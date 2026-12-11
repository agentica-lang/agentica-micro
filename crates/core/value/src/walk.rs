//! The walks over nested lists, on an explicit work stack: the debug form and
//! deep equality. A million-deep value uses heap, never the call stack. The
//! stack grows with `try_reserve`; when it cannot, the walk fails.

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

/// `Value.equal`. Kinds differ: false. Floats by IEEE 754, so a list with a
/// NaN is not equal to itself. A Void is equal to a Void, as in the C VM.
pub(crate) fn deep_equal(a: &Value, b: &Value) -> Option<bool> {
    let mut pairs: Vec<(Iter<'_>, Iter<'_>)> = Vec::new();
    if !compare(a, b, &mut pairs)? {
        return Some(false);
    }
    while let Some((left, right)) = pairs.last_mut() {
        match (left.next(), right.next()) {
            (Some(x), Some(y)) => {
                if !compare(x, y, &mut pairs)? {
                    return Some(false);
                }
            }
            _ => {
                pairs.pop();
            }
        }
    }
    Some(true)
}

/// One pair: scalars are decided here, two lists of one length are queued.
fn compare<'a>(a: &'a Value, b: &'a Value, pairs: &mut Vec<(Iter<'a>, Iter<'a>)>) -> Option<bool> {
    match (&a.0, &b.0) {
        (Repr::List(x), Repr::List(y)) => {
            if x.len() != y.len() {
                return Some(false);
            }
            push(pairs, (x.iter(), y.iter()))?;
            Some(true)
        }
        (Repr::Void, Repr::Void) => Some(true),
        (Repr::List(_) | Repr::Void, _) | (_, Repr::List(_) | Repr::Void) => Some(false),
        _ => Some(a.equal(b).unwrap_or(false)),
    }
}
