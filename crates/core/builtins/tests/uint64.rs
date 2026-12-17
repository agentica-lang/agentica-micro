#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `UInt64.*`, `Int.*uint64*`, `Float.*bits64`, sorting, maps and JSON on UInt64 edges.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_value::{List, Map, TextCursor, Value};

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

fn run(key: &str, args: &[Value]) -> String {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
    let mut host = NoHost;
    let mut stdin = Stdin::default();
    let mut cursor = TextCursor::default();
    let mut env = Env {
        program_name: "t",
        stdin: &mut stdin,
        cursor: &mut cursor,
    };
    match entry.call(args, &mut host, &mut env) {
        Outcome::Done(value) => {
            let mut out = String::new();
            value.write_debug(&mut out).unwrap();
            out
        }
        Outcome::ErrorResult(kind, value) => {
            let mut out = String::new();
            value.write_text(&mut out).unwrap();
            format!("error {kind} {out}")
        }
        Outcome::FailAtWithMessage(code, span, msg) => format!("fail {code} +{span} {msg}"),
        Outcome::FailAtWithText(code, span, msg) => format!("fail {code} +{span} {msg}"),
        Outcome::FailAt(code, span) => format!("fail {code} +{span}"),
        Outcome::Fail(code) => format!("fail {code}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn uint64_builtins_and_edges() {
    let u = Value::uint64;
    let i = Value::int;
    const MID: u64 = 1 << 63;
    const MAX: u64 = u64::MAX;

    let rows: &[(&str, &[Value], &str)] = &[
        ("UInt64.shift_left", &[u(1), i(63)], "9223372036854775808"),
        ("UInt64.shift_left", &[u(1), i(64)], "0"),
        (
            "UInt64.shift_left",
            &[u(1), i(-1)],
            "fail RUNTIME-INVALID-COUNT +2 shift count must be nonnegative",
        ),
        ("UInt64.shift_right", &[u(MAX), i(63)], "1"),
        ("UInt64.shift_right", &[u(MAX), i(64)], "0"),
        (
            "UInt64.shift_right",
            &[u(MAX), i(-1)],
            "fail RUNTIME-INVALID-COUNT +2 shift count must be nonnegative",
        ),
        ("UInt64.to_int!", &[u(0)], "0"),
        ("UInt64.to_int!", &[u(MID - 1)], "9223372036854775807"),
        (
            "UInt64.to_int!",
            &[u(MID)],
            "fail RUNTIME-INTEGER-OVERFLOW +0 9223372036854775808 is outside Int, -9223372036854775808 to 9223372036854775807",
        ),
        (
            "UInt64.to_int!",
            &[u(MAX)],
            "fail RUNTIME-INTEGER-OVERFLOW +0 18446744073709551615 is outside Int, -9223372036854775808 to 9223372036854775807",
        ),
        (
            "UInt64.to_int",
            &[u(MID)],
            "error number.range 9223372036854775808 is outside Int, -9223372036854775808 to 9223372036854775807",
        ),
        ("Int.to_uint64!", &[i(0)], "0"),
        (
            "Int.to_uint64!",
            &[i(-1)],
            "fail RUNTIME-INTEGER-OVERFLOW +0 -1 is outside UInt64, 0 to 18446744073709551615",
        ),
        (
            "Int.to_uint64",
            &[i(-1)],
            "error number.range -1 is outside UInt64, 0 to 18446744073709551615",
        ),
        ("Int.wrap_uint64", &[i(-1)], "18446744073709551615"),
        ("UInt64.from_narrow", &[i(0)], "0"),
        (
            "UInt64.from_narrow",
            &[i(i64::from(u32::MAX))],
            "4294967295",
        ),
        ("UInt64.to_float", &[u(MID)], "9223372036854776000.0"),
        ("UInt64.bit_not", &[u(0)], "18446744073709551615"),
        ("UInt64.wrapping_add", &[u(MAX), u(1)], "0"),
        ("UInt64.wrapping_sub", &[u(0), u(1)], "18446744073709551615"),
        ("UInt64.wrapping_mul", &[u(MID), u(2)], "0"),
        (
            "Float.to_bits64",
            &[Value::float(f64::NAN)],
            "9221120237041090560",
        ),
        ("Float.from_bits64", &[u(0x7ff8_0000_0000_0001)], "+nan.0"),
        ("JSON.encode", &[u(MAX)], "\"18446744073709551615\""),
    ];

    for (key, args, want) in rows {
        assert_eq!(run(key, args), *want, "{key}");
    }

    let list =
        Value::try_list(List::try_build(3, [u(MAX), u(0), u(MID)].into_iter()).unwrap()).unwrap();
    assert_eq!(
        run("List.sort", &[list]),
        "[0, 9223372036854775808, 18446744073709551615]"
    );

    let map = Map::new()
        .try_put(u(MAX), i(1))
        .unwrap()
        .try_put(u(0), i(2))
        .unwrap()
        .try_put(u(MID), i(3))
        .unwrap();
    let mv = Value::try_map(map).unwrap();
    assert_eq!(run("Map.get", &[mv.clone(), u(MID), i(0)]), "3");
    assert_eq!(
        run("Map.keys", &[mv]),
        "[18446744073709551615, 0, 9223372036854775808]"
    );

    let mixed = Map::new()
        .try_put(i(0), i(1))
        .unwrap()
        .try_put(u(0), i(2))
        .unwrap();
    let mixed = Value::try_map(mixed).unwrap();
    assert_eq!(run("Map.get", &[mixed.clone(), i(0), i(9)]), "1");
    assert_eq!(run("Map.get", &[mixed, u(0), i(9)]), "2");
}
