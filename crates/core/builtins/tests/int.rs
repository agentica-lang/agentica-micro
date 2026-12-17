#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `Int.*` on values, one row per behavior: the result, or the code and the
//! offset of the span it fails at (`numbers.c`: an argument error is reported
//! at the argument, two spans after the call). Edges: `i64::MIN`, `i64::MAX`,
//! counts of 64 and more, a count that does not fit 32 bits.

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

#[derive(Debug, PartialEq)]
enum Seen {
    Int(i64),
    At(&'static str, u32),
    Wrong,
}

const MIN: i64 = i64::MIN;
const MAX: i64 = i64::MAX;
const OVERFLOW: Seen = Seen::At("RUNTIME-INTEGER-OVERFLOW", 0);
const COUNT: Seen = Seen::At("RUNTIME-INVALID-COUNT", 2);
const RANGE: Seen = Seen::At("RUNTIME-INVALID-RANGE", 0);

fn call(key: &str, args: &[Value]) -> Seen {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    match entry.call(args, &mut NoHost, &mut env) {
        Outcome::Done(value) => Seen::Int(value.as_int().unwrap()),
        Outcome::FailAt(code, at)
        | Outcome::FailAtWithMessage(code, at, _)
        | Outcome::FailAtWithText(code, at, _) => Seen::At(code.as_str(), at),
        Outcome::Fail(code) => {
            assert_eq!(code.as_str(), "RUNTIME-INTERNAL");
            Seen::Wrong
        }
        Outcome::Exit(_)
        | Outcome::Wait
        | Outcome::Start(_)
        | Outcome::Optional(_)
        | Outcome::ErrorResult(..)
        | Outcome::ErrorResultWithDetails(..) => {
            panic!("{key} exited or waited")
        }
    }
}

fn ints(key: &str, args: &[i64]) -> Seen {
    let values: Vec<Value> = args.iter().map(|n| Value::int(*n)).collect();
    call(key, &values)
}

/// What the grid does not reach: exponents between the grid points, counts
/// that do not fit 32 bits, a Euclid that ends on a power of two, the offsets
/// of the argument errors.
#[test]
fn the_edges_between_the_grid_points() {
    let rows: Vec<(&str, Vec<i64>, Seen)> = vec![
        ("Int.abs", vec![-5], Seen::Int(5)),
        ("Int.pow", vec![2, 62], Seen::Int(1 << 62)),
        ("Int.pow", vec![2, 63], OVERFLOW),
        ("Int.pow", vec![-2, 63], Seen::Int(MIN)),
        ("Int.pow", vec![-2, 64], OVERFLOW),
        ("Int.pow", vec![3, 39], Seen::Int(4_052_555_153_018_976_267)),
        ("Int.pow", vec![3, 40], OVERFLOW),
        ("Int.pow", vec![-1, MAX - 1], Seen::Int(1)),
        ("Int.pow", vec![7, -1], COUNT),
        ("Int.gcd", vec![12, 18], Seen::Int(6)),
        ("Int.gcd", vec![-12, 18], Seen::Int(6)),
        ("Int.gcd", vec![MIN, 2], Seen::Int(2)),
        ("Int.gcd", vec![MIN, 3], Seen::Int(1)),
        ("Int.gcd", vec![MIN, MIN], OVERFLOW),
        ("Int.clamp", vec![5, 3, 3], Seen::Int(3)),
        ("Int.clamp", vec![5, 3, 1], RANGE),
        ("Int.shift_left", vec![3, 62], Seen::Int(-(1 << 62))),
        ("Int.shift_left", vec![1, -1], COUNT),
        ("Int.shift_right", vec![-8, 1], Seen::Int(-4)),
        ("Int.shift_right", vec![8, -1], COUNT),
        ("Int.shift_right_unsigned", vec![-8, 1], Seen::Int(MAX - 3)),
        ("Int.shift_right_unsigned", vec![8, MIN], COUNT),
        ("Int.shift_left", vec![1, 1 << 32], Seen::Int(0)),
        ("Int.shift_right", vec![-8, 1 << 32], Seen::Int(-1)),
        ("Int.shift_right", vec![8, 1 << 32], Seen::Int(0)),
        (
            "Int.shift_right_unsigned",
            vec![-8, (1 << 32) + 1],
            Seen::Int(0),
        ),
        ("Int.pow", vec![64, 10], Seen::Int(1 << 60)),
        ("Int.pow", vec![64, 11], OVERFLOW),
        ("Int.pow", vec![63, 10], Seen::Int(984_930_291_881_790_849)),
        ("Int.pow", vec![63, 11], OVERFLOW),
    ];
    for (key, args, expected) in rows {
        assert_eq!(ints(key, &args), expected, "{key} {args:?}");
    }
}

#[test]
fn a_wrong_kind_is_an_internal_error() {
    let rows = [
        ("Int.abs", vec![Value::float(1.0)]),
        (
            "Int.pow",
            vec![Value::int(1), Value::try_string("x").unwrap()],
        ),
        (
            "Int.clamp",
            vec![Value::int(1), Value::int(2), Value::nil()],
        ),
        ("Int.bit_not", vec![Value::bool(true)]),
    ];
    for (key, args) in rows {
        assert_eq!(call(key, &args), Seen::Wrong, "{key}");
    }
}

fn peer_text(seen: Seen) -> String {
    match seen {
        Seen::Int(n) => n.to_string(),
        Seen::At("RUNTIME-INTEGER-OVERFLOW", _) => "E:overflow".to_string(),
        Seen::At("RUNTIME-INVALID-COUNT", _) => "E:count".to_string(),
        Seen::At("RUNTIME-INVALID-RANGE", _) => "E:range".to_string(),
        other => panic!("{other:?}"),
    }
}

/// `fixtures/builtins/int.tsv` is written by `int_peer.py` from Python integers
/// and is the model of the whole grid (`MIN`, `-1`, `0`, `1`, `63`, `64`, `MAX`)
/// for every entry.
#[test]
fn the_grid_agrees_with_the_python_peer() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/builtins/int.tsv");
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let grid: Vec<i64> = lines
        .next()
        .unwrap()
        .strip_prefix("# grid ")
        .unwrap()
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!(grid, [MIN, -1, 0, 1, 63, 64, MAX]);
    let mut rows = 0;
    for line in lines.filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let key = format!("Int.{}", f[0]);
        let fixed: Vec<i64> = f[1..3].iter().filter_map(|n| n.parse().ok()).collect();
        assert_eq!(f.len(), 3 + grid.len(), "{line}");
        for (last, expected) in grid.iter().zip(&f[3..]) {
            let args: Vec<i64> = match (f[0], fixed.as_slice()) {
                ("abs" | "bit_not", []) => vec![*last],
                ("clamp", [low, high]) => vec![*last, *low, *high],
                (_, [first]) => vec![*first, *last],
                _ => panic!("{line}"),
            };
            assert_eq!(peer_text(ints(&key, &args)), *expected, "{key} {args:?}");
        }
        rows += 1;
    }
    assert_eq!(rows, 2 + 8 * 7 + 7 * 7);
}
