#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
//! Heap-limit boundaries for `IO.puts`, `IO.print`, `IO.warn`, and
//! `IO.inspect`: formatting a large compound value, a `Map` (hitting
//! `DebugError::Heap` in `entries()`), or a large `String` fails with
//! `RUNTIME-HEAP-LIMIT` instead of aborting or returning `RUNTIME-INTERNAL`,
//! frees everything it allocated, writes nothing partial, leaves the source
//! value unchanged, and writes the exact expected bytes without a limit.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_testkit::Counting;
use micro_value::{List, Map, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

#[derive(Default)]
struct CaptureHost {
    wrote: usize,
    capture: Option<Vec<u8>>,
}

impl CaptureHost {
    fn capturing() -> Self {
        Self {
            wrote: 0,
            capture: Some(Vec::new()),
        }
    }
}

impl Clock for CaptureHost {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Memory for CaptureHost {
    fn available(&self) -> usize {
        usize::MAX
    }
}

impl Console for CaptureHost {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.wrote += bytes.len();
        if let Some(buf) = &mut self.capture {
            buf.extend_from_slice(bytes);
        }
        Ok(())
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.wrote += bytes.len();
        if let Some(buf) = &mut self.capture {
            buf.extend_from_slice(bytes);
        }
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
            cursor: &mut micro_value::TextCursor::default(),
        },
    )
}

fn is_heap_limit(out: &Outcome) -> bool {
    matches!(out, Outcome::FailAt(code, _) if code.as_str() == "RUNTIME-HEAP-LIMIT")
}

fn expected_bytes(value: &Value, debug: bool, newline: bool) -> Vec<u8> {
    let mut text = String::new();
    if debug {
        value.write_debug(&mut text).unwrap();
    } else {
        value.write_text(&mut text).unwrap();
    }
    if newline {
        text.push('\n');
    }
    text.into_bytes()
}

#[test]
fn stdio_builtins_stop_at_the_reservation_boundary() {
    let big_list =
        Value::try_list(List::try_build(5000, std::iter::repeat_n(Value::int(1), 5000)).unwrap())
            .unwrap();
    let mut map = Map::new();
    for i in 0..200_i64 {
        map = map.try_put(Value::int(i), Value::int(i)).unwrap();
    }
    let big_map = Value::try_map(map).unwrap();
    let big_str = Value::try_string(&"a".repeat(8192)).unwrap();

    let rows: [(&str, Value, bool, bool, usize); 6] = [
        ("IO.inspect", big_list.clone(), true, true, 2000),
        ("puts", big_list.clone(), false, true, 2000),
        ("IO.print", big_list.clone(), false, false, 2000),
        ("IO.warn", big_list, false, true, 2000),
        ("puts", big_map, false, true, 400),
        ("IO.inspect", big_str, true, true, 2000),
    ];

    for (key, value, debug, newline, early) in &rows {
        let args = std::slice::from_ref(value);
        let expected = expected_bytes(value, *debug, *newline);
        let mut unlimited = CaptureHost::capturing();
        let out = call(key, args, &mut unlimited);
        assert!(matches!(out, Outcome::Done(_)), "{key}");
        assert_eq!(
            unlimited.capture.as_deref(),
            Some(expected.as_slice()),
            "{key}"
        );
        drop(unlimited);
        drop(out);

        let mut original = String::new();
        value.write_debug(&mut original).unwrap();
        let baseline = Counting::live();
        let mut host = CaptureHost::default();
        let (room, result) = Counting::peak_of(|| call(key, args, &mut host));
        assert!(matches!(result, Outcome::Done(_)), "{key}");
        assert_eq!(host.wrote, expected.len(), "{key}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");

        for short in [(*early).min(room - 1), room - 1] {
            let mut host = CaptureHost::default();
            let result = Counting::with_limit(short, || call(key, args, &mut host));
            assert!(is_heap_limit(&result), "{key} at {short}: {result:?}");
            assert_eq!(host.wrote, 0, "{key}");
            assert_eq!(Counting::live(), baseline, "{key}");
            let mut after = String::new();
            value.write_debug(&mut after).unwrap();
            assert_eq!(after, original, "{key}");
        }

        let mut host = CaptureHost::default();
        let result = Counting::with_limit(room, || call(key, args, &mut host));
        assert!(matches!(result, Outcome::Done(_)), "{key} at {room}");
        assert_eq!(host.wrote, expected.len(), "{key}");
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
