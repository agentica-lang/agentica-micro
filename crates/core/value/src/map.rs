//! The persistent map: a 32-way hash trie (as the C VM's, `vm/map.c`) whose
//! entries carry the number they were inserted with. An update copies the path
//! to the change and shares the rest. The order of the keys is the order of
//! first insertion: a repeated key keeps its place, a key deleted and put
//! again goes last. Keys are Ints, Strings and Bytes.
//!
//! Recursion here follows the depth of the trie (13 levels at most), never the
//! nesting of values.

use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::hash::key_hash;
use crate::value::{Repr, Value, try_rc};

const BITS: u32 = 5;
const MASK: u64 = 31;
/// Branches on a path: shifts 0, 5, ..., 60 of a 64-bit hash.
const MAX_DEPTH: usize = 13;
const _: () = assert!(MAX_DEPTH * BITS as usize >= 64 && (MAX_DEPTH - 1) * (BITS as usize) < 64);

/// A key with its value, the hash of the key and the number it came in with.
#[derive(Debug, Clone)]
pub struct Entry {
    hash: u64,
    seq: u64,
    key: Value,
    value: Value,
}

impl Entry {
    pub fn key(&self) -> &Value {
        &self.key
    }

    pub fn value(&self) -> &Value {
        &self.value
    }
}

#[derive(Debug, Clone)]
enum Slot {
    /// The entries whose keys have this whole hash: one, unless they collide.
    Leaf(Rc<Vec<Entry>>),
    Branch(Rc<Branch>),
}

#[derive(Debug)]
pub(crate) struct Branch {
    bitmap: u32,
    slots: Vec<Slot>,
}

impl Branch {
    fn drain_values(self, visit: &mut impl FnMut(&mut Value)) {
        for slot in self.slots {
            match slot {
                Slot::Branch(branch) => {
                    if let Ok(branch) = Rc::try_unwrap(branch) {
                        branch.drain_values(visit);
                    }
                }
                Slot::Leaf(entries) => {
                    if let Ok(entries) = Rc::try_unwrap(entries) {
                        for mut entry in entries {
                            visit(&mut entry.value);
                        }
                    }
                }
            }
        }
    }
}

/// Why a map could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildError {
    /// A key that is neither an Int nor a String.
    BadKey,
    /// The heap cannot hold the entries.
    Heap,
}

/// A key that is neither an Int nor a String.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadKey;

#[derive(Debug, Clone)]
pub struct Map {
    len: usize,
    next_seq: u64,
    dead: usize,
    root: Option<Rc<Branch>>,
}

fn bit(hash: u64, shift: u32) -> u32 {
    let at = u32::try_from(hash.wrapping_shr(shift) & MASK).unwrap_or(0);
    1u32.wrapping_shl(at)
}

/// Where the slot of `bit` is among the slots of `bitmap`.
fn position(bitmap: u32, bit: u32) -> usize {
    usize::try_from((bitmap & bit.wrapping_sub(1)).count_ones()).unwrap_or(0)
}

fn same_key(a: &Value, b: &Value) -> bool {
    if let (Some(a), Some(b)) = (a.as_str(), b.as_str()) {
        return a == b;
    }
    match (&a.0, &b.0) {
        (Repr::Int(x), Repr::Int(y)) => x == y,
        (Repr::UInt64(x), Repr::UInt64(y)) => x == y,
        (Repr::Bytes(x), Repr::Bytes(y)) => x == y,
        _ => false,
    }
}

enum Edit {
    Insert(Slot),
    Replace(Slot),
    Remove,
}

/// `slots` with the edit applied at `at`.
#[allow(
    clippy::disallowed_methods,
    reason = "capacity matches the edited slot count"
)]
fn spliced(slots: &[Slot], at: usize, edit: Edit) -> Result<Vec<Slot>, BuildError> {
    let (room, skip) = match edit {
        Edit::Insert(_) => (slots.len().saturating_add(1), at),
        Edit::Replace(_) => (slots.len(), at.saturating_add(1)),
        Edit::Remove => (slots.len().saturating_sub(1), at.saturating_add(1)),
    };
    let mut out = reserved(room)?;
    out.extend(slots.iter().take(at).cloned());
    match edit {
        Edit::Insert(slot) | Edit::Replace(slot) => out.push(slot),
        Edit::Remove => {}
    }
    out.extend(slots.iter().skip(skip).cloned());
    Ok(out)
}

