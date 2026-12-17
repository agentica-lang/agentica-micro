use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::num::NonZeroUsize;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const NO_LIMIT: usize = usize::MAX;

/// The live bytes of targets with a process budget.
static LIVE: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// One value, as each use of a thread local is a call on Android.
    static BUDGET: Budget = const {
        Budget {
            limit: Cell::new(NO_LIMIT),
            room: Cell::new(NO_LIMIT),
        }
    };
}

/// What a run with a limit may allocate, on its thread.
struct Budget {
    /// The most that `LIVE` may be.
    limit: Cell<usize>,
    /// What this thread may still allocate. Only `available` looks at the other
    /// threads, at a point where the VM can end the run: some allocations abort
    /// when refused, and come right after a probe that found room.
    room: Cell<usize>,
}

/// Runs `f` with no limit. A process budget sees its changes at the next
/// `available`; a native VM leaves these allocations outside its budget.
pub fn host_io<T>(f: impl FnOnce() -> T) -> T {
    let _limit = BUDGET.with(|budget| RunLimit {
        limit: budget.limit.get(),
        room: budget.room.replace(NO_LIMIT),
    });
    f()
}

/// Puts back the limit that was there before.
pub struct RunLimit {
    limit: usize,
    room: usize,
}

impl RunLimit {
    pub fn thread(limit: Option<NonZeroUsize>) -> Self {
        BUDGET.with(|budget| Self {
            limit: budget.limit.replace(0),
            room: budget
                .room
                .replace(limit.map_or(NO_LIMIT, NonZeroUsize::get)),
        })
    }

    pub fn new(limit: Option<NonZeroUsize>) -> Self {
        let room = limit.map_or(NO_LIMIT, NonZeroUsize::get);
        BUDGET.with(|budget| Self {
            limit: budget
                .limit
                .replace(LIVE.load(Relaxed).saturating_add(room)),
            room: budget.room.replace(room),
        })
    }
}

impl Drop for RunLimit {
    fn drop(&mut self) {
        BUDGET.with(|budget| {
            budget.limit.set(self.limit);
            budget.room.set(self.room);
        });
    }
}

#[inline]
pub fn available() -> usize {
    BUDGET.with(|budget| {
        if budget.room.get() == NO_LIMIT || budget.limit.get() == 0 {
            return budget.room.get();
        }
        let room = budget.limit.get().saturating_sub(LIVE.load(Relaxed));
        budget.room.set(room);
        room
    })
}

#[inline]
fn reserve_room(bytes: usize) -> Option<usize> {
    BUDGET
        .try_with(|budget| {
            let room = budget.room.get();
            if room == NO_LIMIT {
                return Some(0);
            }
            let left = room.checked_sub(bytes)?;
            budget.room.set(left);
            Some(bytes)
        })
        .unwrap_or(Some(0))
}

#[inline]
fn reserve(bytes: usize) -> bool {
    if reserve_room(bytes).is_none() {
        return false;
    }
    LIVE.fetch_add(bytes, Relaxed);
    true
}

#[inline]
fn release(bytes: usize) {
    LIVE.fetch_sub(bytes, Relaxed);
    release_room(bytes);
}

#[inline]
fn release_room(bytes: usize) {
    let _ = BUDGET.try_with(|budget| {
        let room = budget.room.get();
        if room != NO_LIMIT {
            budget.room.set(room.saturating_add(bytes));
        }
    });
}

/// Counting wrapper over the system allocator.
pub struct Counting;

// SAFETY: successful operations preserve System's pointer and layout contracts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: the caller supplies a valid allocation layout.
        let allocated = unsafe { System.alloc(layout) };
        if allocated.is_null() {
            release(layout.size());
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
            release(layout.size());
        }
        allocated
    }

    unsafe fn dealloc(&self, allocated: *mut u8, layout: Layout) {
        // SAFETY: the caller supplies a live System allocation and its layout.
        unsafe { System.dealloc(allocated, layout) };
        release(layout.size());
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
            release(released);
        }
        resized
    }
}

/// Native allocator. A prefix stores the charge, so freeing data from a
/// pipe, the event queue or a socket cannot give a VM more room.
pub struct ThreadCounting;

