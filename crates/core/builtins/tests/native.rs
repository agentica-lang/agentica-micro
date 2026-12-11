#![allow(clippy::unwrap_used, clippy::panic)]
//! The machines of `List.map`, `filter`, `each` and `Int.times`, driven by
//! hand as the interpreter drives them: ask for the first call, answer each
//! call with a result, and read what the builtin returns. The runs of the
//! whole VM, against the C VM, are in `adapters/native/tests/cli.rs`.

use micro_builtins::{Env, Machine, Next, Outcome, Stdin, link};
use micro_ports::{Clock, Console, StdinRead, WriteError};
use micro_value::{List, Value};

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

fn start(key: &str, args: &[Value]) -> Result<Machine, Outcome> {
    let entry = link(key, 2).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
    };
    match entry.call(args, &mut NoHost, &mut env) {
        Outcome::Start(machine) => Ok(machine),
        other => Err(other),
    }
}

fn function() -> Value {
    Value::try_function(7, std::iter::empty()).unwrap()
}

fn ints(items: &[i64]) -> Value {
    Value::list(items.iter().map(|n| Value::int(*n)).collect::<List>())
}

/// Every call the machine makes, answered by `answer`, and what it returns.
fn drive(mut machine: Machine, answer: impl Fn(&Value) -> Value) -> (Vec<(i64, bool)>, Value) {
    let mut calls = vec![];
    let mut last = None;
    loop {
        match machine.resume(last.take()).unwrap() {
            Next::Call {
                function,
                arg,
                step,
            } => {
                assert_eq!(function.as_function().unwrap().0, 7);
                calls.push((arg.as_int().unwrap(), step));
                last = Some(answer(&arg));
            }
            Next::Done(value) => return (calls, value),
        }
    }
}

fn shown(v: &Value) -> String {
    let mut text = String::new();
    v.write_debug(&mut text).unwrap();
    text
}

#[test]
fn map_filter_each_and_times_call_the_function_for_each_item() {
    let list = || ints(&[1, 2, 3, 4]);
    let m = start("List.map", &[list(), function()]).unwrap();
    let (calls, out) = drive(m, |x| Value::int(x.as_int().unwrap() * 10));
    assert_eq!(calls, [(1, false), (2, false), (3, false), (4, false)]);
    assert_eq!(shown(&out), "[10, 20, 30, 40]");

    let m = start("List.filter", &[list(), function()]).unwrap();
    let (calls, out) = drive(m, |x| Value::bool(x.as_int().unwrap() % 2 == 0));
    assert_eq!(calls.len(), 4);
    assert_eq!(shown(&out), "[2, 4]");

    let m = start("List.each", &[list(), function()]).unwrap();
    let (calls, out) = drive(m, |_| Value::int(99));
    assert_eq!(calls.len(), 4);
    assert!(out.is_void());

    // the counting loop charges a step for each call, the list ones none
    let m = start("Int.times", &[Value::int(3), function()]).unwrap();
    let (calls, out) = drive(m, |_| Value::void());
    assert_eq!(calls, [(0, true), (1, true), (2, true)]);
    assert!(out.is_void());
}

#[test]
fn an_empty_list_and_a_count_that_is_not_positive_call_nothing() {
    for key in ["List.map", "List.filter", "List.each"] {
        let (calls, out) = drive(start(key, &[ints(&[]), function()]).unwrap(), |_| {
            Value::nil()
        });
        assert!(calls.is_empty(), "{key}");
        assert_eq!(out.as_list().map(List::len).unwrap_or(0), 0, "{key}");
    }
    for n in [0, -1, i64::MIN] {
        let (calls, out) = drive(
            start("Int.times", &[Value::int(n), function()]).unwrap(),
            |_| Value::nil(),
        );
        assert!(calls.is_empty() && out.is_void(), "{n}");
    }
}

#[test]
fn a_wrong_kind_is_an_internal_error_at_span_zero() {
    let bad = |outcome: Outcome| match outcome {
        Outcome::Fail(code) => assert_eq!(code.as_str(), "RUNTIME-INTERNAL"),
        other => panic!("{other:?}"),
    };
    bad(start("List.map", &[Value::int(1), function()]).unwrap_err());
    bad(start("List.map", &[ints(&[1]), Value::int(1)]).unwrap_err());
    bad(start("Int.times", &[Value::float(1.0), function()]).unwrap_err());
    bad(start("Int.times", &[Value::int(1), Value::nil()]).unwrap_err());

    // a filter block that does not answer with a Bool
    let mut m = start("List.filter", &[ints(&[1]), function()]).unwrap();
    assert!(matches!(m.resume(None), Ok(Next::Call { .. })));
    bad(m.resume(Some(Value::int(1))).unwrap_err());
}

#[test]
fn a_count_past_the_range_of_a_32_bit_usize_still_runs() {
    // 2^33 calls are never made: the first three are, and none is the last.
    let mut m = start("Int.times", &[Value::int(1 << 33), function()]).unwrap();
    let mut last = None;
    for n in 0..3 {
        match m.resume(last.take()).unwrap() {
            Next::Call { arg, step, .. } => {
                assert_eq!((arg.as_int(), step), (Some(n), true));
                last = Some(Value::void());
            }
            Next::Done(_) => panic!("done after {n} calls"),
        }
    }
    let mut m = start("Int.times", &[Value::int(i64::MAX), function()]).unwrap();
    assert!(matches!(m.resume(None), Ok(Next::Call { .. })));
}
