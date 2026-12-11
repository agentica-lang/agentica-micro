#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_wrap
)]
//! The memory of a `Map` of 200,000 entries: the entries of the map in order
//! take one pointer each and are reserved before they are taken (a heap that
//! cannot hold them is an `Err`, not an abort), and a put or a delete copies
//! a path and nothing that grows with the map. One test in this file, so
//! nothing else allocates while it runs. The map of a `MAP` instruction is
//! asked of the heap first, once: under a small limit `Map::try_build` is an
//! `Err` and what it took is given back.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_value::{BuildError, Map, Value};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);

// SAFETY: every call goes to `System` with the same arguments; the counters
// only observe the sizes, and a request over the limit is refused with a null
// pointer, which is what `alloc` may return.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
        if live > LIMIT.load(Ordering::SeqCst) {
            LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
            return std::ptr::null_mut();
        }
        PEAK.fetch_max(live, Ordering::SeqCst);
        // SAFETY: the caller's contract for `alloc` is ours.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        // SAFETY: the caller's contract for `dealloc` is ours.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

const N: usize = 200_000;

/// What `f` adds at its peak.
fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let out = f();
    (PEAK.load(Ordering::SeqCst) - before, out)
}

#[test]
fn the_entries_are_asked_for_and_an_update_copies_a_path() {
    a_map_built_from_pairs_is_asked_for_first();
    let mut map = Map::new();
    for n in 0..N as i64 {
        map = map.put(Value::int(n), Value::int(n)).unwrap();
    }
    let asked = N * std::mem::size_of::<usize>();

    let (extra, entries) = peak_of(|| map.entries().unwrap());
    assert_eq!(entries.len(), N);
    assert!(extra >= asked && extra <= asked + 64, "{extra} of {asked}");
    drop(entries);

    LIMIT.store(LIVE.load(Ordering::SeqCst) + asked / 2, Ordering::SeqCst);
    assert!(map.entries().is_err());
    LIMIT.store(usize::MAX, Ordering::SeqCst);

    let key = Value::int(N as i64 / 2);
    let (put, replaced) = peak_of(|| map.put(key.clone(), Value::nil()).unwrap());
    let (new, added) = peak_of(|| map.put(Value::int(-1), Value::nil()).unwrap());
    let (del, deleted) = peak_of(|| map.delete(&key).unwrap());
    for (what, extra) in [("put", put), ("add", new), ("delete", del)] {
        assert!(extra < 8 * 1024, "{what}: {extra} bytes");
    }
    assert_eq!(
        (replaced.len(), added.len(), deleted.len()),
        (N, N + 1, N - 1)
    );
    assert_eq!(map.len(), N);
}

fn a_map_built_from_pairs_is_asked_for_first() {
    let pairs = || (0..30_000i32).map(|n| (Value::int(n.into()), Value::int(n.into())));
    let before = LIVE.load(Ordering::SeqCst);
    LIMIT.store(before + 1_000_000, Ordering::SeqCst);
    let refused = Map::try_build(30_000, pairs());
    LIMIT.store(usize::MAX, Ordering::SeqCst);
    assert_eq!(refused.err(), Some(BuildError::Heap));
    assert_eq!(LIVE.load(Ordering::SeqCst), before);
    let built = Map::try_build(30_000, pairs()).unwrap();
    assert_eq!(built.len(), 30_000);
    let bad = [(Value::float(1.0), Value::nil())].into_iter();
    assert_eq!(Map::try_build(1, bad).err(), Some(BuildError::BadKey));
}
