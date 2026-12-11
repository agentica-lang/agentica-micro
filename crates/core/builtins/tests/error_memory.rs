#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
//! `error` of a message of 8 MiB makes the program's `Error` without copying
//! the message (the record holds the same text), and `Result.message` hands it
//! back the same way; a heap that cannot hold the record's own few fields is a
//! `RUNTIME-HEAP-LIMIT`, not an abort. The limit holds for the thread of the
//! test only.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_builtins::{ErrorKit, Outcome, Res};
use micro_value::{StructType, Value, VariantType};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);

thread_local! {
    static ARMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// SAFETY: every call goes to `System` with the same arguments; the counters
// only observe the sizes, and a request over the limit is refused with a null
// pointer, which is what `alloc` may return.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
        if ARMED.get() && live > LIMIT.load(Ordering::SeqCst) {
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

fn kit() -> ErrorKit {
    let none_type = VariantType::new(0, "Optional".into(), "none", 0, true);
    let none = Value::try_variant(&none_type, std::iter::empty()).unwrap();
    ErrorKit::try_new(StructType::new_error(0), none).unwrap()
}

fn same_text(a: &Value, b: &Value) -> bool {
    std::ptr::eq(a.as_str().unwrap(), b.as_str().unwrap())
}

fn is_heap_limit(out: &Outcome) -> bool {
    matches!(out, Outcome::FailAt(code, _) if code.as_str() == "RUNTIME-HEAP-LIMIT")
}

#[test]
fn an_error_shares_its_message_and_a_full_heap_is_an_error() {
    let kit = kit();
    let message = Value::try_string(&"m".repeat(8 << 20)).unwrap();
    let args = [message.clone()];

    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let Outcome::Done(made) = Res::Error.call(&args, Some(&kit), "file.agc:1:1") else {
        panic!("error of a text");
    };
    let extra = PEAK.load(Ordering::SeqCst) - before;
    assert!(extra < 4096, "the record added {extra} bytes");
    let held = made.as_result().unwrap().1.error_message().unwrap();
    assert!(same_text(held, &message));

    let Outcome::Done(text) = Res::Message.call(std::slice::from_ref(&made), Some(&kit), "") else {
        panic!("message of an error");
    };
    assert!(same_text(&text, &message));

    LIMIT.store(0, Ordering::SeqCst);
    ARMED.set(true);
    let refused = Res::Error.call(&args, Some(&kit), "file.agc:1:1");
    ARMED.set(false);
    assert!(is_heap_limit(&refused));
}
