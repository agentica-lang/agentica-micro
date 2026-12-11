//! The persistent list: a 32-way trie with a tail, as the C VM's
//! (`docs/vm/17-lists.md` 17.2). An update copies the path to the change and
//! shares the rest.
//!
//! The shape is canonical. The last 1 to 32 items are the tail (none for an
//! empty list); the first `len - tail.len()` items are full leaves of 32. The
//! root is a branch of level `shift`, the smallest multiple of 5 (at least 5)
//! that holds the leaves, and a branch of level `L` picks the child at
//! `(i >> L) & 31`; leaves are level 0. A list has one shape whichever way it
//! was built. Recursion here follows the depth of the trie (13 levels at most),
//! never the nesting of values.

use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::iter;

use crate::value::Value;

const BITS: u32 = 5;
const WIDTH: usize = 1 << BITS;
const MASK: usize = WIDTH - 1;

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Branch(Rc<[Node]>),
    Leaf(Rc<[Value]>),
}

#[derive(Debug, Clone)]
pub struct List {
    len: usize,
    shift: u32,
    root: Option<Node>,
    tail: Rc<[Value]>,
}

fn slot(i: usize, level: u32) -> usize {
    i.wrapping_shr(level) & MASK
}

/// The leaves under a node of this level.
fn leaves_under(level: u32) -> usize {
    1usize.checked_shl(level).unwrap_or(usize::MAX)
}

fn tail_len(len: usize) -> usize {
    len.checked_sub(1)
        .map_or(0, |n| (n & MASK).saturating_add(1))
}

/// The smallest root level that holds `leaves` leaves.
fn shift_for(leaves: usize) -> u32 {
    let mut shift = BITS;
    while leaves > leaves_under(shift) {
        shift = shift.saturating_add(BITS);
    }
    shift
}

/// `children` with the one at `at` replaced, or added when `at` is the end.
fn with_child(children: &[Node], at: usize, child: Node) -> Rc<[Node]> {
    let mut out = Vec::with_capacity(children.len().saturating_add(1));
    out.extend(children.iter().take(at).cloned());
    out.push(child);
    out.extend(children.iter().skip(at.saturating_add(1)).cloned());
    Rc::from(out)
}

/// A path of one-child branches from `level` down to the leaf.
fn path_to(level: u32, leaf: Node) -> Node {
    let mut node = leaf;
    let mut at = 0;
    while at < level {
        node = Node::Branch(Rc::from([node]));
        at = at.saturating_add(BITS);
    }
    node
}

fn insert_leaf(node: &Node, level: u32, index: usize, leaf: Node) -> Node {
    let Node::Branch(children) = node else {
        return node.clone();
    };
    let at = slot(index, level);
    let below = level.saturating_sub(BITS);
    let child = match children.get(at) {
        Some(child) if below > 0 => insert_leaf(child, below, index, leaf),
        _ => path_to(below, leaf),
    };
    Node::Branch(with_child(children, at, child))
}

fn set_in(node: &Node, level: u32, index: usize, value: Value) -> Option<Node> {
    match node {
        Node::Leaf(items) => Some(Node::Leaf(with_item(items, index & MASK, value)?)),
        Node::Branch(children) => {
            let at = slot(index, level);
            let child = set_in(children.get(at)?, level.saturating_sub(BITS), index, value)?;
            Some(Node::Branch(with_child(children, at, child)))
        }
    }
}

fn with_item(items: &[Value], at: usize, value: Value) -> Option<Rc<[Value]>> {
    items.get(at)?;
    Some(
        items
            .iter()
            .enumerate()
            .map(|(i, old)| if i == at { value.clone() } else { old.clone() })
            .collect(),
    )
}

/// The node with only its first `keep` leaves (`keep` at least 1).
fn trim(node: &Node, level: u32, keep: usize) -> Node {
    let Node::Branch(children) = node else {
        return node.clone();
    };
    let below = level.saturating_sub(BITS);
    let full = keep.wrapping_shr(below);
    let rest = keep & leaves_under(below).wrapping_sub(1);
    let mut kept: Vec<Node> = children.iter().take(full).cloned().collect();
    if rest > 0 {
        kept.extend(children.get(full).map(|child| trim(child, below, rest)));
    }
    Node::Branch(Rc::from(kept))
}

