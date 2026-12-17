//! The sort of `List.sort` and `List.sort_by`, as the C VM's `agc_sort_by_keys`:
//! the keys (the items themselves for `List.sort`, or the callback results for
//! `List.sort_by`), then a stable merge sort of the item numbers by key, in
//! rounds, with no recursion. Every vector is reserved before it is filled.

use alloc::vec::Vec;

use micro_value::{List, Value};

use crate::{HEAP, Outcome, WRONG};

enum Texts<'a> {
    Slice(&'a [Value]),
    List(&'a List),
}

impl Texts<'_> {
    fn get(&self, i: usize) -> Option<&str> {
        match self {
            Self::Slice(keys) => keys.get(i).and_then(Value::as_str),
            Self::List(list) => list.get(i).and_then(Value::as_str),
        }
    }
}

/// How the keys compare: the integers and floats as a word that orders as the
/// number does, the texts by their bytes.
struct Keys<'a> {
    words: Vec<u64>,
    texts: Option<Texts<'a>>,
}

fn int_order(n: i64) -> u64 {
    n.cast_unsigned() ^ (1 << 63)
}

/// The order of the floats: `-0` equals `0`, every `NaN` is the last.
fn float_order(x: f64) -> u64 {
    if x.is_nan() {
        return u64::MAX;
    }
    let bits = if x == 0.0 { 0.0f64 } else { x }.to_bits();
    if bits >> 63 == 1 {
        !bits
    } else {
        bits | 1 << 63
    }
}

fn reserved<T>(n: usize) -> Result<Vec<T>, Outcome> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| HEAP)?;
    Ok(v)
}

impl<'a> Keys<'a> {
    /// The keys of one kind, the kind of the first; another kind is a wrong
    /// tag.
    #[allow(
        clippy::disallowed_methods,
        reason = "capacity reserves one word per key"
    )]
    fn build(
        n: usize,
        first: &Value,
        mut keys: impl Iterator<Item = &'a Value>,
        texts: Texts<'a>,
    ) -> Result<Self, Outcome> {
        if first.as_str().is_some() {
            if keys.any(|k| k.as_str().is_none()) {
                return Err(WRONG);
            }
            return Ok(Self {
                words: Vec::new(),
                texts: Some(texts),
            });
        }
        let word: fn(&Value) -> Option<u64> = if first.as_float().is_some() {
            |k| k.as_float().map(float_order)
        } else if first.as_uint64().is_some() {
            |k| k.as_uint64()
        } else {
            |k| k.as_int().map(int_order)
        };
        let mut words = reserved(n)?;
        for key in keys {
            words.push(word(key).ok_or(WRONG)?);
        }
        Ok(Self { words, texts: None })
    }

    fn less(&self, a: usize, b: usize) -> bool {
        match &self.texts {
            Some(texts) => matches!((texts.get(a), texts.get(b)), (Some(x), Some(y)) if x < y),
            None => matches!((self.words.get(a), self.words.get(b)), (Some(x), Some(y)) if x < y),
        }
    }

    /// 1 when no key is below the one before it, -1 when each is, else 0.
    fn direction(&self, n: usize) -> i8 {
        let (mut up, mut down) = (true, true);
        let mut k = 1;
        while k < n && (up || down) {
            let below = self.less(k, k.saturating_sub(1));
            up = up && !below;
            down = down && below;
            k = k.saturating_add(1);
        }
        if up {
            1
        } else if down {
            -1
        } else {
            0
        }
    }

    /// One round: the runs of `width` of `from` merged in pairs into `to`,
    /// which has room for all of them (a push in room does not allocate).
    #[allow(
        clippy::disallowed_methods,
        reason = "the output buffer reserves the whole input before merging"
    )]
    fn merge_round(&self, from: &[usize], to: &mut Vec<usize>, width: usize) {
        to.clear();
        let n = from.len();
        let mut lo = 0;
        while lo < n {
            let mid = lo.saturating_add(width).min(n);
            let hi = mid.saturating_add(width).min(n);
            let mut left = from.get(lo..mid).unwrap_or_default().iter().peekable();
            let mut right = from.get(mid..hi).unwrap_or_default().iter().peekable();
            while let (Some(&&a), Some(&&b)) = (left.peek(), right.peek()) {
                if self.less(b, a) {
                    to.push(b);
                    right.next();
                } else {
                    to.push(a);
                    left.next();
                }
            }
            to.extend(left.chain(right).copied());
            lo = hi;
        }
    }
}

/// The items sorted by themselves (`List.sort`).
pub(crate) fn sort_list(items: &Value) -> Result<Value, Outcome> {
    let list = items.as_list().ok_or(WRONG)?;
    let n = list.len();
    if n < 2 {
        return Ok(items.clone());
    }
    let first = list.get(0).ok_or(WRONG)?;
    let keyed = Keys::build(n, first, list.iter(), Texts::List(list))?;
    finish_sort(items, list, n, keyed)
}

/// The items sorted by `keys`, which came from the block in item order.
pub(crate) fn sort_by_keys(items: &Value, keys: &[Value]) -> Result<Value, Outcome> {
    let list = items.as_list().ok_or(WRONG)?;
    let n = list.len();
    if n < 2 {
        return Ok(items.clone());
    }
    let first = keys.first().ok_or(WRONG)?;
    let keyed = Keys::build(n, first, keys.iter(), Texts::Slice(keys))?;
    finish_sort(items, list, n, keyed)
}

#[allow(
    clippy::disallowed_methods,
    reason = "the order buffer reserves one index per item"
)]
fn finish_sort(items: &Value, list: &List, n: usize, keyed: Keys<'_>) -> Result<Value, Outcome> {
    let direction = keyed.direction(n);
    if direction > 0 {
        return Ok(items.clone());
    }
    let item = |i: usize| list.get(i).cloned().unwrap_or_else(Value::nil);
    if direction < 0 {
        return list
            .try_reverse()
            .and_then(Value::try_list)
            .map_err(|_| HEAP);
    }
    let mut order: Vec<usize> = reserved(n)?;
    order.extend(0..n);
    let mut scratch: Vec<usize> = reserved(n)?;
    let mut width = 1;
    while width < n {
        keyed.merge_round(&order, &mut scratch, width);
        core::mem::swap(&mut order, &mut scratch);
        width = width.saturating_mul(2);
    }
    drop(scratch);
    drop(keyed);
    build(n, order.iter().map(|&i| item(i)))
}

fn build(n: usize, items: impl Iterator<Item = Value>) -> Result<Value, Outcome> {
    List::try_build(n, items)
        .and_then(Value::try_list)
        .map_err(|_| HEAP)
}
