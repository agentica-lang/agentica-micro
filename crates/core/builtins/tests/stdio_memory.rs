#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
//! Heap-limit boundaries for `IO.puts`, `IO.print`, `IO.warn`, and
//! `IO.inspect`: formatting a large compound value fails with
//! `RUNTIME-HEAP-LIMIT` instead of aborting or returning `RUNTIME-INTERNAL`,
//! frees everything it allocated, writes nothing partial, and leaves the
//! source value unchanged.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, StdinRead, WriteError};
use micro_testkit::Counting;
use micro_value::{List, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

#[derive(Default)]
struct CaptureHost {
    wrote: usize,
}

impl Clock for CaptureHost {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Console for CaptureHost {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.wrote += bytes.len();
        Ok(())
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.wrote += bytes.len();
        Ok(())
    }

    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

fn call(key: &str, args: &[Value], host: &mut CaptureHost) -> Outcome {
    let entry = link(key, args.len() as u32).unwrap();
    entry.call(
        args,
        host,
        &mut Env {
            program_name: "",
            stdin: &mut Stdin::default(),
        },
    )
}

fn is_heap_limit(out: &Outcome) -> bool {
    matches!(out, Outcome::FailAt(code, _) if code.as_str() == "RUNTIME-HEAP-LIMIT")
}

#[test]
fn stdio_builtins_stop_at_the_reservation_boundary() {
    let big = Value::list(List::try_build(5000, std::iter::repeat_n(Value::int(1), 5000)).unwrap());
    let mut original = String::new();
    big.write_debug(&mut original).unwrap();

    for key in ["IO.inspect", "puts", "IO.print", "IO.warn"] {
        let args = std::slice::from_ref(&big);
        let mut host = CaptureHost::default();
        let baseline = Counting::live();
        let (room, result) = Counting::peak_of(|| call(key, args, &mut host));
        assert!(matches!(result, Outcome::Done(_)), "{key}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");

        for short in [2000.min(room - 1), room - 1] {
            let mut host = CaptureHost::default();
            let result = Counting::with_limit(short, || call(key, args, &mut host));
            assert!(is_heap_limit(&result), "{key} at {short}: {result:?}");
            assert_eq!(host.wrote, 0, "{key}");
            assert_eq!(Counting::live(), baseline, "{key}");
            let mut after = String::new();
            big.write_debug(&mut after).unwrap();
            assert_eq!(after, original, "{key}");
        }

        let mut host = CaptureHost::default();
        let result = Counting::with_limit(room, || call(key, args, &mut host));
        assert!(matches!(result, Outcome::Done(_)), "{key} at {room}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
    }

    let mut host = CaptureHost::default();
    let void_puts = call("puts", &[Value::void()], &mut host);
    assert!(
        matches!(void_puts, Outcome::Fail(code) if code.as_str() == "RUNTIME-INTERNAL"),
        "{void_puts:?}"
    );
}
