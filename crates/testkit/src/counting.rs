//! A per-thread counting allocator for memory tests.
//!
//! Each thread tracks its own live bytes, peak and limit in thread-local
//! storage so rows running on other threads cannot change a count or hit a
//! limit.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ATTEMPTS: Cell<usize> = const { Cell::new(0) };
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
    static REQUIRED: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    static LIMIT: Cell<usize> = const { Cell::new(usize::MAX) };
    static FAIL_NEXT: Cell<bool> = const { Cell::new(false) };
}

/// Global allocator wrapper that counts allocations per thread.
///
/// `live`, `peak_of` and `with_limit` see only the calling thread's
/// allocations (a value freed on another thread is charged there), so a test
/// must allocate and free on one thread.
pub struct Counting;

struct ResetLimit(usize);

impl Drop for ResetLimit {
    fn drop(&mut self) {
        Counting::set_limit(self.0);
    }
}

impl Counting {
    pub fn attempts() -> usize {
        ATTEMPTS.with(Cell::get)
    }

    /// Live bytes allocated on the current thread.
    pub fn live() -> usize {
        LIVE.with(Cell::get)
    }

    /// Bytes left before the current thread's limit, or `usize::MAX` when
    /// unlimited.
    pub fn available() -> usize {
        let live = Self::live();
        REQUIRED.with(|required| {
            if let Some((margin, peak)) = required.get() {
                required.set(Some((margin, peak.max(live.saturating_add(margin)))));
            }
        });
        let limit = LIMIT.with(Cell::get);
        if limit == usize::MAX {
            usize::MAX
        } else {
            limit.saturating_sub(live)
        }
    }

    /// Sets the allocation limit for the current thread.
    pub fn set_limit(limit: usize) {
        LIMIT.with(|l| l.set(limit));
    }

    /// Makes the next allocation on the current thread fail, once.
    pub fn fail_next() {
        FAIL_NEXT.with(|fail| fail.set(true));
    }

    /// Resets the allocation limit for the current thread to unlimited.
    pub fn reset_limit() {
        Self::set_limit(usize::MAX);
    }

    /// Runs `f` and returns `(extra_peak_bytes, result)` on the current thread.
    pub fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
        let before = Self::live();
        PEAK.with(|p| p.set(before));
        let out = f();
        let extra = PEAK.with(Cell::get).saturating_sub(before);
        (extra, out)
    }

    pub fn required_room_of<T>(margin: usize, f: impl FnOnce() -> T) -> (usize, T) {
        let baseline = Self::live();
        REQUIRED.set(Some((margin, baseline)));
        let result = Self::with_absolute_limit(usize::MAX - 1, f);
        let room = REQUIRED
            .take()
            .map_or(0, |(_, peak)| peak.saturating_sub(baseline));
        (room, result)
    }

    /// Runs `f` with `room` bytes of heap above the current thread's live
    /// bytes, restoring the previous limit afterward.
    pub fn with_limit<T>(room: usize, f: impl FnOnce() -> T) -> T {
        Self::with_absolute_limit(Self::live().saturating_add(room), f)
    }

    pub(crate) fn without_limit<T>(f: impl FnOnce() -> T) -> T {
        Self::with_absolute_limit(usize::MAX, f)
    }

    fn with_absolute_limit<T>(limit: usize, f: impl FnOnce() -> T) -> T {
        let _reset = ResetLimit(LIMIT.with(|current| current.replace(limit)));
        f()
    }
}

// SAFETY: every call goes to `System` with the same arguments; the counters
// only observe the sizes on the calling thread, and a request over that
// thread's limit is refused with a null pointer, which `alloc` may return.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ATTEMPTS.try_with(|count| count.set(count.get().saturating_add(1)));
        if FAIL_NEXT
            .try_with(|fail| fail.replace(false))
            .unwrap_or(false)
        {
            return std::ptr::null_mut();
        }
        let allowed = LIVE
            .try_with(|live| {
                let next = live.get().saturating_add(layout.size());
                let limit = LIMIT.try_with(Cell::get).unwrap_or(usize::MAX);
                if next > limit {
                    return false;
                }
                live.set(next);
                if limit != usize::MAX {
                    let _ = REQUIRED.try_with(|required| {
                        if let Some((margin, peak)) = required.get() {
                            required.set(Some((margin, peak.max(next))));
                        }
                    });
                }
                let _ = PEAK.try_with(|peak| peak.set(peak.get().max(next)));
                true
            })
            .unwrap_or(true);
        if !allowed {
            return std::ptr::null_mut();
        }
        // SAFETY: the caller's contract for `alloc` is ours.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = LIVE.try_with(|live| {
            live.set(live.get().saturating_sub(layout.size()));
        });
        // SAFETY: the caller's contract for `dealloc` is ours.
        unsafe { System.dealloc(ptr, layout) }
    }
}
