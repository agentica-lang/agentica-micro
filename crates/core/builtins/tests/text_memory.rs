#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
//! Heap-limit boundaries for `String.trim`, `String.slice`, `String.split`, and
//! contextual `String.downcase`: each fails with `RUNTIME-HEAP-LIMIT`, frees
//! everything it allocated, leaves its source unchanged, passes at the exact
//! peak and fails one byte below it.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_testkit::Counting;
use micro_value::Value;

#[global_allocator]
static COUNTING: Counting = Counting;

struct NoHost;

impl Clock for NoHost {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Memory for NoHost {
    fn available(&self) -> usize {
        usize::MAX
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

fn call(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, args.len() as u32).unwrap();
    entry.call(
        args,
        &mut NoHost,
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

#[test]
fn string_builtins_stop_at_the_reservation_boundary() {
    let trim_arg = Value::try_string(&format!(" {}", "a".repeat(8192))).unwrap();
    let slice_arg = Value::try_string(&"a".repeat(8192)).unwrap();
    let split_arg =
        Value::try_string(&format!("{},{}", "a".repeat(4096), "b".repeat(4096))).unwrap();
    let sigma_arg = Value::try_string(&format!("Σ{}", "İ".repeat(1000))).unwrap();
    let char_split_arg = Value::try_string(&"a".repeat(256)).unwrap();

    for (key, args) in [
        ("String.trim", vec![trim_arg]),
        (
            "String.slice",
            vec![slice_arg, Value::int(1), Value::int(8191)],
        ),
        (
            "String.split",
            vec![split_arg, Value::try_string(",").unwrap()],
        ),
        (
            "String.split",
            vec![char_split_arg, Value::try_string("").unwrap()],
        ),
        ("String.downcase", vec![sigma_arg]),
    ] {
        let original = args[0].as_str().unwrap().to_string();
        let baseline = Counting::live();
        let (room, result) = Counting::peak_of(|| call(key, &args));
        assert!(matches!(result, Outcome::Done(_)), "{key}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");

        for short in [room / 2, room - 1] {
            let result = Counting::with_limit(short, || call(key, &args));
            assert!(is_heap_limit(&result), "{key} at {short}: {result:?}");
            assert_eq!(Counting::live(), baseline, "{key}");
            assert_eq!(args[0].as_str().unwrap(), original, "{key}");
        }

        let result = Counting::with_limit(room, || call(key, &args));
        assert!(matches!(result, Outcome::Done(_)), "{key} at {room}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
    }
}