// SAFETY: the prefix is aligned and is part of every layout passed to System.
unsafe impl GlobalAlloc for ThreadCounting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Ok((block, offset)) = Layout::new::<usize>().extend(layout) else {
            return ptr::null_mut();
        };
        let Some(charged) = reserve_room(layout.size()) else {
            return ptr::null_mut();
        };
        // SAFETY: the layout has space for both the prefix and payload.
        unsafe {
            let base = System.alloc(block);
            if base.is_null() {
                release_room(charged);
                return base;
            }
            base.cast::<usize>().write(charged);
            base.add(offset)
        }
    }

    unsafe fn dealloc(&self, allocated: *mut u8, layout: Layout) {
        let (block, offset) = Layout::new::<usize>().extend(layout).expect("live layout");
        // SAFETY: the live allocation uses this block layout.
        unsafe {
            let base = allocated.sub(offset);
            let charged = base.cast::<usize>().read();
            System.dealloc(base, block);
            if charged != 0 {
                release_room(charged);
            }
        }
    }

    unsafe fn realloc(&self, allocated: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let (block, offset) = Layout::new::<usize>().extend(layout).expect("live layout");
        let Ok(new) = Layout::from_size_align(size, layout.align()) else {
            return ptr::null_mut();
        };
        let Ok((next, _)) = Layout::new::<usize>().extend(new) else {
            return ptr::null_mut();
        };
        let Some(added) = reserve_room(size.saturating_sub(layout.size())) else {
            return ptr::null_mut();
        };
        // SAFETY: the prefix offset and alignment are the same in both layouts.
        unsafe {
            let base = allocated.sub(offset);
            let resized = System.realloc(base, block, next.size());
            if resized.is_null() {
                release_room(added);
                return resized;
            }
            let charged = resized.cast::<usize>().read();
            let freed = layout.size().saturating_sub(size).min(charged);
            resized.cast::<usize>().write(charged - freed + added);
            if freed != 0 {
                release_room(freed);
            }
            resized.add(offset)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ALLOCATOR: Counting = Counting;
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

    #[test]
    fn bytes_of_other_threads_are_refused_only_after_the_memory_check() {
        let _test = ALLOCATOR_TEST.lock().unwrap();
        let layout = Layout::from_size_align(64, 8).unwrap();
        // SAFETY: the layout has a nonzero size and valid alignment.
        let allocate = move || unsafe { ALLOCATOR.alloc(layout) };
        // SAFETY: each block came from `allocate`.
        let free = move |block| unsafe { ALLOCATOR.dealloc(block, layout) };
        let _limit = RunLimit::new(NonZeroUsize::new(128));

        // The value module probes for room, frees the probe, then allocates.
        free(allocate());
        let others = std::thread::spawn(move || [(); 2].map(|()| allocate() as usize));
        let others = others.join().unwrap();
        let mine = allocate();
        assert!(!mine.is_null());

        assert_eq!(available(), 0);
        assert!(allocate().is_null());
        for block in others {
            free(block as *mut u8);
        }
        free(mine);
        assert_eq!(available(), 128);

        let kept = host_io(allocate);
        assert_eq!(available(), 64);
        host_io(|| free(kept));
        assert_eq!(available(), 128);
    }

    #[test]
    fn thread_counting_tracks_alignment_resize_host_io_and_cross_thread_free() {
        static THREAD_ALLOCATOR: ThreadCounting = ThreadCounting;
        let _test = ALLOCATOR_TEST.lock().unwrap();
        let _limit = RunLimit::new(NonZeroUsize::new(64));
        let room = || BUDGET.with(|b| b.room.get());
        assert_eq!(room(), 64);

        let aligned = Layout::from_size_align(24, 32).unwrap();
        // SAFETY: aligned has nonzero size and power-of-two alignment.
        let ptr = unsafe { THREAD_ALLOCATOR.alloc_zeroed(aligned) };
        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % 32, 0);
        // SAFETY: ptr is live for 24 zeroed bytes.
        assert!(
            unsafe { std::slice::from_raw_parts(ptr, 24) }
                .iter()
                .all(|&b| b == 0)
        );
        assert_eq!(room(), 40);

        // SAFETY: ptr is live with layout aligned, and 48 is valid.
        let grown = unsafe { THREAD_ALLOCATOR.realloc(ptr, aligned, 48) };
        assert!(!grown.is_null());
        assert_eq!(room(), 16);

        let big = Layout::from_size_align(48, 32).unwrap();
        // SAFETY: grown is live with layout big, and 80 exceeds the 64-byte limit.
        assert!(unsafe { THREAD_ALLOCATOR.realloc(grown, big, 80) }.is_null());
        assert_eq!(room(), 16);

        // SAFETY: refusal kept grown live with layout big, and 16 is valid.
        let shrunk = unsafe { THREAD_ALLOCATOR.realloc(grown, big, 16) };
        assert!(!shrunk.is_null());
        assert_eq!(room(), 48);

        let small = Layout::from_size_align(16, 32).unwrap();
        let host_block = host_io(|| {
            // SAFETY: small has nonzero size and valid alignment.
            unsafe { THREAD_ALLOCATOR.alloc(small) }
        });
        assert!(!host_block.is_null());
        assert_eq!(room(), 48);
        // SAFETY: host_block is live with layout small.
        unsafe { THREAD_ALLOCATOR.dealloc(host_block, small) };
        assert_eq!(room(), 48);

        let addr = shrunk as usize;
        std::thread::spawn(move || {
            // SAFETY: addr came from THREAD_ALLOCATOR with layout small.
            unsafe { THREAD_ALLOCATOR.dealloc(addr as *mut u8, small) };
        })
        .join()
        .unwrap();
        assert_eq!(room(), 48);
    }
}
