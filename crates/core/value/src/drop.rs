//! Dropping a list of lists without recursion (`docs/design.md` 5). The
//! children go onto a work list, and the parent is released while they still
//! have a second owner, so no drop calls another one for a nested value.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem;

use crate::list::{List, Node};
use crate::map::{Branch, Entry, Map, Part};
use crate::object::{EnumVal, StructVal};
use crate::result::ResultVal;
use crate::value::{Closure, Repr, Value};

enum Pending {
    List(Rc<List>),
    Fn(Rc<Closure>),
    Struct(Rc<StructVal>),
    Enum(Rc<EnumVal>),
    Result(Rc<ResultVal>),
    Node(Node),
    Map(Rc<Map>),
    Branch(Rc<Branch>),
    Leaf(Rc<Vec<Entry>>),
}

/// A list, a map or a set held alone, with its trie and everything below it.
pub(crate) fn drop_pending(held: Repr) {
    let first = match held {
        Repr::List(list) => Pending::List(list),
        Repr::Map(map) | Repr::Set(map) => Pending::Map(map),
        Repr::Fn(f) => Pending::Fn(f),
        Repr::Struct(s) => Pending::Struct(s),
        Repr::Enum(e) => Pending::Enum(e),
        Repr::Result(r) => Pending::Result(r),
        _ => return,
    };
    let mut work: Vec<Pending> = Vec::new();
    let mut next = Some(first);
    while let Some(item) = next.take().or_else(|| work.pop()) {
        release(item, &mut next, &mut work);
    }
}

/// Queues every child and releases the parent while each still has another
/// owner, so no drop of a slot runs another list's drop. A child with a second
/// owner is not walked: its last owner does, so a shared child is walked once.
fn release(item: Pending, next: &mut Option<Pending>, work: &mut Vec<Pending>) {
    match item {
        Pending::List(mut list) => {
            if Rc::get_mut(&mut list).is_some() {
                defer_values(list.tail(), next, work);
                if let Some(root) = list.root() {
                    defer(Pending::Node(root.clone()), next, work);
                }
            }
        }
        Pending::Fn(mut f) => {
            if Rc::get_mut(&mut f).is_some() {
                defer_values(&f.captures, next, work);
            }
        }
        Pending::Struct(mut s) => {
            if Rc::get_mut(&mut s).is_some() {
                defer_values(&s.fields, next, work);
            }
        }
        Pending::Enum(mut e) => {
            if Rc::get_mut(&mut e).is_some() {
                defer_values(&e.payload, next, work);
            }
        }
        Pending::Result(mut r) => {
            if Rc::get_mut(&mut r).is_some() {
                defer_values(core::slice::from_ref(&r.value), next, work);
            }
        }
        Pending::Map(mut map) => {
            if let Some(root) = Rc::get_mut(&mut map).and_then(|m| m.root()) {
                defer(Pending::Branch(root), next, work);
            }
        }
        Pending::Branch(mut branch) => {
            if Rc::get_mut(&mut branch).is_some() {
                for part in branch.parts() {
                    defer(
                        match part {
                            Part::Branch(b) => Pending::Branch(b),
                            Part::Leaf(es) => Pending::Leaf(es),
                        },
                        next,
                        work,
                    );
                }
            }
        }
        Pending::Leaf(mut entries) => {
            if Rc::get_mut(&mut entries).is_some() {
                for entry in entries.iter() {
                    defer_values(core::slice::from_ref(entry.value()), next, work);
                }
            }
        }
        Pending::Node(Node::Leaf(mut items)) => {
            if Rc::get_mut(&mut items).is_some() {
                defer_values(&items, next, work);
            }
        }
        Pending::Node(Node::Branch(mut children)) => {
            if Rc::get_mut(&mut children).is_some() {
                for child in children.iter() {
                    defer(Pending::Node(child.clone()), next, work);
                }
            }
        }
    }
}

fn defer_values(values: &[Value], next: &mut Option<Pending>, work: &mut Vec<Pending>) {
    for value in values {
        match &value.0 {
            Repr::List(list) => defer(Pending::List(list.clone()), next, work),
            Repr::Fn(f) => defer(Pending::Fn(f.clone()), next, work),
            Repr::Struct(s) => defer(Pending::Struct(s.clone()), next, work),
            Repr::Enum(e) => defer(Pending::Enum(e.clone()), next, work),
            Repr::Result(r) => defer(Pending::Result(r.clone()), next, work),
            Repr::Map(map) | Repr::Set(map) => defer(Pending::Map(map.clone()), next, work),
            Repr::Int(_)
            | Repr::Float(_)
            | Repr::Bool(_)
            | Repr::Nil
            | Repr::Void
            | Repr::String(_)
            | Repr::OwnedString(_)
            | Repr::Bytes(_)
            | Repr::Range { .. } => {}
        }
    }
}

/// Past the limit of memory the subtree is leaked: never a recursion or an
/// abort.
fn defer(item: Pending, next: &mut Option<Pending>, work: &mut Vec<Pending>) {
    if next.is_none() {
        *next = Some(item);
    } else if work.try_reserve(1).is_ok() {
        work.push(item);
    } else {
        mem::forget(item);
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
