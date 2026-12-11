#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! Maps and sets as values: the text, `Value.equal` (order does not matter),
//! and values a hundred thousand levels deep, which print, compare and drop
//! on a small stack.

use std::rc::Rc;
use std::thread;

use micro_value::{List, Map, StructType, Value, key_hash};

fn map(pairs: &[(Value, Value)]) -> Value {
    Value::try_map(pairs.iter().fold(Map::new(), |m, (k, v)| {
        m.try_put(k.clone(), v.clone()).unwrap()
    }))
    .unwrap()
}

fn set(items: &[Value]) -> Value {
    Value::try_set(items.iter().fold(Map::new(), |m, k| {
        m.try_put(k.clone(), Value::nil()).unwrap()
    }))
    .unwrap()
}

fn list(items: &[Value]) -> Value {
    Value::try_list(List::try_build(items.len(), items.iter().cloned()).unwrap()).unwrap()
}

fn text(v: &Value) -> String {
    let mut out = String::new();
    v.write_debug(&mut out).unwrap();
    out
}

fn i(n: i64) -> Value {
    Value::int(n)
}

fn s(t: &str) -> Value {
    Value::try_string(t).unwrap()
}

#[test]
fn maps_and_sets_print_in_the_order_of_insertion() {
    let inner = map(&[(s("k"), list(&[i(1), map(&[])]))]);
    let rows = [
        (map(&[]), "{}"),
        (set(&[]), "Set[]"),
        (
            map(&[(i(2), s("b")), (i(1), s("a\"b"))]),
            "{2: \"b\", 1: \"a\\\"b\"}",
        ),
        (
            map(&[(s("x"), i(1)), (s("y"), inner.clone()), (s("x"), i(3))]),
            "{\"x\": 3, \"y\": {\"k\": [1, {}]}}",
        ),
        (
            set(&[i(3), i(1), i(3), s("a"), i(2)]),
            "Set[3, 1, \"a\", 2]",
        ),
        (
            list(&[map(&[(i(1), set(&[i(2)]))]), set(&[])]),
            "[{1: Set[2]}, Set[]]",
        ),
        (
            map(&[(i(1), Value::float(1.5)), (i(2), Value::nil())]),
            "{1: 1.5, 2: nil}",
        ),
    ];
    for (v, expected) in rows {
        assert_eq!(text(&v), expected);
    }
    let with_void = map(&[(i(1), Value::void())]);
    assert!(with_void.write_debug(&mut String::new()).is_err());
}

#[test]
fn string_and_bytes_keys_have_distinct_domains_and_entries() {
    let string = s("a");
    let bytes = Value::try_bytes(b"a").unwrap();
    let fresh_bytes = Value::try_bytes(b"a").unwrap();
    assert_ne!(key_hash(&string).unwrap(), key_hash(&bytes).unwrap());

    let mixed = map(&[
        (string.clone(), i(1)),
        (bytes, i(2)),
        (fresh_bytes.clone(), i(3)),
    ]);
    assert_eq!(text(&mixed), r#"{"a": 1, <Bytes 1 61>: 3}"#);
    let entries = mixed.as_map().unwrap();
    assert_eq!(
        entries.get(&string).unwrap().and_then(Value::as_int),
        Some(1)
    );
    assert_eq!(
        entries.get(&fresh_bytes).unwrap().and_then(Value::as_int),
        Some(3)
    );
    let deleted = Value::try_map(entries.try_delete(&fresh_bytes).unwrap()).unwrap();
    assert_eq!(text(&deleted), r#"{"a": 1}"#);
}

#[test]
fn equality_ignores_the_order_and_looks_at_the_values() {
    let a = map(&[(i(1), s("x")), (s("k"), list(&[i(1)]))]);
    let rows = [
        (
            a.clone(),
            map(&[(s("k"), list(&[i(1)])), (i(1), s("x"))]),
            true,
        ),
        (
            a.clone(),
            map(&[(i(1), s("x")), (s("k"), list(&[i(2)]))]),
            false,
        ),
        (a.clone(), map(&[(i(1), s("x"))]), false),
        (
            a.clone(),
            map(&[(i(1), s("x")), (s("j"), list(&[i(1)]))]),
            false,
        ),
        (map(&[]), map(&[]), true),
        (map(&[]), set(&[]), false),
        (set(&[i(1), s("a")]), set(&[s("a"), i(1)]), true),
        (set(&[i(1), s("a")]), set(&[s("a"), i(2)]), false),
        (set(&[i(1)]), set(&[i(1), i(2)]), false),
        (
            list(std::slice::from_ref(&a)),
            list(&[map(&[(s("k"), list(&[i(1)])), (i(1), s("x"))])]),
            true,
        ),
        (map(&[(i(1), i(1))]), list(&[i(1)]), false),
    ];
    for (x, y, expected) in rows {
        assert_eq!(
            x.deep_equal(&y),
            Some(expected),
            "{} {}",
            text(&x),
            text(&y)
        );
        assert_eq!(y.deep_equal(&x), Some(expected));
    }
    let nan = map(&[(i(1), Value::float(f64::NAN))]);
    assert_eq!(nan.deep_equal(&nan), Some(false));
}

fn deep(depth: usize, wrap: fn(Value) -> Value) -> Value {
    (0..depth).fold(Value::int(0), |inner, _| wrap(inner))
}

fn nested(inner: Value) -> Value {
    map(&[(s("k"), inner)])
}

#[test]
fn a_hundred_thousand_levels_print_compare_and_drop_on_a_small_stack() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let (a, b) = (deep(100_000, nested), deep(100_000, nested));
            assert_eq!(a.deep_equal(&b), Some(true));
            assert_eq!(a.deep_equal(&deep(99_999, nested)), Some(false));
            let t = text(&a);
            assert!(t.starts_with("{\"k\": {\"k\": "), "{}", &t[..40]);
            assert!(t.contains("0}}}}") && t.ends_with("}}}}"));
            assert_eq!(t.len(), 100_000 * 7 + 1);
            let sets = deep(50_000, |v| {
                map(&[(s("s"), set(&[i(1)])), (s("v"), list(&[v]))])
            });
            drop(sets);
            drop(a);
            drop(b);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_million_deep_map_drops_compares_and_prints_on_a_small_stack() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            const DEPTH: usize = 1_000_000;
            let (a, b) = (deep(DEPTH, nested), deep(DEPTH, nested));
            assert_eq!(a.deep_equal(&b), Some(true));
            assert_eq!(a.deep_equal(&deep(DEPTH - 1, nested)), Some(false));
            let t = text(&a);
            assert!(t.starts_with("{\"k\": {\"k\": "));
            assert!(t.ends_with("}}}}"));
            assert_eq!(t.len(), DEPTH * 7 + 1);
            drop(a);
            drop(b);
        })
        .unwrap()
        .join()
        .unwrap();
}

