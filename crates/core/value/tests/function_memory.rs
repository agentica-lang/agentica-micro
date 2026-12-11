#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! The memory of a function value of 100,000 captures: the captures are
//! reserved once and exactly, before they are taken, and a heap that cannot
//! hold them is an `Err`, not an abort. One test in this file, so nothing else
//! allocates while it runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_value::Value;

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

const N: usize = 100_000;

#[test]
fn the_captures_are_reserved_once_and_a_full_heap_is_an_error() {
    let captures = vec![Value::int(7); N];
    let asked = N * std::mem::size_of::<Value>();

    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let f = Value::try_function(3, captures.iter().cloned()).unwrap();
    let extra = PEAK.load(Ordering::SeqCst) - before;
    assert!(extra >= asked && extra <= asked + 64, "{extra} of {asked}");
    let (function, held) = f.as_function().unwrap();
    assert_eq!((function, held.len()), (3, N));
    drop(f);

    LIMIT.store(LIVE.load(Ordering::SeqCst) + asked / 2, Ordering::SeqCst);
    assert!(Value::try_function(3, captures.iter().cloned()).is_err());
    LIMIT.store(usize::MAX, Ordering::SeqCst);
}
