#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! `MAP` and `MAP_GET` on whole files built by `common`: the order and the
//! text of the map, a repeated key, a key that is not in, a key of another
//! kind and an operand of the wrong kind.

mod common;

use common::*;

const TAG: &str = "err RUNTIME-INTERNAL span=0 steps=1";

/// The constants are the keys and values in order; `emit` loads constant `k`
/// in register `3 + k`, `MAP` takes the first `pairs` pairs from R3, and the
/// rest of the program is `tail`, which ends by returning R1.
fn program(constants: &[K], pairs: u16, tail: &[[u16; 4]]) -> String {
    let mut code = vec![op(STEP, 1, 0, 0)];
    for k in 0..constants.len() {
        code.push(opx(
            CONST,
            3 + u16::try_from(k).unwrap(),
            u32::try_from(k).unwrap(),
        ));
    }
    code.push(op(MAP, 1, 3, pairs));
    code.extend_from_slice(tail);
    code.push(op(RETURN, 1, 0, 0));
    let main = F {
        params: 0,
        registers: 16,
        code,
    };
    run(&file(constants, 0, &[main], 0), None)
}

fn pairs(items: &[(i64, &'static str)]) -> Vec<K> {
    items
        .iter()
        .flat_map(|(k, v)| [K::Int(*k), K::Str(v)])
        .collect()
}

#[test]
fn a_map_keeps_the_order_of_first_insertion() {
    let rows: [(&[(i64, &'static str)], &str); 4] = [
        (&[], "{}"),
        (&[(2, "b"), (1, "a")], "{2: \\\"b\\\", 1: \\\"a\\\"}"),
        (
            &[(1, "a"), (2, "b"), (1, "c")],
            "{1: \\\"c\\\", 2: \\\"b\\\"}",
        ),
        (&[(5, "x"), (5, "y"), (5, "z")], "{5: \\\"z\\\"}"),
    ];
    for (items, text) in rows {
        let constants = pairs(items);
        let n = u16::try_from(items.len()).unwrap();
        let tail = [op(INSPECT, 1, 1, 0)];
        let out = program(&constants, n, &tail);
        assert_eq!(out, format!("ok \"{text}\" steps=1"), "{items:?}");
    }
}

/// A map literal with Bytes keys: a repeated key keeps its first place and
/// takes the last value, and a read finds a key by its bytes.
#[test]
fn a_map_literal_takes_bytes_keys() {
    let constants = [
        K::Bytes(b"ab"),
        K::Str("x"),
        K::Bytes(b"cd"),
        K::Str("y"),
        K::Bytes(b"ab"),
        K::Str("z"),
        K::Bytes(b"cd"),
    ];
    let inspect = program(&constants, 3, &[op(INSPECT, 1, 1, 0)]);
    // As the C VM of the pin prints `{"ab".bytes: "x", "cd".bytes: "y",
    // "ab".bytes: "z"}.inspect`.
    let text = r#"{<Bytes 2 6162>: \"z\", <Bytes 2 6364>: \"y\"}"#;
    assert_eq!(inspect, format!("ok \"{text}\" steps=1"));
    let read = program(&constants, 3, &[op(MAP_GET, 1, 1, 9)]);
    assert_eq!(read, "ok \"y\" steps=1");
}

/// `MAP_GET R1 R1 R2`: the key is constant 2 in a map of constants 0 and 1.
fn get(key: K) -> String {
    let constants = vec![K::Int(1), K::Str("one"), key];
    let tail = [op(MAP_GET, 1, 1, 5)];
    program(&constants, 1, &tail)
}

#[test]
fn map_get_reads_a_key_or_fails_at_its_span() {
    assert_eq!(get(K::Int(1)), "ok \"one\" steps=1");
    let missing = "err RUNTIME-KEY-NOT-FOUND span=5 steps=1";
    assert_eq!(get(K::Int(2)), missing);
    assert_eq!(get(K::Str("1")), missing);
    assert_eq!(get(K::Int(i64::MIN)), missing);
    assert_eq!(get(K::Float(1.0)), TAG);
}

#[test]
fn a_key_that_is_no_key_and_a_wrong_operand_are_internal_errors() {
    let float_key = [K::Float(1.0), K::Int(1)];
    assert_eq!(program(&float_key, 1, &[]), TAG);
    let not_a_map = [K::Int(1), K::Int(2), K::Int(3)];
    assert_eq!(program(&not_a_map, 0, &[op(MAP_GET, 1, 3, 4)]), TAG);
}
