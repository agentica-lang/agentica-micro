#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! The machines of the builtins that call a function, driven by
//! hand as the interpreter drives them: ask for the first call, answer each
//! call with a result, and read what the builtin returns. The runs of the
//! whole VM, against the C VM, are in `adapters/native/tests/cli.rs`.

use micro_builtins::{Env, Machine, Next, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_value::{List, Value};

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

fn start(key: &str, args: &[Value]) -> Result<Machine, Outcome> {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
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
    Value::try_list(List::try_build(items.len(), items.iter().map(|n| Value::int(*n))).unwrap())
        .unwrap()
}

/// One call of the machine: the running value (`reduce`), the argument, and
/// whether a step is charged.
type Call = (Option<i64>, i64, bool);

/// Every call the machine makes, answered by `answer`, and what it returns.
fn drive_with(
    mut machine: Machine,
    mut answer: impl FnMut(Option<&Value>, &Value) -> Value,
) -> (Vec<Call>, Value) {
    let mut calls = vec![];
    let mut last = None;
    loop {
        match machine.resume(last.take()).unwrap() {
            Next::Call {
                function,
                acc,
                arg,
                step,
            } => {
                assert_eq!(function.as_function().unwrap().0, 7);
                calls.push((
                    acc.as_ref().map(|a| a.as_int().unwrap()),
                    arg.as_int().unwrap(),
                    step,
                ));
                last = Some(answer(acc.as_ref(), &arg));
            }
            Next::Done(value) => return (calls, value),
        }
    }
}

fn drive(machine: Machine, answer: impl Fn(&Value) -> Value) -> (Vec<(i64, bool)>, Value) {
    let (calls, out) = drive_with(machine, |_, arg| answer(arg));
    let calls = calls
        .into_iter()
        .map(|(acc, arg, step)| {
            assert_eq!(acc, None);
            (arg, step)
        })
        .collect();
    (calls, out)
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
    bad(start("Range.each", &[Value::int(1), function()]).unwrap_err());
    bad(start("Int.upto", &[Value::int(1), Value::float(2.0), function()]).unwrap_err());
    bad(start("Int.downto", &[Value::int(1), Value::int(0), Value::nil()]).unwrap_err());
    bad(start("List.reduce", &[Value::nil(), Value::int(0), function()]).unwrap_err());
    bad(start("List.sort_by", &[ints(&[1]), Value::nil()]).unwrap_err());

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

fn bools(items: &[bool]) -> Value {
    Value::try_list(List::try_build(items.len(), items.iter().map(|b| Value::bool(*b))).unwrap())
        .unwrap()
}

#[test]
fn any_and_all_stop_at_the_first_answer_that_decides() {
    let positive = |x: &Value| Value::bool(x.as_int().unwrap() > 0);
    let list = || ints(&[-1, 2, 3]);
    let m = start("List.any?", &[list(), function()]).unwrap();
    let (calls, out) = drive(m, positive);
    assert_eq!(calls, [(-1, false), (2, false)]);
    assert_eq!(out.as_bool(), Some(true));

    let m = start("List.all?", &[list(), function()]).unwrap();
    let (calls, out) = drive(m, positive);
    assert_eq!(calls, [(-1, false)]);
    assert_eq!(out.as_bool(), Some(false));

    let m = start("List.any?", &[ints(&[-1, -2]), function()]).unwrap();
    let (calls, out) = drive(m, positive);
    assert_eq!((calls.len(), out.as_bool()), (2, Some(false)));
    let m = start("List.all?", &[ints(&[1, 2]), function()]).unwrap();
    let (calls, out) = drive(m, positive);
    assert_eq!((calls.len(), out.as_bool()), (2, Some(true)));

    for (key, empty) in [("List.any?", false), ("List.all?", true)] {
        let (calls, out) = drive(start(key, &[ints(&[]), function()]).unwrap(), |_| {
            Value::nil()
        });
        assert_eq!((calls.len(), out.as_bool()), (0, Some(empty)), "{key}");
    }
    let mut m = start("List.any?", &[bools(&[true]), function()]).unwrap();
    assert!(matches!(m.resume(None), Ok(Next::Call { .. })));
    assert!(m.resume(Some(Value::int(1))).is_err());
}

#[test]
fn reduce_calls_with_the_running_value_and_the_item() {
    let m = start(
        "List.reduce",
        &[ints(&[1, 2, 3]), Value::int(10), function()],
    )
    .unwrap();
    let (calls, out) = drive_with(m, |acc, item| {
        Value::int(acc.unwrap().as_int().unwrap() * 2 + item.as_int().unwrap())
    });
    assert_eq!(
        calls,
        [
            (Some(10), 1, false),
            (Some(21), 2, false),
            (Some(44), 3, false)
        ]
    );
    assert_eq!(out.as_int(), Some(91));

    let m = start("List.reduce", &[ints(&[]), Value::int(5), function()]).unwrap();
    let (calls, out) = drive_with(m, |_, _| Value::nil());
    assert!(calls.is_empty());
    assert_eq!(out.as_int(), Some(5));
}

#[test]
fn ranges_and_the_two_directions_count_as_the_c_vm_does() {
    let run = |key: &str, args: &[Value]| {
        let mut all = args.to_vec();
        all.push(function());
        let (calls, out) = drive(start(key, &all).unwrap(), |_| Value::void());
        assert!(out.is_void());
        assert!(calls.iter().all(|c| c.1), "{key}: a step for each call");
        calls.into_iter().map(|c| c.0).collect::<Vec<_>>()
    };
    let range = |a, b, exclusive| Value::range(a, b, exclusive);
    assert_eq!(run("Range.each", &[range(2, 5, false)]), [2, 3, 4, 5]);
    assert_eq!(run("Range.each", &[range(2, 5, true)]), [2, 3, 4]);
    assert_eq!(run("Range.each", &[range(3, 3, false)]), [3]);
    assert!(run("Range.each", &[range(3, 3, true)]).is_empty());
    assert!(run("Range.each", &[range(5, 2, false)]).is_empty());
    assert_eq!(
        run("Int.upto", &[Value::int(-1), Value::int(2)]),
        [-1, 0, 1, 2]
    );
    assert_eq!(run("Int.upto", &[Value::int(4), Value::int(4)]), [4]);
    assert!(run("Int.upto", &[Value::int(5), Value::int(4)]).is_empty());
    assert_eq!(
        run("Int.downto", &[Value::int(2), Value::int(-1)]),
        [2, 1, 0, -1]
    );
    assert_eq!(run("Int.downto", &[Value::int(4), Value::int(4)]), [4]);
    assert!(run("Int.downto", &[Value::int(4), Value::int(5)]).is_empty());
}

#[test]
fn the_counting_loops_stop_at_the_ends_of_the_integers() {
    let run = |key: &str, a: i64, b: i64| {
        let args = [Value::int(a), Value::int(b), function()];
        drive(start(key, &args).unwrap(), |_| Value::void()).0
    };
    let ends = |calls: Vec<(i64, bool)>| calls.into_iter().map(|c| c.0).collect::<Vec<_>>();
    assert_eq!(
        ends(run("Int.upto", i64::MAX - 1, i64::MAX)),
        [i64::MAX - 1, i64::MAX]
    );
    assert_eq!(ends(run("Int.upto", i64::MAX, i64::MAX)), [i64::MAX]);
    assert_eq!(
        ends(run("Int.downto", i64::MIN + 1, i64::MIN)),
        [i64::MIN + 1, i64::MIN]
    );
    assert_eq!(ends(run("Int.downto", i64::MIN, i64::MIN)), [i64::MIN]);
    let all = Value::range(i64::MAX - 1, i64::MAX, false);
    let (calls, _) = drive(start("Range.each", &[all, function()]).unwrap(), |_| {
        Value::void()
    });
    assert_eq!(calls.len(), 2);
}

#[test]
fn sort_by_asks_for_every_key_in_item_order_and_returns_the_items_sorted() {
    let m = start("List.sort_by", &[ints(&[10, 11, 12, 13]), function()]).unwrap();
    let keys = [3, 1, 3, 0];
    let (calls, out) = drive(m, |x| {
        Value::int(keys[usize::try_from(x.as_int().unwrap() - 10).unwrap()])
    });
    assert_eq!(calls, [(10, false), (11, false), (12, false), (13, false)]);
    assert_eq!(shown(&out), "[13, 11, 10, 12]");

    // a list of one item still asks for its key, whatever it is, and an empty list asks for none
    let m = start("List.sort_by", &[ints(&[7]), function()]).unwrap();
    let (calls, out) = drive(m, |_| Value::nil());
    assert_eq!((calls.len(), shown(&out).as_str()), (1, "[7]"));
    let (calls, out) = drive(
        start("List.sort_by", &[ints(&[]), function()]).unwrap(),
        |_| Value::nil(),
    );
    assert_eq!((calls.len(), shown(&out).as_str()), (0, "[]"));
}

#[test]
fn keys_of_two_kinds_or_of_no_order_are_a_wrong_tag() {
    let sort = |keys: Vec<Value>| {
        let items = ints(&(0..i64::try_from(keys.len()).unwrap()).collect::<Vec<_>>());
        let mut m = start("List.sort_by", &[items, function()]).unwrap();
        let mut last = None;
        let mut keys = keys.into_iter();
        loop {
            match m.resume(last.take()) {
                Ok(Next::Call { .. }) => last = keys.next(),
                Ok(Next::Done(_)) => return true,
                Err(Outcome::Fail(code)) => {
                    assert_eq!(code.as_str(), "RUNTIME-INTERNAL");
                    return false;
                }
                Err(other) => panic!("{other:?}"),
            }
        }
    };
    assert!(!sort(vec![Value::int(1), Value::float(1.0)]));
    assert!(!sort(vec![Value::float(1.0), Value::int(1)]));
    assert!(!sort(vec![Value::try_string("a").unwrap(), Value::int(1)]));
    assert!(!sort(vec![Value::int(1), Value::try_string("a").unwrap()]));
    assert!(!sort(vec![Value::bool(true), Value::bool(false)]));
    assert!(sort(vec![Value::int(2), Value::int(1)]));
}

#[test]
fn a_call_with_the_wrong_number_of_arguments_is_a_wrong_tag() {
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    for (key, arity) in [("List.reduce", 3), ("Int.upto", 3), ("Int.downto", 3)] {
        let outcome =
            link(key, arity)
                .unwrap()
                .call(&[ints(&[1]), function()], &mut NoHost, &mut env);
        assert!(
            matches!(outcome, Outcome::Fail(code) if code.as_str() == "RUNTIME-INTERNAL"),
            "{key}"
        );
    }
}