impl Default for List {
    fn default() -> Self {
        Self::new()
    }
}

impl List {
    pub fn new() -> Self {
        Self {
            len: 0,
            shift: 0,
            root: None,
            tail: Rc::from([]),
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn tail_off(&self) -> usize {
        self.len.saturating_sub(self.tail.len())
    }

    /// The leaf or the tail that holds item `i`, which starts at `i & !31`.
    fn chunk(&self, i: usize) -> Option<&[Value]> {
        if i >= self.tail_off() {
            return Some(&self.tail);
        }
        let mut node = self.root.as_ref()?;
        let mut level = self.shift;
        loop {
            match node {
                Node::Leaf(items) => return Some(items),
                Node::Branch(children) => {
                    node = children.get(slot(i, level))?;
                    level = level.saturating_sub(BITS);
                }
            }
        }
    }

    pub fn get(&self, i: usize) -> Option<&Value> {
        if i >= self.len {
            return None;
        }
        self.chunk(i)?.get(i & MASK)
    }

    pub fn push(&self, value: Value) -> List {
        let len = self.len.saturating_add(1);
        if self.tail.len() < WIDTH {
            let tail = self.tail.iter().cloned().chain(iter::once(value)).collect();
            return List {
                len,
                tail,
                root: self.root.clone(),
                shift: self.shift,
            };
        }
        self.promote(Rc::from([value]))
    }

    /// The list whose full tail has become a leaf and whose new tail is
    /// `tail`, 1 to 32 items.
    fn promote(&self, tail: Rc<[Value]>) -> List {
        let len = self.len.saturating_add(tail.len());
        let leaf = Node::Leaf(self.tail.clone());
        let (root, shift) = match &self.root {
            None => (Node::Branch(Rc::from([leaf])), BITS),
            Some(root) if self.tail_off() >> BITS >= leaves_under(self.shift) => {
                let kids = [root.clone(), path_to(self.shift, leaf)];
                (
                    Node::Branch(Rc::from(kids)),
                    self.shift.saturating_add(BITS),
                )
            }
            Some(root) => (
                insert_leaf(root, self.shift, self.tail_off(), leaf),
                self.shift,
            ),
        };
        List {
            len,
            shift,
            root: Some(root),
            tail,
        }
    }

    /// The items of `self` and then those of `other`; the result shares the
    /// trie of `self`. When `other` has more than one leaf, the room for its
    /// items is asked first, once, and then it is added a leaf at a time
    /// (`agc_list_concat`), so no flat copy of the items is made.
    pub fn concat(&self, other: &List) -> Result<List, TryReserveError> {
        if other.is_empty() {
            return Ok(self.clone());
        }
        if self.is_empty() {
            return Ok(other.clone());
        }
        if other.len() <= WIDTH {
            return Ok(other
                .iter()
                .fold(self.clone(), |all, v| all.push(v.clone())));
        }
        probe(other.len())?;
        let mut items = other.iter().cloned();
        let mut out = self.clone();
        while out.tail.len() < WIDTH {
            let Some(item) = items.next() else {
                return Ok(out);
            };
            out = out.push(item);
        }
        loop {
            let tail: Rc<[Value]> = items.by_ref().take(WIDTH).collect();
            if tail.is_empty() {
                return Ok(out);
            }
            out = out.promote(tail);
        }
    }

    /// The list with item `i` replaced, or `None` when `i` is out of range.
    pub fn set(&self, i: usize, value: Value) -> Option<List> {
        if i >= self.len {
            return None;
        }
        let off = self.tail_off();
        if i >= off {
            let tail = with_item(&self.tail, i.saturating_sub(off), value)?;
            return Some(List {
                tail,
                root: self.root.clone(),
                ..*self
            });
        }
        let root = set_in(self.root.as_ref()?, self.shift, i, value)?;
        Some(List {
            root: Some(root),
            tail: self.tail.clone(),
            ..*self
        })
    }

    /// The first `n` items (all of them when `n` is past the end).
    pub fn take(&self, n: usize) -> List {
        if n >= self.len {
            return self.clone();
        }
        let kept_tail = tail_len(n);
        let off = n.saturating_sub(kept_tail);
        if off == self.tail_off() {
            return List {
                len: n,
                tail: self.tail.iter().take(kept_tail).cloned().collect(),
                root: self.root.clone(),
                shift: self.shift,
            };
        }
        let tail: Rc<[Value]> = self
            .chunk(off)
            .map(|leaf| leaf.iter().take(kept_tail).cloned().collect())
            .unwrap_or_else(|| Rc::from([]));
        let keep = off >> BITS;
        let Some(root) = self.root.as_ref().filter(|_| keep > 0) else {
            return List {
                len: n,
                shift: 0,
                root: None,
                tail,
            };
        };
        let shift = shift_for(keep);
        let mut root = trim(root, self.shift, keep);
        let mut level = self.shift;
        while level > shift {
            let Node::Branch(children) = &root else { break };
            let Some(first) = children.first().cloned() else {
                break;
            };
            root = first;
            level = level.saturating_sub(BITS);
        }
        List {
            len: n,
            shift,
            root: Some(root),
            tail,
        }
    }

    pub fn iter(&self) -> Iter<'_> {
        Iter {
            list: self,
            yielded: 0,
            chunk: &[],
        }
    }

    pub(crate) fn root(&self) -> Option<&Node> {
        self.root.as_ref()
    }

    pub(crate) fn tail(&self) -> &[Value] {
        &self.tail
    }
}

/// Asks for the room of `n` items, and gives it back at once: the one question
/// to the heap before a build of `n` items, which then makes its nodes.
///
/// The leaves, the branches and the counts of the nodes weigh a few per cent
/// on the items, so the question is for `n + n / 16` of them.
fn probe(n: usize) -> Result<(), TryReserveError> {
    Vec::<Value>::new().try_reserve_exact(n.saturating_add(n / 16))
}

fn reserved<T>(n: usize) -> Result<Vec<T>, TryReserveError> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)?;
    Ok(v)
}

