//! A static region under TLSF, wrapped to count the live bytes, so the VM
//! can ask how many are free.
use core::alloc::{GlobalAlloc, Layout};
use core::cell::Cell;
use core::mem::MaybeUninit;
use core::ptr;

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
static LIVE: Mutex<Cell<usize>> = Mutex::new(Cell::new(0));

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Hands the region to the allocator. Call once, before any allocation.
pub fn init() {
    // SAFETY: called once at start, before any allocation; the region is a
    // static of `HEAP_BYTES` bytes that nothing else touches.
    unsafe { INNER.init(&raw mut REGION.0 as usize, HEAP_BYTES) }
}

pub fn available() -> usize {
    critical_section::with(|cs| HEAP_BYTES.saturating_sub(LIVE.borrow(cs).get()))
}

fn reserve(bytes: usize) -> bool {
    critical_section::with(|cs| {
        let live = LIVE.borrow(cs);
        match live.get().checked_add(bytes) {
            Some(next) if next <= HEAP_BYTES => {
                live.set(next);
                true
            }
            _ => false,
        }
    })
}

fn release(bytes: usize) {
    critical_section::with(|cs| {
        let live = LIVE.borrow(cs);
        live.set(live.get().saturating_sub(bytes));
    });
}

struct Counting;

// SAFETY: every call goes to `TlsfHeap`; the wrapper only counts bytes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return ptr::null_mut();
        }
        // SAFETY: the caller's layout is valid and `INNER` is initialized.
        let block = unsafe { INNER.alloc(layout) };
        if block.is_null() {
            release(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller gives a live block of `INNER` and its layout.
        unsafe { INNER.dealloc(block, layout) };
        release(layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let growth = new_size.saturating_sub(layout.size());
        if growth > 0 && !reserve(growth) {
            return ptr::null_mut();
        }
        // SAFETY: the caller gives a live block, its layout and a valid size.
        let moved = unsafe { INNER.realloc(block, layout, new_size) };
        let freed = if moved.is_null() {
            growth
        } else {
            layout.size().saturating_sub(new_size)
        };
        if freed > 0 {
            release(freed);
        }
        moved
    }
}
