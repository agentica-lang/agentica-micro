//! Dropping a list of lists without recursion (`docs/design.md` 5). The
//! children go onto a work list, and the parent is released while they still
//! have a second owner, so no drop calls another one for a nested value.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem;

use crate::list::{List, Node};
use crate::value::{Closure, Repr, Value};

enum Pending {
    List(Rc<List>),
    Fn(Rc<Closure>),
    Node(Node),
}

/// A list held alone, with its trie and everything below it.
pub(crate) fn drop_list(list: Rc<List>) {
    let mut work: Vec<Pending> = Vec::new();
    let mut next = Some(Pending::List(list));
    while let Some(item) = next.take().or_else(|| work.pop()) {
        release(item, &mut work);
    }
}

/// A function value held alone, with the values it captured.
pub(crate) fn drop_fn(f: Rc<Closure>) {
    let mut work: Vec<Pending> = Vec::new();
    let mut next = Some(Pending::Fn(f));
    while let Some(item) = next.take().or_else(|| work.pop()) {
        release(item, &mut work);
    }
}

/// Queues every child and releases the parent while each still has another
/// owner, so no drop of a slot runs another list's drop. A child with a second
/// owner is not walked: its last owner does, so a shared child is walked once.
fn release(item: Pending, work: &mut Vec<Pending>) {
    match item {
        Pending::List(mut list) => {
            if Rc::get_mut(&mut list).is_some() {
                defer_values(list.tail(), work);
                if let Some(root) = list.root() {
                    defer(Pending::Node(root.clone()), work);
                }
            }
        }
        Pending::Fn(mut f) => {
            if Rc::get_mut(&mut f).is_some() {
                defer_values(&f.captures, work);
            }
        }
        Pending::Node(Node::Leaf(mut items)) => {
            if Rc::get_mut(&mut items).is_some() {
                defer_values(&items, work);
            }
        }
        Pending::Node(Node::Branch(mut children)) => {
            if Rc::get_mut(&mut children).is_some() {
                for child in children.iter() {
                    defer(Pending::Node(child.clone()), work);
                }
            }
        }
    }
}

fn defer_values(values: &[Value], work: &mut Vec<Pending>) {
    for value in values {
        match &value.0 {
            Repr::List(list) => defer(Pending::List(list.clone()), work),
            Repr::Fn(f) => defer(Pending::Fn(f.clone()), work),
            Repr::Int(_)
            | Repr::Float(_)
            | Repr::Bool(_)
            | Repr::Nil
            | Repr::Void
            | Repr::String(_)
            | Repr::Range { .. } => {}
        }
    }
}

/// Past the limit of memory the subtree is leaked: never a recursion or an
/// abort.
fn defer(item: Pending, work: &mut Vec<Pending>) {
    if work.try_reserve(1).is_ok() {
        work.push(item);
    } else {
        mem::forget(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