impl List {
    /// The list of the first `n` items of `items`, which must give that many,
    /// built in one pass in the canonical shape: leaves of 32 straight from
    /// the iterator, then the branch levels, the vector of each level
    /// reserved. The heap is asked for `n` items first, so a list that cannot
    /// fit is an `Err` before anything is built. No flat vector of the items
    /// is made.
    pub fn try_build(
        n: usize,
        items: impl Iterator<Item = Value>,
    ) -> Result<List, TryReserveError> {
        probe(n)?;
        let off = n.saturating_sub(tail_len(n));
        let mut items = items.take(n);
        let mut level: Vec<Node> = reserved(off >> BITS)?;
        for _ in 0..off >> BITS {
            let leaf: Rc<[Value]> = items.by_ref().take(WIDTH).collect();
            debug_assert_eq!(leaf.len(), WIDTH, "try_build: the iterator is short");
            level.push(Node::Leaf(leaf));
        }
        let tail: Rc<[Value]> = items.collect();
        debug_assert_eq!(tail.len(), tail_len(n), "try_build: the iterator is short");
        if level.is_empty() {
            return Ok(Self {
                len: n,
                shift: 0,
                root: None,
                tail,
            });
        }
        let mut shift: u32 = 0;
        while level.len() > 1 || shift == 0 {
            let mut up = reserved(level.len().div_ceil(WIDTH))?;
            up.extend(level.chunks(WIDTH).map(|kids| Node::Branch(Rc::from(kids))));
            level = up;
            shift = shift.saturating_add(BITS);
        }
        Ok(Self {
            len: n,
            shift,
            root: level.pop(),
            tail,
        })
    }
}

impl From<Vec<Value>> for List {
    /// For tests and for lists that the program text bounds; an amount of data
    /// that a program chooses is `try_build`. A heap that cannot hold it
    /// aborts, as any allocation of the crate does.
    fn from(items: Vec<Value>) -> Self {
        let n = items.len();
        match List::try_build(n, items.into_iter()) {
            Ok(list) => list,
            Err(_) => alloc::alloc::handle_alloc_error(core::alloc::Layout::new::<Value>()),
        }
    }
}

