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

use crate::value::{Value, probe_rc_slice};

const BITS: u32 = 5;
const WIDTH: usize = 1 << BITS;
const MASK: usize = WIDTH - 1;

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Empty,
    Branch(Rc<[Node]>),
    Leaf(Rc<[Value]>),
}

#[derive(Debug, Clone)]
pub struct List {
    len: usize,
    packed_ints: bool,
    shift: u32,
    root: Option<Node>,
    tail: Rc<[Value]>,
}

impl Node {
    fn drain_values(self, visit: &mut impl FnMut(&mut Value)) {
        match self {
            Self::Empty => {}
            Self::Branch(mut nodes) => {
                if let Some(nodes) = Rc::get_mut(&mut nodes) {
                    for node in nodes {
                        core::mem::replace(node, Self::Empty).drain_values(visit);
                    }
                }
            }
            Self::Leaf(mut values) => {
                if let Some(values) = Rc::get_mut(&mut values) {
                    values.iter_mut().for_each(visit);
                }
            }
        }
    }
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

fn try_slice<T: Clone>(items: &[T]) -> Result<Rc<[T]>, TryReserveError> {
    probe_rc_slice::<T>(items.len())?;
    Ok(Rc::from(items))
}

/// A chunk of `len` items, each made in its place: the room is asked for once.
#[allow(
    clippy::disallowed_methods,
    reason = "the room is probed, and the length of a range is known"
)]
fn try_filled<T>(len: usize, item: impl FnMut(usize) -> T) -> Result<Rc<[T]>, TryReserveError> {
    probe_rc_slice::<T>(len)?;
    Ok((0..len).map(item).collect())
}

fn try_with_child(
    children: &[Node],
    at: usize,
    child: Node,
) -> Result<Rc<[Node]>, TryReserveError> {
    let len = children.len().max(at.saturating_add(1));
    try_filled(len, |i| match children.get(i) {
        Some(other) if i != at => other.clone(),
        _ => child.clone(),
    })
}

fn path_to(level: u32, leaf: Node) -> Result<Node, TryReserveError> {
    let mut node = leaf;
    let mut at = 0;
    while at < level {
        node = Node::Branch(try_slice(&[node])?);
        at = at.saturating_add(BITS);
    }
    Ok(node)
}

fn insert_leaf(node: &Node, level: u32, index: usize, leaf: Node) -> Result<Node, TryReserveError> {
    let Node::Branch(children) = node else {
        return Ok(node.clone());
    };
    let at = slot(index, level);
    let below = level.saturating_sub(BITS);
    let child = match children.get(at) {
        Some(child) if below > 0 => insert_leaf(child, below, index, leaf),
        _ => path_to(below, leaf),
    }?;
    Ok(Node::Branch(try_with_child(children, at, child)?))
}

fn try_set_in(
    node: &Node,
    level: u32,
    index: usize,
    value: Value,
) -> Result<Option<Node>, TryReserveError> {
    match node {
        Node::Empty => Ok(None),
        Node::Leaf(items) => Ok(try_with_item(items, index & MASK, value)?.map(Node::Leaf)),
        Node::Branch(children) => {
            let at = slot(index, level);
            let Some(child) = children.get(at) else {
                return Ok(None);
            };
            let Some(child) = try_set_in(child, level.saturating_sub(BITS), index, value)? else {
                return Ok(None);
            };
            Ok(Some(Node::Branch(try_with_child(children, at, child)?)))
        }
    }
}

fn try_with_item(
    items: &[Value],
    at: usize,
    value: Value,
) -> Result<Option<Rc<[Value]>>, TryReserveError> {
    if items.get(at).is_none() {
        return Ok(None);
    }
    let chunk = try_filled(items.len(), |i| match items.get(i) {
        Some(other) if i != at => other.clone(),
        _ => value.clone(),
    })?;
    Ok(Some(chunk))
}

/// The node with only its first `keep` leaves (`keep` at least 1).
#[allow(
    clippy::disallowed_methods,
    reason = "room for the retained children is reserved"
)]
fn try_trim(node: &Node, level: u32, keep: usize) -> Result<Node, TryReserveError> {
    let Node::Branch(children) = node else {
        return Ok(node.clone());
    };
    let below = level.saturating_sub(BITS);
    let full = keep.wrapping_shr(below);
    let rest = keep & leaves_under(below).wrapping_sub(1);
    let trimmed = if rest > 0 {
        children
            .get(full)
            .map(|child| try_trim(child, below, rest))
            .transpose()?
    } else {
        None
    };
    let head = children.len().min(full);
    let mut kept: Vec<Node> = reserved(head.saturating_add(usize::from(trimmed.is_some())))?;
    kept.extend(children.iter().take(full).cloned());
    if let Some(child) = trimmed {
        kept.push(child);
    }
    Ok(Node::Branch(try_slice(&kept)?))
}

impl Default for List {
    fn default() -> Self {
        Self::new()
    }
}

