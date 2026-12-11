#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `RANGE` and `RANGE_BOUNDS` on whole files built by `common`: the text of a
//! range, its first and last included values and the empty flag, `EQ`, `NE`
//! and `SAME` on ranges, and a wrong kind of operand.

mod common;

use common::*;

const TAG: &str = "err RUNTIME-INTERNAL span=0 steps=1";

/// Registers 2 and 3 hold `start` and `end`; R5 is the range `..` or `...`.
fn with_range(start: i64, end: i64, exclusive: bool, tail: &[[u16; 4]]) -> String {
    let mut code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 2, 0),
        opx(CONST, 3, 1),
        op(RANGE, 5, 2, u16::from(exclusive)),
    ];
    code.extend_from_slice(tail);
    code.push(op(RETURN, 1, 0, 0));
    let main = F {
        params: 0,
        registers: 10,
        code,
    };
    run(&file(&[K::Int(start), K::Int(end)], 0, &[main], 0), None)
}

const MIN: i64 = i64::MIN;
const MAX: i64 = i64::MAX;

#[test]
fn a_range_prints_with_its_kind() {
    let print = [op(INSPECT, 1, 5, 0)];
    let rows = [
        (1, 3, false, "1..3"),
        (1, 3, true, "1...3"),
        (3, 1, false, "3..1"),
        (MIN, MAX, true, "-9223372036854775808...9223372036854775807"),
    ];
    for (start, end, exclusive, text) in rows {
        let out = with_range(start, end, exclusive, &print);
        assert_eq!(out, format!("ok \"{text}\" steps=1"), "{text}");
    }
}

/// `[R6, R7, R8]` after `RANGE_BOUNDS 6 5`: the first and the last value
/// included, and whether there is one.
#[test]
fn the_bounds_of_a_range() {
    let bounds = [
        op(RANGE_BOUNDS, 6, 5, 0),
        op(LIST, 1, 6, 3),
        op(INSPECT, 1, 1, 0),
    ];
    let rows = [
        (1, 3, false, "[1, 3, true]"),
        (1, 3, true, "[1, 2, true]"),
        (3, 3, false, "[3, 3, true]"),
        (3, 3, true, "[3, 3, false]"),
        (3, 1, false, "[3, 1, false]"),
        (
            MIN,
            MIN,
            false,
            "[-9223372036854775808, -9223372036854775808, true]",
        ),
        (
            MIN,
            MIN,
            true,
            "[-9223372036854775808, -9223372036854775808, false]",
        ),
        (
            MIN,
            MAX,
            true,
            "[-9223372036854775808, 9223372036854775806, true]",
        ),
        (
            MAX,
            MAX,
            false,
            "[9223372036854775807, 9223372036854775807, true]",
        ),
        (0, MIN, true, "[0, -9223372036854775808, false]"),
    ];
    for (start, end, exclusive, text) in rows {
        let out = with_range(start, end, exclusive, &bounds);
        assert_eq!(
            out,
            format!("ok \"{text}\" steps=1"),
            "{start} {end} {exclusive}"
        );
    }
}

/// `R1 = op(range, other)` where the other is the range `1..3` or `1...3`
/// (`other_exclusive`), or the Int `1`.
fn compare(opcode: u16, exclusive: bool, other_exclusive: Option<bool>) -> String {
    let second = match other_exclusive {
        Some(kind) => op(RANGE, 6, 2, u16::from(kind)),
        None => opx(CONST, 6, 0),
    };
    with_range(1, 3, exclusive, &[second, op(opcode, 1, 5, 6)])
}

/// `opcode` on the ranges `1..3` and `2..3`: the same end and kind, not the
/// same start.
fn compare_starts(opcode: u16) -> String {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 2, 0),
        opx(CONST, 3, 1),
        op(RANGE, 5, 2, 0),
        opx(CONST, 7, 2),
        opx(CONST, 8, 1),
        op(RANGE, 6, 7, 0),
        op(opcode, 1, 5, 6),
        op(RETURN, 1, 0, 0),
    ];
    let main = F {
        params: 0,
        registers: 10,
        code,
    };
    run(
        &file(&[K::Int(1), K::Int(3), K::Int(2)], 0, &[main], 0),
        None,
    )
}

#[test]
fn ranges_with_another_start_differ() {
    for (opcode, expected) in [(EQ, false), (NE, true), (SAME, false)] {
        assert_eq!(compare_starts(opcode), format!("ok {expected} steps=1"));
    }
}

#[test]
fn ranges_compare_by_ends_and_kind() {
    let yes = "ok true steps=1";
    let no = "ok false steps=1";
    let rows = [
        (EQ, false, Some(false), yes),
        (EQ, false, Some(true), no),
        (EQ, true, Some(true), yes),
        (NE, false, Some(true), yes),
        (NE, true, Some(true), no),
        (SAME, false, Some(false), yes),
        (SAME, false, Some(true), no),
        (SAME, false, None, no),
    ];
    for (opcode, exclusive, other, expected) in rows {
        assert_eq!(
            compare(opcode, exclusive, other),
            expected,
            "{opcode} {other:?}"
        );
    }
    assert_eq!(compare(EQ, false, None), TAG);
}

#[test]
fn a_wrong_operand_is_an_internal_error() {
    let rows = [
        vec![opx(CONST, 6, 0), op(RANGE_BOUNDS, 6, 6, 0)],
        vec![op(RANGE_BOUNDS, 6, 2, 0)],
    ];
    for tail in rows {
        assert_eq!(with_range(1, 3, false, &tail), TAG);
    }
    let mut code = vec![op(STEP, 1, 0, 0), opx(CONST, 2, 0), opx(CONST, 3, 1)];
    code.extend([op(RANGE, 5, 2, 0), op(RETURN, 5, 0, 0)]);
    let main = F {
        params: 0,
        registers: 10,
        code,
    };
    let constants = [K::Int(1), K::Str("x")];
    assert_eq!(run(&file(&constants, 0, &[main], 0), None), TAG);
}