impl FromIterator<Value> for List {
    fn from_iter<I: IntoIterator<Item = Value>>(items: I) -> Self {
        Self::from(items.into_iter().collect::<Vec<_>>())
    }
}

/// The items in order, one descent per leaf.
pub struct Iter<'a> {
    list: &'a List,
    yielded: usize,
    chunk: &'a [Value],
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a Value;

    fn next(&mut self) -> Option<&'a Value> {
        if self.chunk.is_empty() {
            if self.yielded >= self.list.len {
                return None;
            }
            self.chunk = self.list.chunk(self.yielded)?;
        }
        let (item, rest) = self.chunk.split_first()?;
        self.chunk = rest;
        self.yielded = self.yielded.saturating_add(1);
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.list.len.saturating_sub(self.yielded);
        (left, Some(left))
    }
}

impl ExactSizeIterator for Iter<'_> {}

impl<'a> IntoIterator for &'a List {
    type Item = &'a Value;
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Child counts of every branch, top down; leaves count their items.
    fn shape(node: &Node, out: &mut Vec<usize>) {
        match node {
            Node::Leaf(items) => out.push(items.len()),
            Node::Branch(children) => {
                out.push(children.len());
                children.iter().for_each(|child| shape(child, out));
            }
        }
    }

    fn outline(list: &List) -> (usize, u32, usize, Vec<usize>) {
        let mut nodes = vec![];
        list.root.iter().for_each(|root| shape(root, &mut nodes));
        (list.len, list.shift, list.tail.len(), nodes)
    }

    #[test]
    fn one_shape_whichever_way_the_list_was_built() {
        let items: Vec<Value> = (0..34_000).map(Value::int).collect();
        let big = List::from(items.clone());
        for n in [
            0, 1, 32, 33, 64, 1024, 1056, 1057, 1088, 1089, 2048, 4100, 32_800, 32_801, 33_824,
            33_825,
        ] {
            let bulk = List::from(items[..n].to_vec());
            let pushes = items[..n]
                .iter()
                .fold(List::new(), |l, v| l.push(v.clone()));
            let taken = big.take(n);
            assert_eq!(outline(&bulk), outline(&pushes), "push {n}");
            assert_eq!(outline(&bulk), outline(&taken), "take {n}");
        }
    }

    /// A concat has the shape of the list built by pushing every item, for
    /// every fill of the tail of the first and the second past one leaf or not.
    #[test]
    fn concat_has_the_canonical_shape_and_leaves_both_lists_alone() {
        let build = |from: i64, n: usize| -> List {
            (0..n).fold(List::new(), |l, k| {
                l.push(Value::int(from + i64::try_from(k).unwrap()))
            })
        };
        let lens = [0, 1, 31, 32, 33, 64, 65, 1024, 1056, 1057, 2049];
        for &a in &lens {
            for &b in &lens {
                let (x, y) = (build(0, a), build(10_000, b));
                let joined = x.concat(&y).unwrap();
                let model = build(0, a)
                    .iter()
                    .chain(y.iter())
                    .cloned()
                    .fold(List::new(), |l, v| l.push(v));
                assert_eq!(outline(&joined), outline(&model), "{a} + {b}");
                assert!(
                    joined
                        .iter()
                        .zip(model.iter())
                        .all(|(p, q)| p.equal(q) == Some(true))
                );
                assert_eq!(outline(&x), outline(&build(0, a)), "first {a}");
                assert_eq!(outline(&y), outline(&build(10_000, b)), "second {b}");
            }
        }
        let big = build(0, 33_824);
        let joined = big.concat(&build(0, 33)).unwrap();
        assert_eq!(joined.len(), 33_857);
        assert_eq!(joined.get(33_856).and_then(Value::as_int), Some(32));
    }

    /// An iterator shorter than `n` would break the shape; a debug build says so.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "the iterator is short")]
    fn a_short_iterator_is_caught() {
        let _ = List::try_build(33, (0..32).map(Value::int));
    }
}