fn reserved<T>(n: usize) -> Result<Vec<T>, BuildError> {
    let mut items = Vec::new();
    items.try_reserve_exact(n).map_err(|_| BuildError::Heap)?;
    Ok(items)
}

fn shared<T>(value: T) -> Result<Rc<T>, BuildError> {
    try_rc(value).map_err(|_| BuildError::Heap)
}

#[cfg(any(test, feature = "testkit"))]
fn legacy(result: Result<Map, BuildError>) -> Result<Map, BadKey> {
    match result {
        Ok(map) => Ok(map),
        Err(BuildError::BadKey) => Err(BadKey),
        Err(BuildError::Heap) => {
            alloc::alloc::handle_alloc_error(core::alloc::Layout::new::<Branch>())
        }
    }
}

fn find<'a>(root: &'a Branch, hash: u64, key: &Value) -> Option<&'a Entry> {
    let mut node = root;
    let mut shift = 0;
    loop {
        let bit = bit(hash, shift);
        if node.bitmap & bit == 0 {
            return None;
        }
        match node.slots.get(position(node.bitmap, bit))? {
            Slot::Leaf(es) => return es.iter().find(|e| e.hash == hash && same_key(&e.key, key)),
            Slot::Branch(b) => {
                node = b;
                shift = shift.saturating_add(BITS);
            }
        }
    }
}

/// A slot that holds two entries of different hashes below `shift`, each in
/// its slot or `a` and `b` in one.
#[allow(clippy::disallowed_methods, reason = "room for both slots is reserved")]
fn pair(shift: u32, a: (u64, Slot), b: (u64, Slot)) -> Result<Slot, BuildError> {
    let (bit_a, bit_b) = (bit(a.0, shift), bit(b.0, shift));
    let slots = if bit_a == bit_b {
        let below = pair(shift.saturating_add(BITS), a, b)?;
        let mut slots = reserved(1)?;
        slots.push(below);
        slots
    } else {
        let mut slots = reserved(2)?;
        slots.extend(if bit_a < bit_b {
            [a.1, b.1]
        } else {
            [b.1, a.1]
        });
        slots
    };
    Ok(Slot::Branch(shared(Branch {
        bitmap: bit_a | bit_b,
        slots,
    })?))
}

struct Put<'a> {
    hash: u64,
    seq: u64,
    key: &'a Value,
    value: &'a Value,
}

impl Put<'_> {
    #[allow(clippy::disallowed_methods, reason = "one entry is reserved")]
    fn leaf(&self) -> Result<Slot, BuildError> {
        let mut entries = reserved(1)?;
        entries.push(Entry {
            hash: self.hash,
            seq: self.seq,
            key: self.key.clone(),
            value: self.value.clone(),
        });
        Ok(Slot::Leaf(shared(entries)?))
    }
}

/// `node` with the entry put under it, and whether the key is new.
#[allow(
    clippy::disallowed_methods,
    reason = "capacity includes the new entry when needed"
)]
fn put_in(node: &Branch, shift: u32, put: &Put<'_>) -> Result<(Branch, bool), BuildError> {
    let bit = bit(put.hash, shift);
    let at = position(node.bitmap, bit);
    let edit = |edit: Edit, bitmap: u32, added: bool| {
        let slots = spliced(&node.slots, at, edit)?;
        Ok((Branch { bitmap, slots }, added))
    };
    let Some(slot) = node.slots.get(at).filter(|_| node.bitmap & bit != 0) else {
        return edit(Edit::Insert(put.leaf()?), node.bitmap | bit, true);
    };
    let (keep, below) = (node.bitmap, shift.saturating_add(BITS));
    match slot {
        Slot::Leaf(es) if es.first().is_some_and(|e| e.hash == put.hash) => {
            let at = es.iter().position(|e| same_key(&e.key, put.key));
            let entry = |old: Option<&Entry>| Entry {
                hash: put.hash,
                seq: old.map_or(put.seq, |e| e.seq),
                key: old.map_or_else(|| put.key.clone(), |e| e.key.clone()),
                value: put.value.clone(),
            };
            let added = at.is_none();
            let mut all = reserved(es.len().saturating_add(usize::from(added)))?;
            all.extend(es.iter().enumerate().map(|(i, e)| {
                if Some(i) == at {
                    entry(Some(e))
                } else {
                    e.clone()
                }
            }));
            if added {
                all.push(entry(None));
            }
            edit(Edit::Replace(Slot::Leaf(shared(all)?)), keep, added)
        }
        Slot::Leaf(es) => {
            let hash = es.first().map_or(0, |e| e.hash);
            let merged = pair(below, (hash, slot.clone()), (put.hash, put.leaf()?))?;
            edit(Edit::Replace(merged), keep, true)
        }
        Slot::Branch(child) => {
            let (child, added) = put_in(child, below, put)?;
            edit(Edit::Replace(Slot::Branch(shared(child)?)), keep, added)
        }
    }
}

