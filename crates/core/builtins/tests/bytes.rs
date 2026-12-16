#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `Bytes.to_i`, `Bytes.index` and `String.from_bytes` against
//! `fixtures/builtins/bytes.tsv`, which `bytes_peer.py` writes from Python's
//! integers, `bytes.find` and its strict UTF-8 codec: the sign and width of
//! `to_i` and the ends of Int, a range outside the bytes, a negative `from`,
//! and the byte sequences that are not UTF-8.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_value::Value;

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

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// The result as the peer writes it.
fn peer_text(outcome: Outcome) -> String {
    match outcome {
        Outcome::Done(value) => match value.as_result() {
            Some((true, n)) if n.as_int().is_some() => format!("ok {}", n.as_int().unwrap()),
            Some((true, text)) => format!("ok {}", hex(text.as_str().unwrap().as_bytes())),
            other => panic!("{other:?}"),
        },
        Outcome::Optional(Some(n)) => format!("some {}", n.as_int().unwrap()),
        Outcome::Optional(None) => "none".to_string(),
        Outcome::ErrorResult(kind, _) | Outcome::ErrorResultWithDetails(kind, _, _) => {
            format!("E:{kind}")
        }
        Outcome::FailAt(code, at)
        | Outcome::FailAtWithMessage(code, at, _)
        | Outcome::FailAtWithText(code, at, _) => format!("E:{}@{at}", code.as_str()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_grid_agrees_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/bytes.tsv");
    let text = std::fs::read_to_string(path).unwrap();
    let mut rows = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 5, "{line}");
        let data = Value::try_bytes(&unhex(f[1])).unwrap();
        let int = |s: &str| Value::int(s.parse().unwrap());
        let (key, args) = match f[0] {
            "to_i" => ("Bytes.to_i", vec![data, int(f[2]), int(f[3])]),
            "index" => ("Bytes.index", vec![data, int(f[2]), int(f[3])]),
            "from_bytes" => ("String.from_bytes.bytes", vec![data]),
            _ => panic!("{line}"),
        };
        let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
        let mut env = Env {
            program_name: "",
            stdin: &mut Stdin::default(),
            cursor: &mut micro_value::TextCursor::default(),
        };
        let seen = peer_text(entry.call(&args, &mut NoHost, &mut env));
        assert_eq!(seen, f[4], "{line}");
        rows += 1;
    }
    assert_eq!(rows, 24 + 9 * 9 + 9 * 12 + 22);
}
