#![allow(clippy::unwrap_used, clippy::panic)]
//! `String.to_int!`, `to_float!`, `multiply` and `replace` on values, against
//! `fixtures/builtins/number_text.tsv` (written by `number_text_peer.py` from
//! Python's `int`, `float` and `str`, not from this VM). The offsets of the
//! errors are in the command line rows, which hold the lines of the C VM.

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

/// A count whose result is too long to build in every run.
const BIG: i64 = 1 << 20;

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

fn hex(s: &str) -> String {
    if s.is_empty() {
        return "-".to_string();
    }
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// The result as the peer writes it.
fn seen(key: &str, args: &[Value]) -> String {
    match run(key, args) {
        Outcome::Done(value) => match (value.as_int(), value.as_float(), value.as_str()) {
            (Some(n), _, _) => n.to_string(),
            (_, Some(x), _) if x.is_nan() => "nan".to_string(),
            (_, Some(x), _) => format!("{:016x}", x.to_bits()),
            (_, _, Some(s)) => hex(s),
            _ => panic!("{key}: {value:?}"),
        },
        Outcome::FailAt(code, offset)
        | Outcome::FailAtWithMessage(code, offset, _)
        | Outcome::FailAtWithText(code, offset, _) => {
            let name = match code.as_str() {
                "RUNTIME-INVALID-NUMBER" => "E:number",
                "RUNTIME-INTEGER-OVERFLOW" => "E:overflow",
                "RUNTIME-INVALID-COUNT" => "E:count",
                other => panic!("{other}"),
            };
            format!("{name}@{offset}")
        }
        other => panic!("{key}: {other:?}"),
    }
}

#[test]
fn the_rows_agree_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/number_text.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut counts = [0; 4];
    let tos = ["-", "2d", "c3a9c3a9", "f09f9880f09f9880"];
    for line in file.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let s = text(f[1]);
        match f[0] {
            "to_int" => {
                assert_eq!(
                    seen("String.to_int!", &[Value::string(s.as_str())]),
                    f[3],
                    "{s:?}"
                );
                match run("String.to_int", &[Value::string(s.as_str())]) {
                    Outcome::Done(value) => {
                        let (ok, integer) = value.as_result().unwrap();
                        assert!(ok, "{s:?}");
                        assert_eq!(integer.as_int().unwrap().to_string(), f[2], "{s:?}");
                    }
                    Outcome::ErrorResult(kind, _) => assert_eq!(kind, f[2], "{s:?}"),
                    other => panic!("{s:?}: {other:?}"),
                }
                counts[0] += 1;
            }
            "to_float" => {
                assert_eq!(
                    seen("String.to_float!", &[Value::string(s.as_str())]),
                    f[3],
                    "{s:?}"
                );
                match run("String.to_float", &[Value::string(s.as_str())]) {
                    Outcome::Done(value) => {
                        let (ok, float) = value.as_result().unwrap();
                        let x = float.as_float().unwrap();
                        assert!(ok, "{s:?}");
                        let bits = if x.is_nan() {
                            assert_eq!(x.to_bits(), 0x7ff8_0000_0000_0000, "{s:?}");
                            "nan".to_string()
                        } else {
                            format!("{:016x}", x.to_bits())
                        };
                        assert_eq!(bits, f[3], "{s:?}");
                    }
                    Outcome::ErrorResult(kind, _) => {
                        assert_eq!(kind, "number.parse", "{s:?}");
                        assert_eq!(f[3], "E:number@0", "{s:?}");
                    }
                    other => panic!("{s:?}: {other:?}"),
                }
                counts[1] += 1;
            }
            "multiply" => {
                let n: i64 = f[2].parse().unwrap();
                let args = [Value::string(s.as_str()), Value::int(n)];
                if f[3].starts_with("len:") && n > BIG {
                    // The 256 MiB boundary is in `the_longest_repeat_is_built`.
                } else if let Some(size) = f[3].strip_prefix("len:") {
                    let Outcome::Done(out) = run("String.multiply", &args) else {
                        panic!("{s:?} * {n}")
                    };
                    let out = out.as_str().unwrap();
                    assert_eq!(out.len().to_string(), size, "{s:?} * {n}");
                    if n <= 1000 {
                        assert_eq!(out, s.repeat(usize::try_from(n).unwrap()));
                    }
                } else {
                    assert_eq!(seen("String.multiply", &args), f[3], "{s:?} * {n}");
                }
                counts[2] += 1;
            }
            "replace" => {
                let from = text(f[2]);
                for (to, expected) in tos.iter().zip(&f[3..]) {
                    let args = [
                        Value::string(s.as_str()),
                        Value::string(from.as_str()),
                        Value::string(text(to)),
                    ];
                    assert_eq!(
                        seen("String.replace", &args),
                        *expected,
                        "{s:?} {from:?} {to}"
                    );
                }
                counts[3] += 1;
            }
            other => panic!("{other}"),
        }
    }
    assert_eq!(counts, [42, 88, 43, 40]);
}

#[test]
fn a_wrong_kind_is_an_internal_error() {
    let rows = [
        ("String.to_int!", vec![Value::int(1)]),
        ("String.to_float!", vec![Value::float(1.0)]),
        (
            "String.multiply",
            vec![Value::string("a"), Value::string("b")],
        ),
        (
            "String.replace",
            vec![Value::string("a"), Value::string("b"), Value::int(0)],
        ),
    ];
    for (key, args) in rows {
        match run(key, &args) {
            Outcome::Fail(code) => assert_eq!(code.as_str(), "RUNTIME-INTERNAL", "{key}"),
            other => panic!("{key}: {other:?}"),
        }
    }
}

/// The result at the limit of `multiply` (256 MiB, a peak of about 512 MiB while
/// it is made): the rows of the table that name a size over `BIG`.
#[test]
#[ignore = "512 MiB peak"]
fn the_longest_repeat_is_built() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/number_text.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut built = 0;
    for line in file.lines().filter(|l| l.starts_with("multiply\t")) {
        let f: Vec<&str> = line.split('\t').collect();
        let n: i64 = f[2].parse().unwrap();
        let Some(size) = f[3].strip_prefix("len:").filter(|_| n > BIG) else {
            continue;
        };
        let s = text(f[1]);
        let Outcome::Done(out) = run(
            "String.multiply",
            &[Value::string(s.as_str()), Value::int(n)],
        ) else {
            panic!("{s:?} * {n}")
        };
        let out = out.as_str().unwrap();
        assert_eq!(out.len().to_string(), size);
        assert!(out.starts_with(&s) && out.ends_with(&s));
        built += 1;
    }
    assert_eq!(built, 1);
}
