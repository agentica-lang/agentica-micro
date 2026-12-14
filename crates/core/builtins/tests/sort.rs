#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `List.sort_by` against the grid of `fixtures/builtins/sort.tsv`, written by
//! `sort_peer.py` from Python's stable `sorted`: for each row the keys come
//! from the block (answered here), and the items that come back must be in
//! the order of the row.

use micro_builtins::{Env, Next, Outcome, Stdin, link};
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

fn key(kind: &str, text: &str) -> Value {
    match kind {
        "i" => Value::int(text.parse().unwrap()),
        "f" => Value::float(f64::from_bits(u64::from_str_radix(text, 16).unwrap())),
        _ => {
            let text = text.strip_prefix('s').unwrap();
            let bytes: Vec<u8> = text
                .as_bytes()
                .chunks(2)
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect();
            Value::try_string(&String::from_utf8(bytes).unwrap()).unwrap()
        }
    }
}

fn sorted(keys: &[Value]) -> Vec<i64> {
    let items = List::try_build(keys.len(), (0..keys.len() as i64).map(Value::int)).unwrap();
    let function = Value::try_function(7, std::iter::empty()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    let Outcome::Start(mut machine) = link("List.sort_by", 2).unwrap().call(
        &[Value::try_list(items).unwrap(), function],
        &mut NoHost,
        &mut env,
    ) else {
        panic!("no machine");
    };
    let mut last = None;
    loop {
        match machine.resume(last.take()).unwrap() {
            Next::Call { arg, acc, .. } => {
                assert!(acc.is_none());
                last = Some(
                    keys.get(usize::try_from(arg.as_int().unwrap()).unwrap())
                        .unwrap()
                        .clone(),
                );
            }
            Next::Done(list) => {
                let list = list.as_list().unwrap();
                return (0..list.len())
                    .map(|i| list.get(i).unwrap().as_int().unwrap())
                    .collect();
            }
        }
    }
}

fn sort_direct(keys: &[Value]) -> Vec<Value> {
    let items = List::try_build(keys.len(), keys.iter().cloned()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    let Outcome::Done(list) = link("List.sort", 1).unwrap().call(
        &[Value::try_list(items).unwrap()],
        &mut NoHost,
        &mut env,
    ) else {
        panic!("not done");
    };
    list.as_list().unwrap().iter().cloned().collect()
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a.as_float(), b.as_float()) {
        (Some(x), Some(y)) => x.to_bits() == y.to_bits(),
        _ => a.deep_equal(b) == Some(true),
    }
}

#[test]
fn the_orders_agree_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/sort.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut rows = 0;
    for line in file.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let keys: Vec<Value> = f[1]
            .split(' ')
            .filter(|k| !k.is_empty())
            .map(|k| key(f[0], k))
            .collect();
        let want: Vec<i64> = f[2]
            .split(' ')
            .filter(|k| !k.is_empty())
            .map(|k| k.parse().unwrap())
            .collect();
        assert_eq!(sorted(&keys), want, "{line}");
        let direct = sort_direct(&keys);
        let expected: Vec<&Value> = want
            .iter()
            .map(|&i| keys.get(usize::try_from(i).unwrap()).unwrap())
            .collect();
        assert_eq!(direct.len(), expected.len(), "{line}");
        for (got, exp) in direct.iter().zip(expected.iter()) {
            assert!(same_value(got, exp), "{line}: got {got:?}, want {exp:?}");
        }
        rows += 1;
    }
    assert_eq!(rows, 129);
}

#[test]
fn list_sort_edges_and_errors() {
    let call = |arg: Value| {
        let mut env = Env {
            program_name: "",
            stdin: &mut Stdin::default(),
            cursor: &mut micro_value::TextCursor::default(),
        };
        link("List.sort", 1)
            .unwrap()
            .call(&[arg], &mut NoHost, &mut env)
    };
    let list = |items: Vec<Value>| {
        Value::try_list(List::try_build(items.len(), items.into_iter()).unwrap()).unwrap()
    };

    for single in [vec![], vec![Value::nil()], vec![Value::bool(true)]] {
        let input = list(single);
        let Outcome::Done(out) = call(input.clone()) else {
            panic!("not done");
        };
        assert_eq!(out.deep_equal(&input), Some(true));
    }

    for bad in [
        Value::int(1),
        list(vec![Value::int(1), Value::float(1.0)]),
        list(vec![Value::try_string("a").unwrap(), Value::int(1)]),
        list(vec![Value::float(1.0), Value::try_string("a").unwrap()]),
        list(vec![Value::bool(true), Value::bool(false)]),
        list(vec![Value::nil(), Value::nil()]),
        list(vec![list(vec![Value::int(1)]), list(vec![Value::int(2)])]),
    ] {
        assert!(
            matches!(call(bad), Outcome::Fail(code) if code.as_str() == "RUNTIME-INTERNAL"),
            "expected RUNTIME-INTERNAL"
        );
    }
}
