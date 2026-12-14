#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
//! `List.*` and `Range.*` on values: the grids of the Python peer
//! (`list_peer.py`), then what a grid cannot say: the spans of the errors, a
//! shared list left as it was, a wrong kind of argument, a huge range that
//! allocates nothing.

use micro_builtins::{Env, Outcome, Stdin, link};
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

const MIN: i64 = i64::MIN;
const MAX: i64 = i64::MAX;

fn call(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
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

fn items(n: i64) -> Value {
    Value::try_list(List::try_build(usize::try_from(n).unwrap(), (0..n).map(Value::int)).unwrap())
        .unwrap()
}

fn debug(v: &Value) -> String {
    let mut out = String::new();
    v.write_debug(&mut out).unwrap();
    out
}

/// The text of the peer: the debug form, or a summary past 70 items.
fn peer_text(v: &Value) -> String {
    let list = v.as_list().unwrap();
    if list.len() <= 70 {
        return debug(v);
    }
    let ints: Vec<i64> = list.iter().map(|x| x.as_int().unwrap()).collect();
    format!(
        "n={} first={} last={} sum={}",
        ints.len(),
        ints[0],
        ints[ints.len() - 1],
        ints.iter().sum::<i64>()
    )
}

fn seen(outcome: Outcome) -> String {
    match outcome {
        Outcome::Done(v) if v.as_list().is_some() => peer_text(&v),
        Outcome::Done(v) => v
            .as_int()
            .map(|n| n.to_string())
            .or_else(|| v.as_bool().map(|b| b.to_string()))
            .unwrap(),
        Outcome::FailAt(code, _)
        | Outcome::FailAtWithMessage(code, _, _)
        | Outcome::FailAtWithText(code, _, _) => match code.as_str() {
            "RUNTIME-INDEX-OUT-OF-RANGE" => "E:index".into(),
            "RUNTIME-INVALID-COUNT" => "E:count".into(),
            "RUNTIME-INTEGER-OVERFLOW" => "E:overflow".into(),
            other => panic!("{other}"),
        },
        other => panic!("{other:?}"),
    }
}

fn rows(file: &str) -> Vec<Vec<String>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins")
        .join(file);
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').map(String::from).collect())
        .collect()
}

const LENS: [i64; 7] = [0, 1, 2, 3, 32, 33, 65];
const GRID: [i64; 10] = [MIN, -1, 0, 1, 2, 3, 32, 33, 66, MAX];
const COUNTS: [i64; 10] = [
    MIN,
    -1,
    0,
    1,
    2,
    33,
    (1 << 20) - 1,
    1 << 20,
    (1 << 20) + 1,
    MAX,
];
const PROBES: [i64; 8] = [MIN, -1, 0, 1, 2, 4, 5, MAX];