/// What taking a key out of a branch leaves.
enum Taken {
    Absent,
    /// The branch without the key, `None` when nothing is left.
    Now(Option<Branch>),
}

/// The slot that stands for `branch` in its parent: a branch that holds one
/// leaf is that leaf in the parent's slot.
fn folded(branch: Branch) -> Result<Slot, BuildError> {
    Ok(match branch.slots.as_slice() {
        [single @ Slot::Leaf(_)] => single.clone(),
        _ => Slot::Branch(shared(branch)?),
    })
}

#[allow(
    clippy::disallowed_methods,
    reason = "room for all retained collision entries is reserved"
)]
fn take_in(node: &Branch, shift: u32, hash: u64, key: &Value) -> Result<Taken, BuildError> {
    let bit = bit(hash, shift);
    let at = position(node.bitmap, bit);
    let Some(slot) = node.slots.get(at).filter(|_| node.bitmap & bit != 0) else {
        return Ok(Taken::Absent);
    };
    let without = |slots: Vec<Slot>, bitmap: u32| {
        Ok(Taken::Now(
            (!slots.is_empty()).then_some(Branch { bitmap, slots }),
        ))
    };
    let swapped = |slot: Slot| {
        Ok(Taken::Now(Some(Branch {
            bitmap: node.bitmap,
            slots: spliced(&node.slots, at, Edit::Replace(slot))?,
        })))
    };
    match slot {
        Slot::Leaf(es) => {
            let Some(k) = es.iter().position(|e| same_key(&e.key, key)) else {
                return Ok(Taken::Absent);
            };
            if es.len() == 1 {
                return without(spliced(&node.slots, at, Edit::Remove)?, node.bitmap & !bit);
            }
            let rest = es.iter().enumerate().filter(|(i, _)| *i != k);
            let mut left = reserved(es.len().saturating_sub(1))?;
            left.extend(rest.map(|(_, e)| e.clone()));
            swapped(Slot::Leaf(shared(left)?))
        }
        Slot::Branch(child) => match take_in(child, shift.saturating_add(BITS), hash, key)? {
            Taken::Absent => Ok(Taken::Absent),
            Taken::Now(None) => {
                without(spliced(&node.slots, at, Edit::Remove)?, node.bitmap & !bit)
            }
            Taken::Now(Some(rest)) => swapped(folded(rest)?),
        },
    }
}

/// The entries in the order of the trie, whichever it is.
pub struct Walk<'a> {
    stack: [Option<(&'a Branch, usize)>; MAX_DEPTH],
    depth: usize,
    entries: core::slice::Iter<'a, Entry>,
}

impl<'a> Iterator for Walk<'a> {
    type Item = &'a Entry;

    fn next(&mut self) -> Option<&'a Entry> {
        loop {
            if let Some(e) = self.entries.next() {
                return Some(e);
            }
            let top = self.depth.checked_sub(1)?;
            let (branch, at) = self.stack.get(top).copied().flatten()?;
            let Some(slot) = branch.slots.get(at) else {
                self.depth = top;
                continue;
            };
            *self.stack.get_mut(top)? = Some((branch, at.saturating_add(1)));
            match slot {
                Slot::Leaf(es) => self.entries = es.iter(),
                Slot::Branch(child) => {
                    *self.stack.get_mut(self.depth)? = Some((child, 0));
                    self.depth = self.depth.saturating_add(1);
                }
            }
        }
    }
}

