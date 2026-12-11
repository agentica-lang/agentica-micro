use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[cfg_attr(not(test), global_allocator)]
static ALLOCATOR: Counting = Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static LIMIT: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn host_io<T>(f: impl FnOnce() -> T) -> T {
    let _limit = RunLimit::new(None);
    f()
}

pub(super) struct RunLimit(usize);

impl RunLimit {
    pub(super) fn new(limit: Option<usize>) -> Self {
        Self(LIMIT.replace(limit.unwrap_or(0)))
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

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        let allocated = unsafe { System.alloc(layout) };
        if allocated.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
        }
        allocated
    }

    unsafe fn dealloc(&self, allocated: *mut u8, layout: Layout) {
        unsafe { System.dealloc(allocated, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, allocated: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let growth = size.saturating_sub(layout.size());
        if growth > 0 && !reserve(growth) {
            return ptr::null_mut();
        }
        let resized = unsafe { System.realloc(allocated, layout, size) };
        let released = if resized.is_null() {
            growth
        } else {
            layout.size().saturating_sub(size)
        };
        LIVE.fetch_sub(released, Relaxed);
        resized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_is_charged_and_refused_without_losing_the_existing_allocation() {
        let _limit = RunLimit::new(Some(64));
        let layout = Layout::from_size_align(32, 8).unwrap();
        let allocated = unsafe { ALLOCATOR.alloc(layout) };
        assert!(!allocated.is_null());
        assert_eq!(available(), 32);

        let refused = unsafe { ALLOCATOR.realloc(allocated, layout, 65) };
        assert!(refused.is_null());
        assert_eq!(available(), 32);

        let resized = unsafe { ALLOCATOR.realloc(allocated, layout, 64) };
        assert!(!resized.is_null());
        assert_eq!(available(), 0);
        assert!(unsafe { ALLOCATOR.alloc(layout) }.is_null());

        let full = Layout::from_size_align(64, 8).unwrap();
        let shrunk = unsafe { ALLOCATOR.realloc(resized, full, 32) };
        assert!(!shrunk.is_null());
        assert_eq!(available(), 32);
        unsafe { ALLOCATOR.dealloc(shrunk, layout) };
        assert_eq!(available(), 64);
    }
}
