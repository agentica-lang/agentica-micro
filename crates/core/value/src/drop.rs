//! Dropping a list of lists without recursion (`docs/design.md` 5). The
//! children that nobody else holds go onto a work list, and the parent is
//! released while they still have a second owner, so no drop calls another
//! one for a nested value.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem;

use crate::list::{List, Node};
use crate::value::{Repr, Value};

enum Pending {
    List(Rc<List>),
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

fn held_alone(node: &Node) -> bool {
    match node {
        Node::Leaf(items) => Rc::strong_count(items) == 1,
        Node::Branch(children) => Rc::strong_count(children) == 1,
    }
}

/// Queues the children that only this parent holds; a shared one is left to
/// its other owners, and the parent's release only lowers its count.
fn release(item: Pending, work: &mut Vec<Pending>) {
    match item {
        Pending::List(list) => {
            defer_values(list.tail(), work);
            if let Some(root) = list.root().filter(|root| held_alone(root)) {
                defer(Pending::Node(root.clone()), work);
            }
        }
        Pending::Node(Node::Leaf(items)) => defer_values(&items, work),
        Pending::Node(Node::Branch(children)) => {
            for child in children.iter().filter(|child| held_alone(child)) {
                defer(Pending::Node(child.clone()), work);
            }
        }
    }
}

fn defer_values(values: &[Value], work: &mut Vec<Pending>) {
    for value in values {
        match &value.0 {
            Repr::List(list) if Rc::strong_count(list) == 1 => {
                defer(Pending::List(list.clone()), work);
            }
            Repr::List(_)
            | Repr::Int(_)
            | Repr::Float(_)
            | Repr::Bool(_)
            | Repr::Nil
            | Repr::Void
            | Repr::String(_) => {}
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
}
