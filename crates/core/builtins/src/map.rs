//! `Map.*` and `Set.*` of the profile except `Map.get.optional`, which answers
//! an Optional (`vm/builtins.c`). A Set is a map whose values are nil. The
//! keys come in the order of first insertion; a list made of them is asked of
//! the heap first (`Map::entries`, `List::try_build`).

use alloc::collections::TryReserveError;

use micro_value::{BuildError, List, Map, Value};

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coll {
    Put,
    HasKey,
    Size,
    Keys,
    Values,
    Get,
    GetOptional,
    Delete,
    SetNew,
    SetAdd,
    SetDelete,
    SetInclude,
    SetSize,
    SetEmpty,
    SetToA,
    Union,
    Intersection,
    Difference,
    Subset,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Coll> {
    Some(match (key, arity) {
        ("Map.put", 3) => Coll::Put,
        ("Map.has_key?", 2) => Coll::HasKey,
        ("Map.size", 1) => Coll::Size,
        ("Map.keys", 1) => Coll::Keys,
        ("Map.values", 1) => Coll::Values,
        ("Map.get", 3) => Coll::Get,
        ("Map.get.optional", 2) => Coll::GetOptional,
        ("Map.delete", 2) => Coll::Delete,
        ("Set.new", 1) => Coll::SetNew,
        ("Set.add", 2) => Coll::SetAdd,
        ("Set.delete", 2) => Coll::SetDelete,
        ("Set.include?", 2) => Coll::SetInclude,
        ("Set.size", 1) => Coll::SetSize,
        ("Set.empty?", 1) => Coll::SetEmpty,
        ("Set.to_a", 1) => Coll::SetToA,
        ("Set.union", 2) => Coll::Union,
        ("Set.intersection", 2) => Coll::Intersection,
        ("Set.difference", 2) => Coll::Difference,
        ("Set.subset?", 2) => Coll::Subset,
        _ => return None,
    })
}

fn done(v: Value) -> Outcome {
    Outcome::Done(v)
}

fn size(map: &Map) -> Outcome {
    done(Value::int(i64::try_from(map.len()).unwrap_or(i64::MAX)))
}

fn checked(
    result: Result<Map, BuildError>,
    wrap: fn(Map) -> Result<Value, TryReserveError>,
) -> Outcome {
    match result {
        Ok(map) => wrap(map).map_or(HEAP, done),
        Err(BuildError::Heap) => HEAP,
        Err(BuildError::BadKey) => WRONG,
    }
}

fn has(map: &Map, key: &Value) -> Outcome {
    map.get(key)
        .map_or(WRONG, |found| done(Value::bool(found.is_some())))
}

/// The keys or the values of `map` as a list, in order.
fn listed(map: &Map, values: bool) -> Outcome {
    let Ok(entries) = map.entries() else {
        return HEAP;
    };
    let items = entries
        .iter()
        .map(|e| if values { e.value() } else { e.key() }.clone());
    List::try_build(entries.len(), items)
        .and_then(Value::try_list)
        .map_or(HEAP, done)
}

fn built(n: usize, keys: impl Iterator<Item = Value>) -> Outcome {
    match Map::try_build(n, keys.map(|key| (key, Value::nil()))) {
        Ok(map) => Value::try_set(map).map_or(HEAP, done),
        Err(BuildError::Heap) => HEAP,
        Err(BuildError::BadKey) => WRONG,
    }
}

/// The elements of `a` that are (`keep_present`) or are not in `b`, in the
/// order of `a`; `a` itself when they are all.
fn filtered(first: &Value, a: &Map, b: &Map, keep_present: bool) -> Outcome {
    let Ok(entries) = a.entries() else {
        return HEAP;
    };
    let kept = |e: &&&micro_value::Entry| {
        b.get(e.key()).is_ok_and(|found| found.is_some()) == keep_present
    };
    let count = entries.iter().filter(kept).count();
    if count == entries.len() {
        return done(first.clone());
    }
    built(count, entries.iter().filter(kept).map(|e| e.key().clone()))
}

fn union(first: &Value, second: &Value, a: &Map, b: &Map) -> Outcome {
    if b.is_empty() {
        return done(first.clone());
    }
    if a.is_empty() {
        return done(second.clone());
    }
    let Ok(keys) = b.entries() else {
        return HEAP;
    };
    let pairs = keys.iter().map(|e| (e.key().clone(), Value::nil()));
    match a.try_extend(keys.len(), pairs) {
        Ok(map) if map.len() == a.len() => done(first.clone()),
        Ok(map) => Value::try_set(map).map_or(HEAP, done),
        Err(BuildError::Heap) => HEAP,
        Err(BuildError::BadKey) => WRONG,
    }
}

pub(crate) fn call(entry: Coll, args: &[Value]) -> Outcome {
    let first = args.first();
    let (second, third) = (args.get(1), args.get(2));
    let map = first.and_then(Value::as_map);
    let set = first.and_then(Value::as_set);
    let other_set = second.and_then(Value::as_set);
    match (entry, first, second, third) {
        (Coll::Put, Some(_), Some(k), Some(v)) => map.map_or(WRONG, |m| {
            checked(m.try_put(k.clone(), v.clone()), Value::try_map)
        }),
        (Coll::HasKey, _, Some(k), _) => map.map_or(WRONG, |m| has(m, k)),
        (Coll::Size, ..) => map.map_or(WRONG, size),
        (Coll::Keys, ..) => map.map_or(WRONG, |m| listed(m, false)),
        (Coll::Values, ..) => map.map_or(WRONG, |m| listed(m, true)),
        (Coll::Get, _, Some(k), Some(default)) => map.map_or(WRONG, |m| {
            m.get(k)
                .map_or(WRONG, |found| done(found.unwrap_or(default).clone()))
        }),
        (Coll::GetOptional, _, Some(k), _) => map.map_or(WRONG, |m| {
            m.get(k)
                .map_or(WRONG, |found| Outcome::Optional(found.cloned()))
        }),
        (Coll::Delete, _, Some(k), _) => {
            map.map_or(WRONG, |m| checked(m.try_delete(k), Value::try_map))
        }
        (Coll::SetNew, ..) => first
            .and_then(Value::as_list)
            .map_or(WRONG, |items| built(items.len(), items.iter().cloned())),
        (Coll::SetAdd, _, Some(k), _) => set.map_or(WRONG, |s| {
            checked(s.try_add(k.clone(), Value::nil()), Value::try_set)
        }),
        (Coll::SetDelete, _, Some(k), _) => {
            set.map_or(WRONG, |s| checked(s.try_delete(k), Value::try_set))
        }
        (Coll::SetInclude, _, Some(k), _) => set.map_or(WRONG, |s| has(s, k)),
        (Coll::SetSize, ..) => set.map_or(WRONG, size),
        (Coll::SetEmpty, ..) => set.map_or(WRONG, |s| done(Value::bool(s.is_empty()))),
        (Coll::SetToA, ..) => set.map_or(WRONG, |s| listed(s, false)),
        (Coll::Union, Some(f), Some(s), _) => match (set, other_set) {
            (Some(a), Some(b)) => union(f, s, a, b),
            _ => WRONG,
        },
        (Coll::Intersection | Coll::Difference, Some(f), ..) => match (set, other_set) {
            (Some(a), Some(b)) => filtered(f, a, b, entry == Coll::Intersection),
            _ => WRONG,
        },
        (Coll::Subset, ..) => match (set, other_set) {
            (Some(a), Some(b)) => done(Value::bool(
                a.len() <= b.len() && a.walk().all(|e| b.get(e.key()).is_ok_and(|v| v.is_some())),
            )),
            _ => WRONG,
        },
        _ => WRONG,
    }
}
