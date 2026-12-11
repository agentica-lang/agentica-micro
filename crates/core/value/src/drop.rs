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

fn release(item: Pending, work: &mut Vec<Pending>) {
    match item {
        Pending::List(mut list) => {
            if Rc::get_mut(&mut list).is_some() {
                defer_values(list.tail(), work);
                defer_node(list.root(), work);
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
        if let Repr::List(list) = &value.0 {
            defer(Pending::List(list.clone()), work);
        }
    }
}

fn defer_node(root: Option<&Node>, work: &mut Vec<Pending>) {
    if let Some(root) = root {
        defer(Pending::Node(root.clone()), work);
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