#[test]
fn the_list_grid_agrees_with_the_python_peer() {
    let mut checked = 0;
    for row in rows("list.tsv") {
        let (op, n) = (row[0].as_str(), row[1].parse::<i64>().unwrap_or(0));
        let key = format!("List.{op}");
        let results = &row[2..];
        let cases: Vec<Vec<Value>> = match op {
            "size" | "reverse" => vec![vec![items(n)]],
            "append" => vec![vec![items(n), Value::int(99)]],
            "concat" => LENS.iter().map(|m| vec![items(n), items(*m)]).collect(),
            "set" => GRID
                .iter()
                .map(|g| vec![items(n), Value::int(*g), Value::int(99)])
                .collect(),
            "repeat" => COUNTS
                .iter()
                .map(|k| vec![Value::int(7), Value::int(*k)])
                .collect(),
            _ => GRID
                .iter()
                .map(|g| vec![items(n), Value::int(*g)])
                .collect(),
        };
        assert_eq!(cases.len(), results.len(), "{row:?}");
        for (args, expected) in cases.iter().zip(results) {
            assert_eq!(&seen(call(&key, args)), expected, "{key} {n} {args:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 7 * (1 + 1 + 1 + 7 + 4 * 10) + 10);
}

#[test]
fn the_range_grid_agrees_with_the_python_peer() {
    let mut checked = 0;
    for row in rows("range.tsv") {
        let (a, b) = (row[1].parse().unwrap(), row[2].parse().unwrap());
        let range = Value::range(a, b, row[3] == "...");
        let key = format!("Range.{}", row[0]);
        let cases: Vec<Vec<Value>> = if row[0] == "include?" {
            PROBES
                .iter()
                .map(|x| vec![range.clone(), Value::int(*x)])
                .collect()
        } else {
            vec![vec![range]]
        };
        assert_eq!(cases.len(), row.len() - 4, "{row:?}");
        for (args, expected) in cases.iter().zip(&row[4..]) {
            assert_eq!(&seen(call(&key, args)), expected, "{key} {row:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 5 * 5 * 2 * (1 + 1 + 8));
}

fn fail_at(outcome: Outcome) -> (String, u32) {
    match outcome {
        Outcome::FailAt(code, at)
        | Outcome::FailAtWithMessage(code, at, _)
        | Outcome::FailAtWithText(code, at, _) => (code.as_str().to_string(), at),
        other => panic!("{other:?}"),
    }
}

/// An argument error is reported at the argument: the second one is two spans
/// on, the range (the first) one span on.
#[test]
fn the_errors_are_at_the_span_of_the_argument() {
    let list = items(3);
    let (index, count) = ("RUNTIME-INDEX-OUT-OF-RANGE", "RUNTIME-INVALID-COUNT");
    let at = |key: &str, args: &[Value]| fail_at(call(key, args));
    assert_eq!(
        at("List.at", &[list.clone(), Value::int(3)]),
        (index.into(), 2)
    );
    assert_eq!(
        at("List.set", &[list.clone(), Value::int(-1), Value::nil()]),
        (index.into(), 2)
    );
    assert_eq!(
        at("List.take", &[list.clone(), Value::int(-1)]),
        (count.into(), 2)
    );
    assert_eq!(at("List.drop", &[list, Value::int(MIN)]), (count.into(), 2));
    assert_eq!(
        at("List.repeat", &[Value::nil(), Value::int(1 << 21)]),
        (count.into(), 2)
    );
    let all = Value::range(MIN, MAX, false);
    assert_eq!(
        at("Range.size", std::slice::from_ref(&all)),
        ("RUNTIME-INTEGER-OVERFLOW".into(), 1)
    );
    assert_eq!(at("Range.to_a", &[all]), (count.into(), 1));
}

/// A list is immutable: what an entry took is as it was, and the result of
/// `set` and `append` shares the rest.
#[test]
fn a_list_in_use_is_not_changed() {
    let base = items(40);
    let before = debug(&base);
    let other = items(3);
    let done = |key: &str, args: &[Value]| match call(key, args) {
        Outcome::Done(v) => v,
        other => panic!("{other:?}"),
    };
    let set = done("List.set", &[base.clone(), Value::int(35), Value::int(-1)]);
    let appended = done("List.append", &[base.clone(), Value::int(-2)]);
    let joined = done("List.concat", &[base.clone(), other.clone()]);
    let reversed = done("List.reverse", std::slice::from_ref(&base));
    let taken = done("List.take", &[base.clone(), Value::int(5)]);
    let dropped = done("List.drop", &[base.clone(), Value::int(38)]);
    assert_eq!(debug(&base), before);
    assert_eq!(debug(&other), "[0, 1, 2]");
    assert_eq!(set.as_list().unwrap().get(35).unwrap().as_int(), Some(-1));
    assert_eq!(appended.as_list().unwrap().len(), 41);
    assert_eq!(joined.as_list().unwrap().len(), 43);
    assert_eq!(
        reversed.as_list().unwrap().get(0).unwrap().as_int(),
        Some(39)
    );
    assert_eq!(debug(&taken), "[0, 1, 2, 3, 4]");
    assert_eq!(debug(&dropped), "[38, 39]");
    let again = done("List.set", &[set.clone(), Value::int(35), Value::int(35)]);
    assert!(again.deep_equal(&base).unwrap());
}

/// A list nested in a list is an item as any other, and a drop of the last
/// owner of a long chain does not recurse (`micro-value`).
#[test]
fn items_are_any_value() {
    let inner = items(2);
    let outer = done_list(call("List.repeat", &[inner.clone(), Value::int(3)]));
    assert_eq!(debug(&outer), "[[0, 1], [0, 1], [0, 1]]");
    let mut chain = Value::try_list(List::new()).unwrap();
    for _ in 0..100_000 {
        chain = done_list(call(
            "List.append",
            &[Value::try_list(List::new()).unwrap(), chain],
        ));
    }
    drop(chain);
}

fn done_list(outcome: Outcome) -> Value {
    match outcome {
        Outcome::Done(v) => v,
        other => panic!("{other:?}"),
    }
}

/// A range is its ends, so a range of the whole of Int is asked for its size
/// and its members without a walk.
#[test]
fn a_huge_range_costs_nothing() {
    let huge = Value::range(MIN, MAX - 1, false);
    let probe = |x: i64| seen(call("Range.include?", &[huge.clone(), Value::int(x)]));
    assert_eq!(probe(MAX - 1), "true");
    assert_eq!(probe(MAX), "false");
    assert_eq!(
        seen(call("Range.size", std::slice::from_ref(&huge))),
        "E:overflow"
    );
    assert_eq!(seen(call("Range.to_a", &[huge])), "E:count");
    let edge = Value::range(MAX - 1, MAX, false);
    assert_eq!(
        seen(call("Range.to_a", &[edge])),
        "[9223372036854775806, 9223372036854775807]"
    );
    let last = Value::range(MAX, MAX, false);
    assert_eq!(seen(call("Range.size", &[last])), "1");
}

#[test]
fn a_wrong_kind_is_an_internal_error() {
    let rows: Vec<(&str, Vec<Value>)> = vec![
        ("List.size", vec![Value::int(1)]),
        ("List.at", vec![items(2), Value::try_string("0").unwrap()]),
        ("List.at", vec![Value::nil(), Value::int(0)]),
        ("List.take", vec![items(2), Value::float(1.0)]),
        ("List.repeat", vec![Value::int(1), Value::bool(true)]),
        ("List.concat", vec![items(1), Value::int(1)]),
        ("List.concat", vec![Value::int(1), items(1)]),
        ("Range.size", vec![items(1)]),
        ("Range.to_a", vec![Value::int(1)]),
        (
            "Range.include?",
            vec![Value::range(0, 1, false), Value::nil()],
        ),
    ];
    for (key, args) in rows {
        match call(key, &args) {
            Outcome::Fail(code) => assert_eq!(code.as_str(), "RUNTIME-INTERNAL", "{key}"),
            other => panic!("{key}: {other:?}"),
        }
    }
}
