use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::num::NonZeroUsize;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[cfg_attr(not(test), global_allocator)]
static ALLOCATOR: Counting = Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static LIMIT: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn host_io<T>(f: impl FnOnce() -> T) -> T {
    let _limit = RunLimit(LIMIT.replace(0));
    f()
}

pub(super) struct RunLimit(usize);

impl RunLimit {
    pub(super) fn new(limit: Option<NonZeroUsize>) -> Self {
        let ceiling = limit.map_or(0, |bytes| LIVE.load(Relaxed).saturating_add(bytes.get()));
        Self(LIMIT.replace(ceiling))
    }
}

impl Drop for RunLimit {
    fn drop(&mut self) {
        LIMIT.set(self.0);
    }
}

pub(super) fn available() -> usize {
    let limit = LIMIT.get();
    if limit == 0 {
        usize::MAX
    } else {
        limit.saturating_sub(LIVE.load(Relaxed))
    }
}

fn reserve(bytes: usize) -> bool {
    let limit = LIMIT.try_with(Cell::get).unwrap_or(0);
    LIVE.fetch_update(Relaxed, Relaxed, |live| {
        live.checked_add(bytes)
            .filter(|next| limit == 0 || *next <= limit)
    })
    .is_ok()
}

struct Counting;

// SAFETY: successful operations preserve System's pointer and layout contracts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: the caller supplies a valid allocation layout.
        let allocated = unsafe { System.alloc(layout) };
        if allocated.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
        }
        allocated
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: the caller supplies a valid allocation layout.
        let allocated = unsafe { System.alloc_zeroed(layout) };
        if allocated.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
        }
        allocated
    }

    unsafe fn dealloc(&self, allocated: *mut u8, layout: Layout) {
        // SAFETY: the caller supplies a live System allocation and its layout.
        unsafe { System.dealloc(allocated, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, allocated: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let growth = size.saturating_sub(layout.size());
        if growth > 0 && !reserve(growth) {
            return ptr::null_mut();
        }
        // SAFETY: the caller supplies a live System allocation and valid sizes.
        let resized = unsafe { System.realloc(allocated, layout, size) };
        let released = if resized.is_null() {
            growth
        } else {
            layout.size().saturating_sub(size)
        };
        if released > 0 {
            LIVE.fetch_sub(released, Relaxed);
        }
        resized
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ALLOCATOR_TEST: Mutex<()> = Mutex::new(());

    #[test]
    fn growth_is_charged_and_refused_without_losing_the_existing_allocation() {
        let _test = ALLOCATOR_TEST.lock().unwrap();
        let layout = Layout::from_size_align(32, 8).unwrap();
        // SAFETY: the layout has a nonzero size and valid alignment.
        let allocated = unsafe { ALLOCATOR.alloc_zeroed(layout) };
        assert!(!allocated.is_null());
        let _limit = RunLimit::new(NonZeroUsize::new(32));
        assert_eq!(available(), 32);

        // SAFETY: allocated is live, and the new size is valid.
        let refused = unsafe { ALLOCATOR.realloc(allocated, layout, 65) };
        assert!(refused.is_null());
        assert_eq!(available(), 32);

        // SAFETY: refusal left allocated live, and the new size is valid.
        let resized = unsafe { ALLOCATOR.realloc(allocated, layout, 64) };
        assert!(!resized.is_null());
        assert_eq!(available(), 0);
        // SAFETY: the layout has a nonzero size and valid alignment.
        assert!(unsafe { ALLOCATOR.alloc(layout) }.is_null());

        let full = Layout::from_size_align(64, 8).unwrap();
        // SAFETY: resized is live with layout full, and the new size is valid.
        let shrunk = unsafe { ALLOCATOR.realloc(resized, full, 32) };
        assert!(!shrunk.is_null());
        assert_eq!(available(), 32);
        // SAFETY: shrunk is live and has the original layout again.
        unsafe { ALLOCATOR.dealloc(shrunk, layout) };
        assert_eq!(available(), 64);
    }
}
