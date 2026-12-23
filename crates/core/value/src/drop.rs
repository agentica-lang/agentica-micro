use alloc::rc::Rc;
use core::{mem, ops::Deref};

use crate::value::{Repr, Value};

#[derive(Debug)]
pub(crate) struct DropNode<T> {
    pub(crate) data: T,
    next: Repr,
}

impl<T> DropNode<T> {
    pub(crate) fn new(data: T) -> Self {
        Self {
            data,
            next: Repr::Nil,
        }
    }
}

impl<T> Deref for DropNode<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.data
    }
}

fn link(value: &mut Repr) -> Option<&mut Repr> {
    match value {
        Repr::List(node) => Rc::get_mut(node).map(|node| &mut node.next),
        Repr::Map(node) | Repr::Set(node) => Rc::get_mut(node).map(|node| &mut node.next),
        Repr::Fn(node) => Rc::get_mut(node).map(|node| &mut node.next),
        Repr::Struct(node) => Rc::get_mut(node).map(|node| &mut node.next),
        Repr::Enum(node) => Rc::get_mut(node).map(|node| &mut node.next),
        Repr::Result(node) => Rc::get_mut(node).map(|node| &mut node.next),
        Repr::Json(node) => Rc::get_mut(node).map(|node| &mut node.next),
        _ => None,
    }
}

/// How many share the node of a value that can hold others; 0 for a value
/// that holds none.
#[inline]
pub(crate) fn holders(value: &Repr) -> usize {
    match value {
        Repr::List(node) => Rc::strong_count(node),
        Repr::Map(node) | Repr::Set(node) => Rc::strong_count(node),
        Repr::Fn(node) => Rc::strong_count(node),
        Repr::Struct(node) => Rc::strong_count(node),
        Repr::Enum(node) => Rc::strong_count(node),
        Repr::Result(node) => Rc::strong_count(node),
        Repr::Json(node) => Rc::strong_count(node),
        _ => 0,
    }
}

/// A shared node is let go here too: left in place, the last of several copies
/// in one parent would drop inside that parent's drop, one stack level deeper.
fn enqueue(value: &mut Value, pending: &mut Repr) {
    if holders(&value.0) == 0 {
        return;
    }
    let mut held = mem::replace(&mut value.0, Repr::Nil);
    if let Some(next) = link(&mut held) {
        *next = mem::replace(pending, Repr::Nil);
        *pending = held;
    }
}

pub(crate) fn drop_pending(value: &mut Value) {
    let mut pending = Repr::Nil;
    enqueue(value, &mut pending);
    while let Some(next) = link(&mut pending) {
        let next = mem::replace(next, Repr::Nil);
        let held = mem::replace(&mut pending, next);
        let mut defer = |value: &mut Value| enqueue(value, &mut pending);
        match held {
            Repr::List(node) => {
                if let Ok(node) = Rc::try_unwrap(node) {
                    node.data.drain_values(&mut defer);
                }
            }
            Repr::Map(node) | Repr::Set(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    node.data.drain_values(&mut defer);
                }
            }
            Repr::Fn(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    node.data.captures.iter_mut().for_each(defer);
                }
            }
            Repr::Struct(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    node.data.fields.iter_mut().for_each(defer);
                }
            }
            Repr::Enum(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    node.data.payload.iter_mut().for_each(defer);
                }
            }
            Repr::Json(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    node.data.drain_values(&mut defer);
                }
            }
            Repr::Result(node) => {
                if let Ok(mut node) = Rc::try_unwrap(node) {
                    defer(&mut node.data.value);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
mod tests {
    use super::*;
    use crate::list::List;
    use alloc::vec;

    #[test]
    fn a_deep_drop_frees_every_level() {
        let probe: Rc<str> = Rc::from("probe");
        let innermost = Value(Repr::String(probe.clone()));
        let chain = (0..100_000).fold(innermost, |inner, _| Value::list(List::from(vec![inner])));
        assert_eq!(Rc::strong_count(&probe), 2);
        drop(chain);
        assert_eq!(Rc::strong_count(&probe), 1);
    }

    #[test]
    fn a_deep_chain_of_closures_and_lists_drops_flat() {
        let probe: Rc<str> = Rc::from("probe");
        let innermost = Value(Repr::String(probe.clone()));
        let chain = (0..100_000).fold(innermost, |inner, k| {
            if k % 2 == 0 {
                Value::try_function(0, [inner].into_iter()).unwrap()
            } else {
                Value::list(List::from(vec![inner]))
            }
        });
        assert_eq!(Rc::strong_count(&probe), 2);
        drop(chain);
        assert_eq!(Rc::strong_count(&probe), 1);
    }

    #[test]
    fn a_chain_that_holds_each_level_twice_drops_flat() {
        let probe: Rc<str> = Rc::from("probe");
        let innermost = Value(Repr::String(probe.clone()));
        let chain = (0..100_000).fold(innermost, |inner, _| {
            Value::list(List::from(vec![inner.clone(), inner]))
        });
        drop(chain);
        assert_eq!(Rc::strong_count(&probe), 1);
    }
}