impl List {
    pub fn new() -> Self {
        match Self::try_build(0, core::iter::empty()) {
            Ok(list) => list,
            Err(_) => alloc::alloc::handle_alloc_error(core::alloc::Layout::new::<[usize; 2]>()),
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn packed_ints(&self) -> bool {
        self.packed_ints
    }

    pub(crate) fn int_chunk_end(index: usize, len: usize) -> usize {
        (index & !MASK).saturating_add(WIDTH).min(len)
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
                Node::Empty => return None,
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

    #[cfg(any(test, feature = "testkit"))]
    pub fn push(&self, value: Value) -> List {
        infallible(self.try_push(value))
    }

    pub fn try_push(&self, value: Value) -> Result<List, TryReserveError> {
        let len = self.len.saturating_add(1);
        let packed_ints = (self.is_empty() || self.packed_ints) && value.as_int().is_some();
        if self.tail.len() < WIDTH {
            let tail = chunk_from(
                self.tail.iter().cloned().chain(iter::once(value)),
                self.tail.len().saturating_add(1),
            )?;
            return Ok(List {
                len,
                packed_ints,
                tail,
                root: self.root.clone(),
                shift: self.shift,
            });
        }
        self.promote(try_slice(&[value])?, packed_ints)
    }

    fn promote(&self, tail: Rc<[Value]>, packed_ints: bool) -> Result<List, TryReserveError> {
        let len = self.len.saturating_add(tail.len());
        let leaf = Node::Leaf(self.tail.clone());
        let (root, shift) = match &self.root {
            None => (Node::Branch(try_slice(&[leaf])?), BITS),
            Some(root) if self.tail_off() >> BITS >= leaves_under(self.shift) => {
                let kids = [root.clone(), path_to(self.shift, leaf)?];
                (
                    Node::Branch(try_slice(&kids)?),
                    self.shift.saturating_add(BITS),
                )
            }
            Some(root) => (
                insert_leaf(root, self.shift, self.tail_off(), leaf)?,
                self.shift,
            ),
        };
        Ok(List {
            len,
            packed_ints,
            shift,
            root: Some(root),
            tail,
        })
    }

    pub fn concat(&self, other: &List) -> Result<List, TryReserveError> {
        if other.is_empty() {
            return Ok(self.clone());
        }
        if self.is_empty() {
            return Ok(other.clone());
        }
        let mut items = other.iter().cloned();
        let packed_ints = self.packed_ints && other.packed_ints;
        let mut out = self.clone();
        out.packed_ints = packed_ints;
        while out.tail.len() < WIDTH {
            let Some(item) = items.next() else {
                return Ok(out);
            };
            out = out.try_push(item)?;
        }
        while items.len() > 0 {
            let len = items.len().min(WIDTH);
            out = out.promote(chunk_from(&mut items, len)?, packed_ints)?;
        }
        Ok(out)
    }

    /// The list with item `i` replaced, or `None` when `i` is out of range.
    #[cfg(any(test, feature = "testkit"))]
    pub fn set(&self, i: usize, value: Value) -> Option<List> {
        infallible(self.try_set(i, value))
    }

    /// The list with item `i` replaced, or `Ok(None)` when `i` is out of range.
    pub fn try_set(&self, i: usize, value: Value) -> Result<Option<List>, TryReserveError> {
        if i >= self.len {
            return Ok(None);
        }
        let packed_ints = self.packed_ints && value.as_int().is_some();
        let off = self.tail_off();
        if i >= off {
            let Some(tail) = try_with_item(&self.tail, i.saturating_sub(off), value)? else {
                return Ok(None);
            };
            return Ok(Some(List {
                tail,
                packed_ints,
                root: self.root.clone(),
                ..*self
            }));
        }
        let Some(root) = self.root.as_ref() else {
            return Ok(None);
        };
        let Some(root) = try_set_in(root, self.shift, i, value)? else {
            return Ok(None);
        };
        Ok(Some(List {
            root: Some(root),
            packed_ints,
            tail: self.tail.clone(),
            ..*self
        }))
    }

    /// The first `n` items (all of them when `n` is past the end).
    #[cfg(any(test, feature = "testkit"))]
    pub fn take(&self, n: usize) -> List {
        infallible(self.try_take(n))
    }

    /// The first `n` items (all of them when `n` is past the end).
    pub fn try_take(&self, n: usize) -> Result<List, TryReserveError> {
        if n >= self.len {
            return Ok(self.clone());
        }
        let packed_ints = n > 0 && self.packed_ints;
        let kept_tail = tail_len(n);
        let off = n.saturating_sub(kept_tail);
        if off == self.tail_off() {
            let tail = try_slice(self.tail.get(..kept_tail).unwrap_or(&self.tail))?;
            return Ok(List {
                len: n,
                packed_ints,
                tail,
                root: self.root.clone(),
                shift: self.shift,
            });
        }
        let tail = match self.chunk(off) {
            Some(leaf) => try_slice(leaf.get(..kept_tail).unwrap_or(leaf))?,
            None => try_slice(&[])?,
        };
        let keep = off >> BITS;
        let Some(root) = self.root.as_ref().filter(|_| keep > 0) else {
            return Ok(List {
                len: n,
                packed_ints,
                shift: 0,
                root: None,
                tail,
            });
        };
        let shift = shift_for(keep);
        let mut root = try_trim(root, self.shift, keep)?;
        let mut level = self.shift;
        while level > shift {
            let Node::Branch(children) = &root else { break };
            let Some(first) = children.first().cloned() else {
                break;
            };
            root = first;
            level = level.saturating_sub(BITS);
        }
        Ok(List {
            len: n,
            packed_ints,
            shift,
            root: Some(root),
            tail,
        })
    }

    pub fn try_drop(&self, n: usize) -> Result<List, TryReserveError> {
        let len = self.len.saturating_sub(n);
        let mut list = List::try_build(len, self.iter().skip(n).cloned())?;
        list.packed_ints = self.packed_ints && len > 0;
        Ok(list)
    }

    pub fn try_reverse(&self) -> Result<List, TryReserveError> {
        let items = (0..self.len).rev().filter_map(|index| self.get(index));
        let mut list = List::try_build(self.len, items.cloned())?;
        list.packed_ints = self.packed_ints;
        Ok(list)
    }

    pub fn iter(&self) -> Iter<'_> {
        Iter {
            list: self,
            yielded: 0,
            chunk: &[],
        }
    }

    pub(crate) fn drain_values(self, visit: &mut impl FnMut(&mut Value)) {
        let Self { mut tail, root, .. } = self;
        if let Some(tail) = Rc::get_mut(&mut tail) {
            tail.iter_mut().for_each(&mut *visit);
        }
        drop(tail);
        if let Some(root) = root {
            root.drain_values(visit);
        }
    }
}

#[cfg(any(test, feature = "testkit"))]
fn infallible<T>(result: Result<T, TryReserveError>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => alloc::alloc::handle_alloc_error(core::alloc::Layout::new::<Value>()),
    }
}

fn chunk_from(
    mut items: impl Iterator<Item = Value>,
    len: usize,
) -> Result<Rc<[Value]>, TryReserveError> {
    try_filled(len, |_| {
        let item = items.next();
        debug_assert!(item.is_some(), "try_build: the iterator is short");
        item.unwrap_or_else(Value::nil)
    })
}

fn reserved<T>(n: usize) -> Result<Vec<T>, TryReserveError> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)?;
    Ok(v)
}

