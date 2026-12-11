#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! The memory of `List.map` and `List.filter` over 100,000 items: the vector
//! of the results is reserved for the whole list at the start, before the
//! first call, and a heap that cannot hold it is `RUNTIME-HEAP-LIMIT` at the
//! call, not an abort. (At the end the list is built from that vector, so the
//! peak is about twice the result.) One test in this file, so
//! nothing else allocates while it runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_builtins::{Env, Outcome, Stdin, link};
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

fn start(key: &str, args: &[Value]) -> Outcome {
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
    };
    link(key, 2).unwrap().call(args, &mut NoHost, &mut env)
}

#[test]
fn the_output_is_reserved_once_and_a_full_heap_is_an_error() {
    let items: List = (0..N as i64).map(Value::int).collect();
    let list = Value::list(items);
    let function = Value::try_function(0, std::iter::empty()).unwrap();
    let asked = N * std::mem::size_of::<Value>();
    for key in ["List.map", "List.filter"] {
        let before = LIVE.load(Ordering::SeqCst);
        PEAK.store(before, Ordering::SeqCst);
        let Outcome::Start(machine) = start(key, &[list.clone(), function.clone()]) else {
            panic!("{key}");
        };
        let extra = PEAK.load(Ordering::SeqCst) - before;
        assert!(
            extra >= asked && extra <= asked + 64,
            "{key}: {extra} of {asked}"
        );
        drop(machine);

        LIMIT.store(LIVE.load(Ordering::SeqCst) + asked / 2, Ordering::SeqCst);
        let refused = start(key, &[list.clone(), function.clone()]);
        LIMIT.store(usize::MAX, Ordering::SeqCst);
        match refused {
            Outcome::FailAt(code, 0) => assert_eq!(code.as_str(), "RUNTIME-HEAP-LIMIT"),
            other => panic!("{key}: {other:?}"),
        }
    }
}
