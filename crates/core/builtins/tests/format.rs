#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `Format.int`, `Format.float` and `Format.text` on values, against
//! `fixtures/builtins/format.tsv` (written by `format_peer.py` from Python's
//! `int`, `str` and `%`, not from this VM): a grid of every width, precision
//! and flag for each input, and single calls with the errors of a number out of
//! range. The `--json` lines of the C VM for these errors are in `cli.rs`.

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

fn run(key: &str, args: &[Value]) -> Outcome {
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

fn hex(s: &str) -> String {
    if s.is_empty() {
        return "-".to_string();
    }
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn text(hex: &str) -> String {
    let bytes: Vec<u8> = if hex == "-" {
        vec![]
    } else {
        hex.as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    };
    String::from_utf8(bytes).unwrap()
}

/// The result as the peer writes it.
fn seen(key: &str, args: &[Value]) -> String {
    match run(key, args) {
        Outcome::Done(value) => hex(value.as_str().unwrap()),
        Outcome::FailAt(code, offset) | Outcome::FailAtWithMessage(code, offset, _) => {
            assert_eq!(code.as_str(), "RUNTIME-INVALID-COUNT", "{key}");
            format!("E:count@{offset}")
        }
        other => panic!("{key}: {other:?}"),
    }
}

fn fnv(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn numbers(header: &str, name: &str) -> Vec<i64> {
    let prefix = format!("# {name} ");
    header
        .lines()
        .find_map(|l| l.strip_prefix(&prefix))
        .unwrap()
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect()
}

fn float(hex: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(hex, 16).unwrap())
}

#[test]
fn the_rows_agree_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/format.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let widths = numbers(&file, "widths");
    let precisions = numbers(&file, "precisions");
    let (mut grids, mut calls) = (0, 0);
    for line in file.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let int = |s: &str| Value::int(s.parse().unwrap());
        if f[0] == "ex" {
            let (got, want) = match f[1] {
                "int" => (seen("Format.int", &[int(f[2]), int(f[3]), int(f[4])]), f[5]),
                "float" => (
                    seen(
                        "Format.float",
                        &[Value::float(float(f[2])), int(f[3]), int(f[4]), int(f[5])],
                    ),
                    f[6],
                ),
                _ => (
                    seen(
                        "Format.text",
                        &[
                            Value::try_string(&text(f[2])).unwrap(),
                            int(f[3]),
                            int(f[4]),
                        ],
                    ),
                    f[5],
                ),
            };
            assert_eq!(got, want, "{line}");
            calls += 1;
            continue;
        }
        let call = |precision: Option<i64>, width: i64, flags: i64| {
            let (w, fl) = (Value::int(width), Value::int(flags));
            match (f[1], precision) {
                ("int", _) => seen("Format.int", &[int(f[2]), w, fl]),
                ("text", _) => seen(
                    "Format.text",
                    &[Value::try_string(&text(f[2])).unwrap(), w, fl],
                ),
                (_, p) => {
                    let x = Value::float(float(f[2]));
                    seen("Format.float", &[x, Value::int(p.unwrap()), w, fl])
                }
            }
        };
        let precisions: Vec<Option<i64>> = if f[1] == "float" {
            precisions.iter().map(|&p| Some(p)).collect()
        } else {
            vec![None]
        };
        let mut out = String::new();
        for &precision in &precisions {
            for &width in &widths {
                for flags in 0..8 {
                    out += &(call(precision, width, flags) + "\n");
                }
            }
        }
        assert_eq!(fnv(out.as_bytes()), f[3], "{line}");
        grids += 1;
    }
    assert_eq!((grids, calls), (54, 43));
}
