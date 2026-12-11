#![allow(clippy::unwrap_used, clippy::panic)]
//! `String.length`, `bytesize`, `at`, `slice`, `reverse`, `compare`, `code`,
//! `from_code`, `contains?`, `starts_with?` and `ends_with?` on values. The
//! grid is `fixtures/builtins/string.tsv`, written by `string_peer.py` from
//! Python's `str` (which counts code points), not from this VM's strings. The
//! offsets of the errors are in the command line rows, which hold the lines of
//! the C VM.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, StdinRead, WriteError};
use micro_value::Value;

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

fn run(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
    entry.call(
        args,
        &mut NoHost,
        &mut Env {
            program_name: "",
            stdin: &mut Stdin::default(),
        },
    )
}

fn text(hex: &str) -> String {
    if hex == "-" {
        return String::new();
    }
    let bytes: Vec<u8> = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

fn hex(s: &str) -> String {
    if s.is_empty() {
        return "-".to_string();
    }
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// The result as the peer writes it.
fn seen(key: &str, args: &[Value]) -> String {
    match run(key, args) {
        Outcome::Done(value) => match (value.as_int(), value.as_bool(), value.as_str()) {
            (Some(n), _, _) => n.to_string(),
            (_, Some(b), _) => b.to_string(),
            (_, _, Some(s)) => hex(s),
            _ => panic!("{key}: {value:?}"),
        },
        Outcome::FailAt(code, _) => match code.as_str() {
            "RUNTIME-INDEX-OUT-OF-RANGE" => "E:range",
            "RUNTIME-INVALID-CHARACTER" => "E:char",
            other => panic!("{other}"),
        }
        .to_string(),
        other => panic!("{key}: {other:?}"),
    }
}

#[test]
fn the_grid_agrees_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/string.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut lines = file.lines();
    let texts: Vec<String> = lines
        .next()
        .unwrap()
        .strip_prefix("# texts ")
        .unwrap()
        .split(' ')
        .map(text)
        .collect();
    let mut numbers = |name: &str| -> Vec<i64> {
        lines
            .next()
            .unwrap()
            .strip_prefix(name)
            .unwrap()
            .split(' ')
            .map(|n| n.parse().unwrap())
            .collect()
    };
    let indexes = numbers("# indexes ");
    let codes = numbers("# codes ");
    assert_eq!((texts.len(), indexes.len(), codes.len()), (11, 9, 18));
    let mut rows = 0;
    for line in lines.filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (op, first, second, results) = (f[0], f[1], f[2], &f[3..]);
        let key = format!("String.{op}");
        let a = Value::string(text(first));
        let ints = |values: &[i64]| values.iter().map(|n| Value::int(*n)).collect::<Vec<_>>();
        let cases: Vec<Vec<Value>> = match op {
            "length" | "bytesize" | "reverse" | "code" => texts
                .iter()
                .map(|t| vec![Value::string(t.as_str())])
                .collect(),
            "from_code" => ints(&codes).into_iter().map(|n| vec![n]).collect(),
            "at" => ints(&indexes)
                .into_iter()
                .map(|n| vec![a.clone(), n])
                .collect(),
            "slice" => {
                let start = Value::int(second.parse().unwrap());
                ints(&indexes)
                    .into_iter()
                    .map(|n| vec![a.clone(), start.clone(), n])
                    .collect()
            }
            _ => texts
                .iter()
                .map(|t| vec![a.clone(), Value::string(t.as_str())])
                .collect(),
        };
        assert_eq!(cases.len(), results.len(), "{line}");
        for (args, expected) in cases.iter().zip(results) {
            assert_eq!(seen(&key, args), *expected, "{key} {args:?}");
        }
        rows += 1;
    }
    assert_eq!(rows, 4 + 1 + 4 * 11 + 11 + 11 * 9);
}

#[test]
fn a_wrong_kind_is_an_internal_error() {
    let rows = [
        ("String.length", vec![Value::int(1)]),
        (
            "String.slice",
            vec![Value::string("a"), Value::string("b"), Value::int(0)],
        ),
        ("String.at", vec![Value::int(0), Value::int(0)]),
        ("String.compare", vec![Value::string("a"), Value::int(0)]),
        ("String.from_code", vec![Value::string("a")]),
    ];
    for (key, args) in rows {
        match run(key, &args) {
            Outcome::Fail(code) => assert_eq!(code.as_str(), "RUNTIME-INTERNAL", "{key}"),
            other => panic!("{key}: {other:?}"),
        }
    }
}
