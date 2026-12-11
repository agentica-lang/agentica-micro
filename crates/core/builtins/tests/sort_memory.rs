#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! The memory of `List.sort_by` over 100,000 items: the keys are reserved at
//! the start, the sort asks for its vectors (the order, its copy, the words of
//! the keys) all at once at the end, and a heap that cannot hold them is
//! `RUNTIME-HEAP-LIMIT`, not an abort. One test in this file, so nothing else
//! allocates while it runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_builtins::{Env, Next, Outcome, Stdin, link};
use micro_ports::{Clock, Console, StdinRead, WriteError};
use micro_value::{List, Value};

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

const N: usize = 100_000;

fn scramble(i: i64) -> i64 {
    i * 7919 % 100_003
}

fn start(limit: Option<usize>) -> Outcome {
    let items: List = (0..N as i64).map(Value::int).collect();
    let function = Value::try_function(0, std::iter::empty()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
    };
    if let Some(room) = limit {
        LIMIT.store(LIVE.load(Ordering::SeqCst) + room, Ordering::SeqCst);
    }
    let outcome = link("List.sort_by", 2).unwrap().call(
        &[Value::list(items), function],
        &mut NoHost,
        &mut env,
    );
    LIMIT.store(usize::MAX, Ordering::SeqCst);
    outcome
}

/// Answers every key but the last, then asks for the end of the run with
/// `room` bytes of heap more than there is, and says what it took.
fn run(room: usize, key: impl Fn(i64) -> i64) -> (Result<Next, Outcome>, usize) {
    let Outcome::Start(mut machine) = start(None) else {
        panic!("no machine");
    };
    let mut last = None;
    for i in 0..N as i64 {
        assert!(matches!(machine.resume(last.take()), Ok(Next::Call { .. })));
        last = Some(Value::int(key(i)));
    }
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    LIMIT.store(before + room, Ordering::SeqCst);
    let end = machine.resume(last.take());
    LIMIT.store(usize::MAX, Ordering::SeqCst);
    (end, PEAK.load(Ordering::SeqCst) - before)
}

#[test]
fn the_sort_reserves_its_vectors_and_a_full_heap_is_an_error() {
    let keys = N * std::mem::size_of::<Value>();
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let Outcome::Start(machine) = start(None) else {
        panic!("no machine");
    };
    let extra = PEAK.load(Ordering::SeqCst) - before;
    assert!(
        extra >= keys + keys / 2,
        "the keys are reserved at the start: {extra}"
    );
    drop(machine);
    assert!(
        matches!(start(Some(keys / 2)), Outcome::FailAt(code, 0) if code.as_str() == "RUNTIME-HEAP-LIMIT")
    );

    let (end, took) = run(usize::MAX / 2, scramble);
    let Ok(Next::Done(sorted)) = end else {
        panic!("not done");
    };
    let sorted = sorted.as_list().unwrap();
    let first: Vec<i64> = (0..4)
        .map(|i| sorted.get(i).unwrap().as_int().unwrap())
        .collect();
    assert_eq!(first, [0, 47318, 94636, 41951]);
    // the order, its copy and the words of the keys (8 bytes each) first, then the order and the list built
    assert!(took <= N * 40, "{took} bytes");

    for room in [0, took / 8, took / 4, took / 2] {
        match run(room, scramble).0 {
            Err(Outcome::FailAt(code, 0)) => assert_eq!(code.as_str(), "RUNTIME-HEAP-LIMIT"),
            other => panic!("{room}: {other:?}"),
        }
    }

    // a list in order is not sorted: it takes the words of the keys only
    let (end, took) = run(usize::MAX / 2, |i| i);
    assert!(matches!(end, Ok(Next::Done(_))));
    assert!(took <= N * 8 + 64, "{took} bytes");
}
