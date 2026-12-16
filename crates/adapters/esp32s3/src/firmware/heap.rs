//! A static region under TLSF, wrapped to count the live bytes, so the VM
//! can ask how many are free.
use core::alloc::{GlobalAlloc, Layout};
use core::cell::Cell;
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use critical_section::Mutex;
use embedded_alloc::TlsfHeap;

const fn parse(value: Option<&str>, default: usize) -> usize {
    let Some(text) = value else {
        return default;
    };
    let bytes = text.as_bytes();
    let mut out = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let digit = bytes[i];
        if !digit.is_ascii_digit() {
            return default;
        }
        out = out
            .saturating_mul(10)
            .saturating_add((digit - b'0') as usize);
        i += 1;
    }
    if out == 0 { default } else { out }
}

/// The heap region in bytes; `MICRO_ESP32S3_HEAP_BYTES` at build time.
/// 272 KiB by default: the panel canvas, the DMA staging buffer
/// and the GIF player's buffers together pass 256 KiB.
pub const HEAP_BYTES: usize = parse(option_env!("MICRO_ESP32S3_HEAP_BYTES"), 272 * 1024);

#[repr(align(16))]
struct Region([MaybeUninit<u8>; HEAP_BYTES]);

static mut REGION: Region = Region([MaybeUninit::uninit(); HEAP_BYTES]);
static INNER: TlsfHeap = TlsfHeap::empty();
static LIVE_INTERNAL: Mutex<Cell<usize>> = Mutex::new(Cell::new(0));
static LIVE_PSRAM: Mutex<Cell<usize>> = Mutex::new(Cell::new(0));

/// Allocations at least this large go to PSRAM when it is present:
/// the panel canvas and the GIF buffers would otherwise leave the
/// VM too little internal heap to run the hub.
const LARGE: usize = 32 * 1024;
static PSRAM_INNER: TlsfHeap = TlsfHeap::empty();
static PSRAM_START: AtomicUsize = AtomicUsize::new(0);
static PSRAM_END: AtomicUsize = AtomicUsize::new(0);
static PSRAM_READY: AtomicBool = AtomicBool::new(false);
static INITTED: AtomicBool = AtomicBool::new(false);
static PSRAM_CAPACITY: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Hands the region to the allocator. Call once, before any allocation.
pub fn init() {
    // The panic handler reopens the console, which calls this
    // again; reinitializing TLSF over live blocks would corrupt
    // them, so a second call is a no-op.
    if INITTED.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: called once at start, before any allocation; the region is a
    // static of `HEAP_BYTES` bytes that nothing else touches.
    unsafe { INNER.init(&raw mut REGION.0 as usize, HEAP_BYTES) }
}

/// Hands the PSRAM range to the allocator for large allocations.
/// Call once after the PSRAM driver has mapped the device; a
/// zero range (no PSRAM found) leaves large allocations internal.
pub fn init_psram((start, size): (*mut u8, usize)) {
    if INITTED.swap(true, Ordering::AcqRel) && PSRAM_READY.load(Ordering::Acquire) {
        return;
    }
    let start = start as usize;
    let Some(aligned) = start.checked_add(15).map(|end| end & !15) else {
        return;
    };
    let Some(size) = size.checked_sub(aligned - start) else {
        return;
    };
    if size < LARGE {
        return;
    }
    // SAFETY: `start..start+size` is the fresh PSRAM range returned by
    // the driver, called once before it is used for allocations.
    unsafe { PSRAM_INNER.init(aligned, size) };
    PSRAM_START.store(aligned, Ordering::Relaxed);
    PSRAM_CAPACITY.store(size, Ordering::Relaxed);
    PSRAM_END.store(aligned + size, Ordering::Relaxed);
    PSRAM_READY.store(true, Ordering::Release);
}

fn in_psram(block: *mut u8) -> bool {
    PSRAM_READY.load(Ordering::Acquire)
        && (block as usize) >= PSRAM_START.load(Ordering::Relaxed)
        && (block as usize) < PSRAM_END.load(Ordering::Relaxed)
}

/// Bytes the VM may still allocate: the internal heap's free
/// space. Large allocations route to PSRAM separately; counting
/// PSRAM here would overstate what most allocations can use and
/// disarm the VM's heap limit for the internal heap.
pub fn available() -> usize {
    critical_section::with(|cs| HEAP_BYTES.saturating_sub(LIVE_INTERNAL.borrow(cs).get()))
}

