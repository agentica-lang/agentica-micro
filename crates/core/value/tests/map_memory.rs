#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_wrap
)]
//! The memory of a `Map` of 10,000 entries: the entries of the map in order
//! take one pointer each and are reserved before they are taken (a heap that
//! cannot hold them is an `Err`, not an abort), and a put or a delete copies
//! a path and nothing that grows with the map except a collision leaf.
//! A failed `Map::try_build` releases the partial trie.

use micro_testkit::Counting;
use micro_value::{BuildError, Map, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

const N: usize = 10_000;

/// What `f` adds at its peak.
fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
    Counting::peak_of(f)
}

#[test]
fn the_entries_are_asked_for_and_an_update_copies_a_path() {
    a_map_builder_releases_its_partial_trie_on_failure();
    let mut map = Map::new();
    for n in 0..N as i64 {
        map = map.try_put(Value::int(n), Value::int(n)).unwrap();
    }
    let asked = N * std::mem::size_of::<usize>();

    let (extra, entries) = peak_of(|| map.entries().unwrap());
    assert_eq!(entries.len(), N);
    assert!(extra >= asked && extra <= asked + 64, "{extra} of {asked}");
    drop(entries);

    assert!(Counting::with_limit(asked / 2, || map.entries()).is_err());

    let key = Value::int(N as i64 / 2);
    let (put, replaced) = peak_of(|| map.try_put(key.clone(), Value::nil()).unwrap());
    let (new, added) = peak_of(|| map.try_put(Value::int(-1), Value::nil()).unwrap());
    let (del, deleted) = peak_of(|| map.try_delete(&key).unwrap());
    for (what, extra) in [("put", put), ("add", new), ("delete", del)] {
        assert!(extra < 8 * 1024, "{what}: {extra} bytes");
    }
    assert_eq!(
        (replaced.len(), added.len(), deleted.len()),
        (N, N + 1, N - 1)
    );
    assert_eq!(map.len(), N);
}

fn a_map_builder_releases_its_partial_trie_on_failure() {
    let pairs = || (0..10_000i32).map(|n| (Value::int(n.into()), Value::int(n.into())));
    let before = Counting::live();
    let refused = Counting::with_limit(300_000, || Map::try_build(pairs()));
    assert_eq!(refused.err(), Some(BuildError::Heap));
    assert_eq!(Counting::live(), before);
    let built = Map::try_build(pairs()).unwrap();
    assert_eq!(built.len(), 10_000);
    let bad = [(Value::float(1.0), Value::nil())].into_iter();
    assert_eq!(Map::try_build(bad).err(), Some(BuildError::BadKey));
}

fn put_bytes(n: usize) -> usize {
    let mut kept = Vec::with_capacity(n);
    let before = Counting::live();
    let mut map = Map::new();
    for i in 0..n {
        map = map
            .try_put(Value::int(i as i64), Value::int(i as i64))
            .unwrap();
        kept.push(map.clone());
    }
    let used = Counting::live() - before;
    drop(kept);
    drop(map);
    used
}

#[test]
fn doubled_map_puts_stay_under_two_and_a_half_times() {
    let one = put_bytes(N);
    let two = put_bytes(2 * N);
    assert!(
        two * 10 < one * 25,
        "2n puts ({two}) >= 2.5 * n puts ({one})"
    );
}