impl Default for Map {
    fn default() -> Self {
        Self::new()
    }
}

impl Map {
    pub fn new() -> Self {
        Self {
            len: 0,
            next_seq: 0,
            dead: 0,
            root: None,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The value of `key`; `Err` for a key other than Int, String or Bytes.
    pub fn get(&self, key: &Value) -> Result<Option<&Value>, BadKey> {
        Ok(self.get_hashed(key_hash(key).ok_or(BadKey)?, key))
    }

    pub fn key_match_units(&self, key: &Value) -> usize {
        if key.byte_units() == 0 {
            return 0;
        }
        let entry = self
            .root
            .as_deref()
            .zip(key_hash(key))
            .and_then(|(root, hash)| find(root, hash, key));
        entry.map_or(0, |entry| key.equality_units(entry.key()))
    }

    pub fn key_units(&self, key: &Value) -> usize {
        key.byte_units().saturating_add(self.key_match_units(key))
    }

    pub fn subset_metered(&self, other: &Self, units: &mut usize) -> bool {
        if self.len > other.len {
            return false;
        }
        let mut missing_at = None;
        for entry in self.walk() {
            if !other.get(entry.key()).is_ok_and(|found| found.is_some()) {
                missing_at = Some(missing_at.map_or(entry.seq, |seq: u64| seq.max(entry.seq)));
            }
        }
        for entry in self
            .walk()
            .filter(|entry| missing_at.is_none_or(|seq| entry.seq > seq))
        {
            *units = units.saturating_add(other.key_match_units(entry.key()));
        }
        missing_at.is_none()
    }

    pub fn delete_units(&self, updated: &Self) -> usize {
        if !updated.is_empty() && updated.len != self.len && updated.dead == 0 {
            self.len.saturating_add(self.dead)
        } else {
            0
        }
    }

    fn get_hashed(&self, hash: u64, key: &Value) -> Option<&Value> {
        let root = self.root.as_deref()?;
        find(root, hash, key).map(Entry::value)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn put(&self, key: Value, value: Value) -> Result<Map, BadKey> {
        legacy(self.try_put(key, value))
    }

    pub fn try_put(&self, key: Value, value: Value) -> Result<Map, BuildError> {
        let hash = key_hash(&key).ok_or(BuildError::BadKey)?;
        self.try_put_hashed(hash, key, value)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn add(&self, key: Value, value: Value) -> Result<Map, BadKey> {
        legacy(self.try_add(key, value))
    }

    pub fn try_add(&self, key: Value, value: Value) -> Result<Map, BuildError> {
        let hash = key_hash(&key).ok_or(BuildError::BadKey)?;
        if self.get_hashed(hash, &key).is_some() {
            return Ok(self.clone());
        }
        self.try_put_hashed(hash, key, value)
    }

    pub fn try_extend(
        &self,
        pairs: impl Iterator<Item = (Value, Value)>,
    ) -> Result<Map, BuildError> {
        let mut map = self.clone();
        for (key, value) in pairs {
            map = map.try_add(key, value)?;
        }
        Ok(map)
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    fn put_hashed(&self, hash: u64, key: Value, value: Value) -> Map {
        legacy(self.try_put_hashed(hash, key, value)).unwrap()
    }

    fn try_put_hashed(&self, hash: u64, key: Value, value: Value) -> Result<Map, BuildError> {
        let put = Put {
            hash,
            seq: self.next_seq,
            key: &key,
            value: &value,
        };
        let empty = Branch {
            bitmap: 0,
            slots: Vec::new(),
        };
        let (root, added) = put_in(self.root.as_deref().unwrap_or(&empty), 0, &put)?;
        Ok(Map {
            len: self.len.saturating_add(usize::from(added)),
            next_seq: self.next_seq.saturating_add(u64::from(added)),
            dead: self.dead,
            root: Some(shared(root)?),
        })
    }

    pub fn try_build(pairs: impl Iterator<Item = (Value, Value)>) -> Result<Map, BuildError> {
        let mut map = Map::new();
        for (key, value) in pairs {
            map = map.try_put(key, value)?;
        }
        Ok(map)
    }

    pub(crate) fn drain_values(&mut self, visit: &mut impl FnMut(&mut Value)) {
        if let Some(root) = self.root.take().and_then(|root| Rc::try_unwrap(root).ok()) {
            root.drain_values(visit);
        }
    }

    #[cfg(test)]
    fn root(&self) -> Option<Rc<Branch>> {
        self.root.clone()
    }

    /// The map without `key`; the same map when it is not in.
    #[cfg(any(test, feature = "testkit"))]
    pub fn delete(&self, key: &Value) -> Result<Map, BadKey> {
        legacy(self.try_delete(key))
    }

    pub fn try_delete(&self, key: &Value) -> Result<Map, BuildError> {
        self.try_delete_hashed(key_hash(key).ok_or(BuildError::BadKey)?, key)
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    fn delete_hashed(&self, hash: u64, key: &Value) -> Map {
        legacy(self.try_delete_hashed(hash, key)).unwrap()
    }

    fn try_delete_hashed(&self, hash: u64, key: &Value) -> Result<Map, BuildError> {
        let Some(root) = self.root.as_deref() else {
            return Ok(self.clone());
        };
        Ok(match take_in(root, 0, hash, key)? {
            Taken::Absent => self.clone(),
            Taken::Now(None) => Map {
                len: 0,
                next_seq: self.next_seq,
                dead: 0,
                root: None,
            },
            Taken::Now(Some(rest)) => Map {
                len: self.len.saturating_sub(1),
                next_seq: self.next_seq,
                dead: if self.dead.saturating_add(1) < self.len {
                    self.dead.saturating_add(1)
                } else {
                    0
                },
                root: Some(shared(rest)?),
            },
        })
    }

    /// Every entry, in no order, with nothing allocated.
    pub fn walk(&self) -> Walk<'_> {
        let mut stack = [None; MAX_DEPTH];
        let mut depth = 0;
        if let (Some(root), Some(first)) = (self.root.as_deref(), stack.first_mut()) {
            *first = Some((root, 0));
            depth = 1;
        }
        Walk {
            stack,
            depth,
            entries: [].iter(),
        }
    }

    /// The entries in insertion order. The room for them is reserved first.
    #[allow(
        clippy::disallowed_methods,
        reason = "room for every map entry is reserved"
    )]
    pub fn entries(&self) -> Result<Vec<&Entry>, TryReserveError> {
        let mut out = Vec::new();
        out.try_reserve_exact(self.len)?;
        for entry in self.walk() {
            out.push(entry);
        }
        debug_assert_eq!(out.len(), self.len);
        out.sort_unstable_by_key(|e| e.seq);
        Ok(out)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
mod tests {
    use super::*;
    use alloc::vec;

    #[global_allocator]
    static COUNTING: micro_testkit::Counting = micro_testkit::Counting;

    #[test]
    fn a_collision_leaf_can_fail_without_editing_the_original() {
        use micro_testkit::Counting;

        let key = Value::int(1);
        let source = Map::new().put_hashed(7, key.clone(), Value::int(10));
        let shared = source.clone();
        let before = Counting::live();
        let failed = Counting::with_limit(size_of::<[Entry; 2]>().saturating_sub(1), || {
            source.try_put_hashed(7, Value::int(2), Value::int(20))
        });
        assert_eq!(failed.err(), Some(BuildError::Heap));
        assert_eq!(Counting::live(), before);
        assert_eq!(shared.len(), 1);
        assert_eq!(shared.get_hashed(7, &key).and_then(Value::as_int), Some(10));
    }

    #[test]
    fn add_leaves_a_member_alone() {
        let first = Map::new().add(Value::int(1), Value::int(10)).unwrap();
        let again = first.add(Value::int(1), Value::int(20)).unwrap();
        assert_eq!(
            again.get(&Value::int(1)).unwrap().and_then(Value::as_int),
            Some(10)
        );
        assert_eq!(again.len(), 1);
        let (a, b) = (first.root(), again.root());
        assert!(matches!((a, b), (Some(a), Some(b)) if Rc::ptr_eq(&a, &b)));
        assert_eq!(
            first.add(Value::float(1.0), Value::nil()).err(),
            Some(BadKey)
        );
    }

    /// A hash that sends keys to chosen slots: the key `n` is the hash `n`
    /// times a stride, so small keys share long prefixes of the hash.
    fn forced(n: i64, stride: u64) -> u64 {
        n.cast_unsigned().wrapping_mul(stride)
    }

    fn order(map: &Map) -> Vec<i64> {
        map.entries()
            .unwrap()
            .iter()
            .map(|e| e.key().as_int().unwrap())
            .collect()
    }

    fn depth(slot: &Slot) -> usize {
        match slot {
            Slot::Branch(b) => 1 + b.slots.iter().map(depth).max().unwrap_or(0),
            _ => 0,
        }
    }

    /// Hashes that agree on 60 bits make the trie as deep as it goes; hashes
    /// that are the same make a collision. Puts, replacements, deletes and
    /// the order must be those of a vector either way.
    #[test]
    fn deep_paths_and_whole_hash_collisions() {
        for stride in [0, 1 << 60, 1 << 59, 1 << 5, 3] {
            let mut map = Map::new();
            let mut model: Vec<i64> = vec![];
            for n in 0..40i64 {
                map = map.put_hashed(forced(n % 7, stride), Value::int(n), Value::int(n));
                model.push(n);
            }
            // keys are distinct Ints; the stride 0 sends all of them to one hash
            assert_eq!(map.len(), 40);
            assert_eq!(order(&map), model);
            for n in (0..40i64).step_by(3) {
                let got = map.get_hashed(forced(n % 7, stride), &Value::int(n));
                assert_eq!(got.and_then(Value::as_int), Some(n), "{stride} {n}");
                map = map.delete_hashed(forced(n % 7, stride), &Value::int(n));
                model.retain(|k| *k != n);
                assert!(
                    map.get_hashed(forced(n % 7, stride), &Value::int(n))
                        .is_none()
                );
            }
            assert_eq!(order(&map), model);
            let again = map.put_hashed(forced(0, stride), Value::int(0), Value::int(-1));
            model.push(0);
            assert_eq!(order(&again).last(), Some(&0));
            for n in model.clone() {
                map = map.delete_hashed(forced(n % 7, stride), &Value::int(n));
            }
            assert!(map.is_empty() && map.root.is_none());
        }
    }

    #[test]
    fn the_deepest_trie_is_thirteen_branches_and_a_delete_folds_it() {
        let a = forced(1, 0);
        let b = 1u64 << 63;
        let map = Map::new()
            .put_hashed(a, Value::int(1), Value::int(1))
            .put_hashed(b, Value::int(2), Value::int(2));
        let root = map.root.as_deref().unwrap();
        let deepest = root.slots.iter().map(depth).max().unwrap();
        assert_eq!(deepest, 12);
        let near = Map::new()
            .put_hashed(5, Value::int(1), Value::int(1))
            .put_hashed(5 | (1 << 60), Value::int(2), Value::int(2));
        assert_eq!(
            near.root.as_deref().unwrap().slots.iter().map(depth).max(),
            Some(12)
        );
        let folded = near.delete_hashed(5, &Value::int(1));
        assert!(matches!(
            folded.root.as_deref().unwrap().slots.as_slice(),
            [Slot::Leaf(_)]
        ));
        assert_eq!(order(&folded), vec![2]);
    }

    /// An Int key and a String key that share a whole hash are two entries.
    #[test]
    fn an_int_and_a_string_with_the_same_hash_are_two_keys() {
        let (one, text) = (Value::int(1), Value::string("1"));
        let map = Map::new()
            .put_hashed(7, one.clone(), Value::int(10))
            .put_hashed(7, text.clone(), Value::int(20));
        assert_eq!(map.len(), 2);
        assert_eq!(map.get_hashed(7, &one).and_then(Value::as_int), Some(10));
        assert_eq!(map.get_hashed(7, &text).and_then(Value::as_int), Some(20));
        let kinds: Vec<bool> = map
            .entries()
            .unwrap()
            .iter()
            .map(|e| e.key().as_int().is_some())
            .collect();
        assert_eq!(kinds, vec![true, false]);
        let rest = map.delete_hashed(7, &one);
        assert_eq!(rest.len(), 1);
        assert!(rest.get_hashed(7, &one).is_none());
        assert_eq!(rest.get_hashed(7, &text).and_then(Value::as_int), Some(20));
    }
}
