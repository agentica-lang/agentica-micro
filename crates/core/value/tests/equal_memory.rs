#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! `Value::deep_equal` of wide lists whose items are held elsewhere too must
//! not allocate in proportion to the list: its work stack grows with the
//! depth only. One test in this file, so nothing else allocates while it runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_value::Value;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to `System` with the same arguments; the counters
// only observe the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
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

/// `n` one-item lists, each also kept in `keep`, in one list.
fn wide(n: i64, keep: &mut Vec<Value>) -> Value {
    let items: Vec<Value> = (0..n)
        .map(|i| Value::list([Value::int(i)].into_iter().collect()))
        .collect();
    keep.extend(items.iter().cloned());
    Value::list(items.into_iter().collect())
}

#[test]
fn equal_of_wide_shared_lists_allocates_only_for_its_depth() {
    let mut keep = Vec::new();
    let (a, b) = (wide(200_000, &mut keep), wide(200_000, &mut keep));
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    assert_eq!(a.deep_equal(&b), Some(true));
    let extra = PEAK.load(Ordering::SeqCst) - before;
    // The frames take 1,152 bytes (a frame of maps is the larger, 270); a
    // table of the pairs would take about 40 each, 8 MB for these lists.
    assert!(extra < 2048, "{extra} bytes");
    assert_eq!(keep.len(), 400_000);
}