/// A map held by a map held by a list: nothing is leaked or freed twice.
#[test]
fn a_drop_frees_what_a_map_held() {
    let probe = StructType::new(0, "Probe", core::iter::empty());
    let leaf = Value::try_struct(&probe, core::iter::empty()).unwrap();
    let chain = deep_with(leaf, 100_000);
    assert_eq!(Rc::strong_count(&probe), 2);
    drop(chain);
    assert_eq!(Rc::strong_count(&probe), 1);

    let probe = StructType::new(0, "Probe", core::iter::empty());
    let inner = Value::try_struct(&probe, core::iter::empty()).unwrap();
    let twice = (0..100_000).fold(inner, |v, _| map(&[(i(1), v.clone()), (i(2), v)]));
    drop(twice);
    assert_eq!(Rc::strong_count(&probe), 1);
}

fn deep_with(leaf: Value, depth: usize) -> Value {
    (0..depth).fold(leaf, |v, n| match n % 3 {
        0 => nested(v),
        1 => list(&[v]),
        _ => map(&[(s("set"), set(&[i(0)])), (s("v"), v)]),
    })
}

fn shared(depth: usize, leaf: f64) -> Value {
    (0..depth).fold(Value::float(leaf), |inner, _| {
        map(&[(i(1), inner.clone()), (i(2), inner)])
    })
}

#[test]
fn a_chain_of_maps_that_shares_each_level_is_walked_once_per_level() {
    let (a, b) = (shared(64, 1.0), shared(64, 1.0));
    assert_eq!(a.deep_equal(&b), Some(true));
    assert_eq!(a.deep_equal(&shared(64, 2.0)), Some(false));
    let nan = shared(64, f64::NAN);
    assert_eq!(nan.deep_equal(&nan), Some(false));
}

/// The map form of `[s, t, s]`: the pair of the second `s` is not the pair of
/// the first one, so it is walked, and it differs only deep inside.
#[test]
fn a_shared_pair_that_differs_deep_inside_is_not_skipped() {
    let deep = |n: i64| list(&[list(&[list(&[i(n)])])]);
    let (s, t, other) = (deep(1), deep(5), deep(2));
    let left = map(&[(i(1), s.clone()), (i(2), t.clone()), (i(3), s.clone())]);
    let same = map(&[(i(1), s.clone()), (i(2), t.clone()), (i(3), s.clone())]);
    let differs = map(&[(i(1), s.clone()), (i(2), t.clone()), (i(3), other.clone())]);
    let first_differs = map(&[(i(1), other.clone()), (i(2), t.clone()), (i(3), s.clone())]);
    assert_eq!(left.deep_equal(&same), Some(true));
    assert_eq!(left.deep_equal(&differs), Some(false));
    assert_eq!(differs.deep_equal(&left), Some(false));
    assert_eq!(left.deep_equal(&first_differs), Some(false));
}