impl List {
    #[allow(
        clippy::disallowed_methods,
        reason = "each trie level is reserved before filling it"
    )]
    pub fn try_build(
        n: usize,
        items: impl Iterator<Item = Value>,
    ) -> Result<List, TryReserveError> {
        let off = n.saturating_sub(tail_len(n));
        let mut packed_ints = n > 0;
        let mut items = items
            .take(n)
            .inspect(|item| packed_ints &= item.as_int().is_some());
        let mut level: Vec<Node> = reserved(off >> BITS)?;
        for _ in 0..off >> BITS {
            level.push(Node::Leaf(chunk_from(&mut items, WIDTH)?));
        }
        let tail = chunk_from(items, tail_len(n))?;
        if level.is_empty() {
            return Ok(Self {
                len: n,
                packed_ints,
                shift: 0,
                root: None,
                tail,
            });
        }
        let mut shift: u32 = 0;
        while level.len() > 1 || shift == 0 {
            let mut up = reserved(level.len().div_ceil(WIDTH))?;
            for kids in level.chunks(WIDTH) {
                up.push(Node::Branch(try_slice(kids)?));
            }
            level = up;
            shift = shift.saturating_add(BITS);
        }
        Ok(Self {
            len: n,
            packed_ints,
            shift,
            root: level.pop(),
            tail,
        })
    }
}

#[cfg(any(test, feature = "testkit"))]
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

#[cfg(any(test, feature = "testkit"))]
#[allow(clippy::disallowed_methods)]
impl FromIterator<Value> for List {
    fn from_iter<I: IntoIterator<Item = Value>>(items: I) -> Self {
        Self::from(items.into_iter().collect::<Vec<_>>())
    }
}

/// The items in order, one descent per leaf.
#[derive(Clone)]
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
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Child counts of every branch, top down; leaves count their items.
    fn shape(node: &Node, out: &mut Vec<usize>) {
        match node {
            Node::Empty => {}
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

    #[test]
    fn a_changed_chunk_is_the_only_memory_asked_for() {
        use micro_testkit::Counting;

        for n in [0, 1, 30, 31] {
            let list = List::from((0..n).map(Value::int).collect::<Vec<_>>());
            let chunk = |len: usize| size_of::<[usize; 2]>() + len * size_of::<Value>();
            let (asked, longer) = Counting::peak_of(|| list.push(Value::nil()));
            assert_eq!(asked, chunk(longer.len()), "push on {n}");
            let (asked, _set) = Counting::peak_of(|| longer.set(0, Value::int(7)));
            assert_eq!(asked, chunk(longer.len()), "set in {}", longer.len());
        }
    }

    /// An iterator shorter than `n` would break the shape; a debug build says so.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "the iterator is short")]
    fn a_short_iterator_is_caught() {
        let _ = List::try_build(33, (0..32).map(Value::int));
    }
}