fn reserve(live: &Mutex<Cell<usize>>, capacity: usize, bytes: usize) -> bool {
    critical_section::with(|cs| {
        let live = live.borrow(cs);
        match live.get().checked_add(bytes) {
            Some(next) if next <= capacity => {
                live.set(next);
                true
            }
            _ => false,
        }
    })
}

fn reserve_internal(bytes: usize) -> bool {
    reserve(&LIVE_INTERNAL, HEAP_BYTES, bytes)
}

fn reserve_psram(bytes: usize) -> bool {
    reserve(&LIVE_PSRAM, PSRAM_CAPACITY.load(Ordering::Relaxed), bytes)
}

fn release(live: &Mutex<Cell<usize>>, bytes: usize) {
    critical_section::with(|cs| {
        let held = live.borrow(cs);
        held.set(held.get().saturating_sub(bytes));
    });
}

fn release_internal(bytes: usize) {
    release(&LIVE_INTERNAL, bytes);
}

fn release_psram(bytes: usize) {
    release(&LIVE_PSRAM, bytes);
}

struct Counting;

// SAFETY: every call goes to a `TlsfHeap` chosen by the block's address
// range; the wrapper counts each heap's live bytes separately.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() >= LARGE
            && PSRAM_READY.load(Ordering::Acquire)
            && reserve_psram(layout.size())
        {
            // SAFETY: the caller gives a valid layout and the PSRAM
            // heap was initialized before this flag was set.
            let block = unsafe { PSRAM_INNER.alloc(layout) };
            if block.is_null() {
                release_psram(layout.size());
            } else {
                return block;
            }
        }
        if !reserve_internal(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: the caller's layout is valid and `INNER` is initialized.
        let block = unsafe { INNER.alloc(layout) };
        if block.is_null() {
            release_internal(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if in_psram(block) {
            // SAFETY: the caller gives a live block of `PSRAM_INNER`
            // (its address is inside the range handed to it).
            unsafe { PSRAM_INNER.dealloc(block, layout) };
            release_psram(layout.size());
            return;
        }
        // SAFETY: the caller gives a live internal block and its layout.
        unsafe { INNER.dealloc(block, layout) };
        release_internal(layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let moved = if in_psram(block) {
            let growth = new_size.saturating_sub(layout.size());
            if growth > 0 && !reserve_psram(growth) {
                ptr::null_mut()
            } else {
                // SAFETY: the caller gives a live block, its layout and a
                // valid new size, in the heap the address belongs to.
                let moved = unsafe { PSRAM_INNER.realloc(block, layout, new_size) };
                let freed = if moved.is_null() {
                    growth
                } else {
                    layout.size().saturating_sub(new_size)
                };
                if freed > 0 {
                    release_psram(freed);
                }
                moved
            }
        } else {
            let growth = new_size.saturating_sub(layout.size());
            if growth > 0 && !reserve_internal(growth) {
                ptr::null_mut()
            } else {
                // SAFETY: as above, for the internal heap.
                let moved = unsafe { INNER.realloc(block, layout, new_size) };
                let freed = if moved.is_null() {
                    growth
                } else {
                    layout.size().saturating_sub(new_size)
                };
                if freed > 0 {
                    release_internal(freed);
                }
                moved
            }
        };
        if !moved.is_null() {
            return moved;
        }
        // The block's heap could not grow it (a large internal block
        // may fit in PSRAM): allocate afresh, copy, and free the old.
        let Ok(new_layout) = Layout::from_size_align(new_size, layout.align()) else {
            return ptr::null_mut();
        };
        // SAFETY: `new_layout` has the caller's alignment and the
        // requested new size, so it is a valid allocation layout.
        let fresh = unsafe { self.alloc(new_layout) };
        if fresh.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: both blocks are live for the smaller size and do
        // not overlap, coming from separate allocations.
        unsafe { ptr::copy_nonoverlapping(block, fresh, layout.size().min(new_size)) };
        // SAFETY: `block` is the caller's live block with its layout.
        unsafe { self.dealloc(block, layout) };
        fresh
    }
}
