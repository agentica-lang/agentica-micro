#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! The memory of structs: a struct is asked of the heap first (an `Err`, not an
//! abort, and nothing kept), an update copies the fields of that one struct
//! and nothing below them, and a nullary variant that is cloned allocates
//! nothing. One test in this file, so nothing else allocates while it runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_value::{ObjectError, StructType, Value, VariantType};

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

struct Nothing;

impl std::fmt::Write for Nothing {
    fn write_str(&mut self, _: &str) -> std::fmt::Result {
        Ok(())
    }
}

const FIELDS: usize = 4_000;

fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let out = f();
    (PEAK.load(Ordering::SeqCst) - before, out)
}

#[test]
fn a_struct_is_asked_for_and_an_update_copies_its_fields_once() {
    let names: Vec<String> = (0..FIELDS).map(|k| format!("f{k}")).collect();
    let ty: Rc<StructType> = StructType::new(0, "Wide", names.iter().map(String::as_str));
    let held = Value::list(micro_value::List::from(vec![Value::int(1); 8]));
    let asked = FIELDS * std::mem::size_of::<Value>();

    let (extra, wide) =
        peak_of(|| Value::try_struct(&ty, (0..FIELDS).map(|_| held.clone())).unwrap());
    assert!(extra >= asked && extra <= asked + 128, "{extra} of {asked}");

    let (extra, updated) = peak_of(|| {
        wide.try_with(&ty, [(7, Value::int(0))].into_iter())
            .unwrap()
    });
    assert!(extra >= asked && extra <= asked + 128, "{extra} of {asked}");
    drop(updated);

    LIMIT.store(LIVE.load(Ordering::SeqCst) + asked / 2, Ordering::SeqCst);
    let before = LIVE.load(Ordering::SeqCst);
    let refused = wide.try_with(&ty, [].into_iter()).err();
    let made = Value::try_struct(&ty, (0..FIELDS).map(|_| held.clone())).err();
    LIMIT.store(usize::MAX, Ordering::SeqCst);
    assert_eq!(refused, Some(ObjectError::Heap));
    assert_eq!(made, Some(ObjectError::Heap));
    assert_eq!(LIVE.load(Ordering::SeqCst), before);

    // the order of a map that is printed is asked of the heap
    let mut map = micro_value::Map::new();
    for n in 0..1_000 {
        map = map.put(Value::int(n), Value::nil()).unwrap();
    }
    let map = Value::map(map);
    LIMIT.store(LIVE.load(Ordering::SeqCst) + 100, Ordering::SeqCst);
    let refused = map.try_debug(&mut Nothing);
    LIMIT.store(usize::MAX, Ordering::SeqCst);
    assert_eq!(refused, Err(micro_value::DebugError::Heap));
    assert_eq!(map.try_debug(&mut Nothing), Ok(()));

    let nullary = VariantType::new(0, Rc::from("Color"), "Red", 0, false);
    let red = Value::try_variant(&nullary, [].into_iter()).unwrap();
    let (extra, ()) = peak_of(|| {
        for _ in 0..1_000 {
            std::hint::black_box(red.clone());
        }
    });
    assert_eq!(extra, 0);
}
