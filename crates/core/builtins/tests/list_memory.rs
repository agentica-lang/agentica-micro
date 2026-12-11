#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
//! `List.repeat`, `reverse`, `drop`, `concat` and `Range.to_a` of a million
//! items: the peak of memory they add is what the result holds (the items,
//! once) and a few per cent for its nodes, which the result keeps, and under a
//! limit smaller than that they fail with `RUNTIME-HEAP-LIMIT` instead of
//! aborting. A range of all Int, asked for its size, a member or its items,
//! allocates nothing. The keys and values of a map of 200,000 entries and the
//! elements of a set of as many are asked for the same way: a pointer per
//! entry for their order, then the list. One test in this file, so nothing else allocates while
//! it runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, StdinRead, WriteError};
use micro_value::{List, Map, Value};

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

struct NoHost;

impl Clock for NoHost {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Console for NoHost {
    fn write_stdout(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn write_stderr(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

const N: usize = 1 << 20;

fn call(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, args.len() as u32).unwrap();
    entry.call(
        args,
        &mut NoHost,
        &mut Env {
            program_name: "",
            stdin: &mut Stdin::default(),
        },
    )
}

/// What the call adds at its peak, and its result.
fn peak_of(key: &str, args: &[Value]) -> (usize, Outcome) {
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let out = call(key, args);
    (PEAK.load(Ordering::SeqCst) - before, out)
}

fn is_heap_limit(out: &Outcome) -> bool {
    matches!(out, Outcome::FailAt(code, _) if code.as_str() == "RUNTIME-HEAP-LIMIT")
}

#[test]
fn a_big_list_is_built_once_and_a_limit_is_an_error() {
    a_huge_range_allocates_nothing();
    the_keys_of_a_big_map_are_asked_for();
    let big = Value::list(List::try_build(N, (0..N as i64).map(Value::int)).unwrap());
    let one = Value::int(7);
    let rows: [(&str, Vec<Value>, usize); 5] = [
        ("List.repeat", vec![one, Value::int(N as i64)], N),
        ("List.reverse", vec![big.clone()], N),
        ("List.drop", vec![big.clone(), Value::int(1)], N - 1),
        ("List.concat", vec![big.clone(), big.clone()], N),
        ("Range.to_a", vec![Value::range(0, N as i64 - 1, false)], N),
    ];
    for (key, args, items) in &rows {
        let asked = items * std::mem::size_of::<Value>();
        let before = LIVE.load(Ordering::SeqCst);
        let (extra, out) = peak_of(key, args);
        let kept = LIVE.load(Ordering::SeqCst) - before;
        assert!(matches!(out, Outcome::Done(_)), "{key}");
        assert!(kept >= asked, "{key} keeps {kept} of {asked}");
        assert!(kept <= asked + asked / 10, "{key} keeps {kept} of {asked}");
        assert!(extra <= asked + asked / 10, "{key}: {extra} of {asked}");
        drop(out);
        LIMIT.store(
            LIVE.load(Ordering::SeqCst) + asked + asked / 10,
            Ordering::SeqCst,
        );
        assert!(
            matches!(call(key, args), Outcome::Done(_)),
            "{key} fits its size"
        );
        LIMIT.store(LIVE.load(Ordering::SeqCst) + asked / 2, Ordering::SeqCst);
        assert!(is_heap_limit(&call(key, args)), "{key} over the limit");
        LIMIT.store(usize::MAX, Ordering::SeqCst);
    }
}

/// A range of the whole of Int is two ends: asking its size, a member or its
/// items allocates nothing, and the items are refused before any is made.
fn a_huge_range_allocates_nothing() {
    let huge = Value::range(i64::MIN, i64::MAX - 1, false);
    for (key, args) in [
        ("Range.size", vec![huge.clone()]),
        ("Range.include?", vec![huge.clone(), Value::int(0)]),
        ("Range.to_a", vec![huge.clone()]),
    ] {
        let (extra, _) = peak_of(key, &args);
        assert_eq!(extra, 0, "{key}");
    }
}

const ENTRIES: usize = 200_000;

fn the_keys_of_a_big_map_are_asked_for() {
    let mut map = Map::new();
    let mut set = Map::new();
    for n in 0..ENTRIES as i64 {
        map = map.put(Value::int(n), Value::int(n)).unwrap();
        set = set.put(Value::int(n), Value::nil()).unwrap();
    }
    let (map, set) = (Value::map(map), Value::set(set));
    let order = ENTRIES * std::mem::size_of::<usize>();
    let items = ENTRIES * std::mem::size_of::<Value>();
    for (key, arg) in [("Map.keys", &map), ("Map.values", &map), ("Set.to_a", &set)] {
        let args = std::slice::from_ref(arg);
        let before = LIVE.load(Ordering::SeqCst);
        let (extra, out) = peak_of(key, args);
        let kept = LIVE.load(Ordering::SeqCst) - before;
        assert!(matches!(out, Outcome::Done(_)), "{key}");
        assert!(
            kept >= items && kept <= items + items / 10,
            "{key} keeps {kept}"
        );
        let peak = items + order;
        assert!(extra >= peak && extra <= peak + peak / 10, "{key}: {extra}");
        drop(out);
        for room in [order / 2, order + items / 2] {
            LIMIT.store(LIVE.load(Ordering::SeqCst) + room, Ordering::SeqCst);
            assert!(
                is_heap_limit(&call(key, args)),
                "{key} with room for {room}"
            );
        }
        LIMIT.store(usize::MAX, Ordering::SeqCst);
    }
    let half = ENTRIES as i64 / 2;
    let mut shifted = Map::new();
    for n in half..half + ENTRIES as i64 {
        shifted = shifted.put(Value::int(n), Value::nil()).unwrap();
    }
    let pair = [set.clone(), Value::set(shifted)];
    let one = [
        set.clone(),
        Value::set(Map::new().put(Value::int(-1), Value::nil()).unwrap()),
    ];
    let (extra, out) = peak_of("Set.union", &one);
    assert!(extra < 64 * 1024, "a one-element union allocates {extra}");
    let Outcome::Done(joined) = out else {
        panic!("union of a big set and one element");
    };
    assert_eq!(joined.as_set().map(Map::len), Some(ENTRIES + 1));
    drop(joined);
    let items = [Value::list(List::from_iter(
        (0..ENTRIES as i64).map(Value::int),
    ))];
    let rows: [(&str, &[Value]); 5] = [
        ("Set.union", &pair),
        ("Set.intersection", &pair),
        ("Set.difference", &pair),
        ("Set.new", &items),
        ("Set.union", &[pair[1].clone(), pair[0].clone()]),
    ];
    for (key, args) in rows {
        for room in [order / 2, 2 * order] {
            LIMIT.store(LIVE.load(Ordering::SeqCst) + room, Ordering::SeqCst);
            let refused = is_heap_limit(&call(key, args));
            LIMIT.store(usize::MAX, Ordering::SeqCst);
            assert!(refused, "{key} with room for {room}");
        }
    }
}
