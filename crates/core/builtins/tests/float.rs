#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `Float.*`, `Math.sqrt` and `String.from_int` / `from_float` on values. The
//! grid is `fixtures/builtins/float.tsv`, written by `float_peer.py` from
//! Python's exact integers and fractions (not from this VM's arithmetic);
//! the rows below it are the cases the grid does not name.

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

fn outcome(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    entry.call(args, &mut NoHost, &mut env)
}

/// The result as the peer writes it: float bits in hex (`nan` for any NaN), an
/// Int in decimal, `E:number`, `E:overflow` or `E:range`.
fn call(key: &str, args: &[Value]) -> String {
    match outcome(key, args) {
        Outcome::Done(value) => match (value.as_float(), value.as_int()) {
            (Some(x), _) if x.is_nan() => "nan".to_string(),
            (Some(x), _) => format!("{:016x}", x.to_bits()),
            (_, Some(n)) => n.to_string(),
            _ => value.as_str().unwrap().to_string(),
        },
        Outcome::FailAt(code, _) | Outcome::FailAtWithMessage(code, _, _) => match code.as_str() {
            "RUNTIME-INVALID-NUMBER" => "E:number",
            "RUNTIME-INTEGER-OVERFLOW" => "E:overflow",
            "RUNTIME-INVALID-RANGE" => "E:range",
            other => panic!("{other}"),
        }
        .to_string(),
        other => panic!("{other:?}"),
    }
}

fn float(hex: &str) -> Value {
    let bits = u64::from_str_radix(hex, 16).unwrap();
    Value::float(f64::from_bits(bits))
}

fn grid_value(token: &str) -> Value {
    if token == "nan" {
        Value::float(f64::NAN)
    } else {
        float(token)
    }
}

#[test]
fn the_grid_agrees_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/float.tsv");
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let grid: Vec<&str> = lines
        .next()
        .unwrap()
        .strip_prefix("# grid ")
        .unwrap()
        .split(' ')
        .collect();
    let ints: Vec<i64> = lines
        .next()
        .unwrap()
        .strip_prefix("# ints ")
        .unwrap()
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!((grid.len(), ints.len()), (17, 8));
    let mut rows = 0;
    for line in lines.filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (op, first, second, results) = (f[0], f[1], f[2], &f[3..]);
        match op {
            "from_int" => {
                for (n, expected) in ints.iter().zip(results) {
                    assert_eq!(
                        call("Float.from_int", &[Value::int(*n)]),
                        *expected,
                        "from_int {n}"
                    );
                }
            }
            "sqrt_of" => {
                assert_eq!(
                    call("Math.sqrt", &[float(first)]),
                    results[0],
                    "sqrt {first}"
                );
            }
            "clamp" => {
                for (x, expected) in grid.iter().zip(results) {
                    let args = [grid_value(x), grid_value(first), grid_value(second)];
                    assert_eq!(
                        call("Float.clamp", &args),
                        *expected,
                        "clamp {x} {first} {second}"
                    );
                }
            }
            _ => {
                let key = if op == "sqrt" {
                    "Math.sqrt".to_string()
                } else {
                    format!("Float.{op}")
                };
                assert_eq!(results.len(), grid.len(), "{line}");
                for (x, expected) in grid.iter().zip(results) {
                    assert_eq!(call(&key, &[grid_value(x)]), *expected, "{key} {x}");
                }
            }
        }
        rows += 1;
    }
    assert_eq!(rows, 6 + 1 + 25 + 50);
}

/// What the grid does not name: `clamp` keeps a `-0.0` that is not below the
/// bound, the largest Int below 2^63, and the text.
#[test]
fn the_edges_the_grid_does_not_name() {
    let f = Value::float;
    let rows: Vec<(&str, Vec<Value>, &str)> = vec![
        (
            "Float.clamp",
            vec![f(-0.0), f(0.0), f(1.0)],
            "8000000000000000",
        ),
        (
            "Float.clamp",
            vec![f(5.0), f(0.0), f(0.0)],
            "0000000000000000",
        ),
        (
            "Float.to_int!",
            vec![f(9_223_372_036_854_774_784.0)],
            "9223372036854774784",
        ),
        (
            "String.from_int",
            vec![Value::int(i64::MIN)],
            "-9223372036854775808",
        ),
        ("String.from_float", vec![f(-0.0)], "-0.0"),
        ("String.from_float", vec![f(f64::NAN)], "+nan.0"),
    ];
    for (key, args, expected) in rows {
        assert_eq!(call(key, &args), expected, "{key}");
    }
}

#[test]
fn a_wrong_kind_is_an_internal_error() {
    let rows = [
        ("Float.abs", vec![Value::int(1)]),
        (
            "Float.clamp",
            vec![Value::float(1.0), Value::float(0.0), Value::int(2)],
        ),
        ("String.from_int", vec![Value::float(1.0)]),
        ("String.from_float", vec![Value::int(1)]),
    ];
    for (key, args) in rows {
        let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
        match entry.call(
            &args,
            &mut NoHost,
            &mut Env {
                program_name: "",
                stdin: &mut Stdin::default(),
                cursor: &mut micro_value::TextCursor::default(),
            },
        ) {
            Outcome::Fail(code) => assert_eq!(code.as_str(), "RUNTIME-INTERNAL", "{key}"),
            other => panic!("{key}: {other:?}"),
        }
    }
}

#[test]
fn math_exact_cases_agree_with_the_c_vm() {
    let rows = include_str!("../../../../fixtures/builtins/math-exact.tsv");
    for line in rows.lines() {
        let [op, bits, expected] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let key = format!("Math.{op}");
        let args = [float(bits)];
        if expected == "E:number@1" {
            match outcome(&key, &args) {
                Outcome::FailAtWithMessage(code, offset, _) => {
                    assert_eq!(code.as_str(), "RUNTIME-INVALID-NUMBER", "{line}");
                    assert_eq!(offset, 1, "{line}");
                }
                other => panic!("{line}: {other:?}"),
            }
        } else {
            assert_eq!(call(&key, &args), expected, "{line}");
        }
    }
}

#[test]
fn math_peer_cases_are_within_one_ulp() {
    fn ordered(bits: u64) -> u64 {
        if bits >> 63 != 0 {
            bits.wrapping_neg()
        } else {
            bits ^ (1 << 63)
        }
    }

    let ulp_distance = |left, right| ordered(left).abs_diff(ordered(right));
    let smallest = f64::from_bits(1);
    assert_eq!(
        (
            ulp_distance(0.0_f64.to_bits(), (-0.0_f64).to_bits()),
            ulp_distance(smallest.to_bits(), (-smallest).to_bits()),
        ),
        (0, 2),
    );

    let rows = include_str!("../../../../fixtures/builtins/math-peer.tsv");
    for line in rows.lines() {
        let [op, bits, expected] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let key = format!("Math.{op}");
        let actual = call(&key, &[float(bits)]);
        let actual = u64::from_str_radix(&actual, 16).unwrap();
        let expected = u64::from_str_radix(expected, 16).unwrap();
        assert!(
            ulp_distance(actual, expected) <= 1,
            "{line}: got {actual:016x}"
        );
    }
}
