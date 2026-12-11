use core::alloc::{GlobalAlloc, Layout};
use core::cell::Cell;
use core::mem::MaybeUninit;
use core::ptr;

use cortex_m::interrupt::{self, Mutex};
use embedded_alloc::TlsfHeap;

const fn parse_usize(value: Option<&str>, default: usize) -> usize {
    let Some(s) = value else {
        return default;
    };
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return default;
    }
    let mut out = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b < b'0' || b > b'9' {
            return default;
        }
        out = out.saturating_mul(10).saturating_add((b - b'0') as usize);
        i += 1;
    }
    if out == 0 { default } else { out }
}

/// Size of the static heap region in bytes (overridable at compile time via
/// `MICRO_QEMU_HEAP_BYTES` for region-boundary testing).
pub const HEAP_BYTES: usize = parse_usize(option_env!("MICRO_QEMU_HEAP_BYTES"), 512 * 1024);

#[repr(align(16))]
struct HeapMem([MaybeUninit<u8>; HEAP_BYTES]);

static mut HEAP_MEM: HeapMem = HeapMem([MaybeUninit::uninit(); HEAP_BYTES]);
static INNER: TlsfHeap = TlsfHeap::empty();

#[derive(Clone, Copy)]
struct Counter {
    live: usize,
    limit: Option<usize>,
}

fn ceiling(c: Counter) -> usize {
    c.limit.map_or(HEAP_BYTES, |limit| limit.min(HEAP_BYTES))
}

static COUNTER: Mutex<Cell<Counter>> = Mutex::new(Cell::new(Counter {
    live: 0,
    limit: None,
}));

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Initializes the static heap region. Must be called once before any allocation.
pub fn init() {
    // SAFETY: called once at startup before any heap allocation occurs, and
    // `HEAP_MEM.0` is a 16-byte-aligned static region of `HEAP_BYTES` bytes.
    unsafe {
        INNER.init(&raw mut HEAP_MEM.0 as usize, HEAP_BYTES);
    }
}

/// Returns the bytes remaining in the active heap budget, clamped to `HEAP_BYTES`.
pub fn available() -> usize {
    interrupt::free(|cs| {
        let c = COUNTER.borrow(cs).get();
        ceiling(c).saturating_sub(c.live)
    })
}

/// Returns the currently live allocated bytes tracked by the wrapper.
pub fn live_bytes() -> usize {
    interrupt::free(|cs| COUNTER.borrow(cs).get().live)
}

/// Temporarily bypasses the per-run cap for host I/O buffers while still
/// counting their allocations toward `live_bytes()` and `HEAP_BYTES`.
pub fn host_io<T>(f: impl FnOnce() -> T) -> T {
    let _guard = RunLimit::new(None);
    f()
}

/// Temporarily caps `live_bytes()` to `live + bytes` for a single VM run.
pub struct RunLimit(Option<usize>);

impl RunLimit {
    pub fn new(limit: Option<usize>) -> Self {
        interrupt::free(|cs| {
            let cell = COUNTER.borrow(cs);
            let mut c = cell.get();
            let prev = c.limit;
            c.limit = limit.map(|bytes| c.live.saturating_add(bytes));
            cell.set(c);
            Self(prev)
        })
    }
}

impl Drop for RunLimit {
    fn drop(&mut self) {
        interrupt::free(|cs| {
            let cell = COUNTER.borrow(cs);
            let mut c = cell.get();
            c.limit = self.0;
            cell.set(c);
        });
    }
}

fn reserve(bytes: usize) -> bool {
    interrupt::free(|cs| {
        let cell = COUNTER.borrow(cs);
        let mut c = cell.get();
        let Some(next) = c.live.checked_add(bytes) else {
            return false;
        };
        if next > ceiling(c) {
            return false;
        }
        c.live = next;
        cell.set(c);
        true
    })
}

fn release(bytes: usize) {
    interrupt::free(|cs| {
        let cell = COUNTER.borrow(cs);
        let mut c = cell.get();
        c.live = c.live.saturating_sub(bytes);
        cell.set(c);
    });
}

struct Counting;

// SAFETY: delegates to `TlsfHeap` while maintaining exact live-byte accounting.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: caller supplies a valid layout and `INNER` is initialized.
        let ptr = unsafe { INNER.alloc(layout) };
        if ptr.is_null() {
            release(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: caller supplies a valid layout and `INNER` is initialized.
        let ptr = unsafe { INNER.alloc_zeroed(layout) };
        if ptr.is_null() {
            release(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: caller supplies a live pointer and layout from `INNER`.
        unsafe { INNER.dealloc(ptr, layout) };
        release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let growth = new_size.saturating_sub(layout.size());
        if growth > 0 && !reserve(growth) {
            return ptr::null_mut();
        }
        // embedded_alloc::TlsfHeap inherits GlobalAlloc::realloc (alloc-copy-dealloc).
        // SAFETY: caller supplies a live pointer, layout, and valid new_size.
        let resized = unsafe { INNER.realloc(ptr, layout, new_size) };
        let freed = if resized.is_null() {
            growth
        } else {
            layout.size().saturating_sub(new_size)
        };
        if freed > 0 {
            release(freed);
        }
        resized
    }
}
