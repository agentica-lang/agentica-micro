#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! The scalar opcodes and the jumps, on whole files built by `common`. A row
//! runs `main` = `STEP; CONST R1; CONST R2; OP R0 R1 R2; RETURN R0` (the op is
//! at pc 3, so its span is 3) and compares what the run gives with the C VM's
//! rule: the value, or the code and span of the failure, then the steps.

mod common;

use common::*;
fn binary(opcode: u16, x: K, y: K) -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        opx(CONST, 2, 1),
        op(opcode, 0, 1, 2),
        op(RETURN, 0, 0, 0),
    ];
    file(
        &[x, y],
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    )
}

fn unary(opcode: u16, x: K) -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        op(opcode, 0, 1, 0),
        op(RETURN, 0, 0, 0),
    ];
    file(
        &[x],
        0,
        &[F {
            params: 0,
            registers: 2,
            code,
        }],
        0,
    )
}

const OVERFLOW: &str = "err RUNTIME-INTEGER-OVERFLOW span=3 steps=1";
const ZERO: &str = "err RUNTIME-DIVISION-BY-ZERO span=3 steps=1";
/// A wrong tag is reported at span 0, whatever the instruction.
const TAG: &str = "err RUNTIME-INTERNAL span=0 steps=1";

fn int(n: i64) -> K {
    K::Int(n)
}

fn check(rows: Vec<(u16, K, K, &str)>) {
    for (opcode, x, y, expected) in rows {
        let name = format!("op {opcode}");
        assert_eq!(run(&binary(opcode, x, y), None), expected, "{name}");
    }
}

#[test]
fn int_arithmetic_checks_overflow_and_zero() {
    const MAX: i64 = i64::MAX;
    const MIN: i64 = i64::MIN;
    check(vec![
        (ADD_I, int(2), int(3), "ok 5 steps=1"),
        (ADD_I, int(MAX), int(MIN), "ok -1 steps=1"),
        (ADD_I, int(MAX), int(1), OVERFLOW),
        (ADD_I, int(MIN), int(-1), OVERFLOW),
        (SUB_I, int(5), int(7), "ok -2 steps=1"),
        (SUB_I, int(MIN), int(1), OVERFLOW),
        (SUB_I, int(0), int(MIN), OVERFLOW),
        (MUL_I, int(-4), int(3), "ok -12 steps=1"),
        (MUL_I, int(0), int(MIN), "ok 0 steps=1"),
        (MUL_I, int(MAX), int(2), OVERFLOW),
        (MUL_I, int(MIN), int(-1), OVERFLOW),
        (DIV_I, int(7), int(2), "ok 3 steps=1"),
        (DIV_I, int(-7), int(2), "ok -3 steps=1"),
        (DIV_I, int(7), int(-2), "ok -3 steps=1"),
        (DIV_I, int(MIN), int(1), "ok -9223372036854775808 steps=1"),
        (DIV_I, int(MIN), int(-1), OVERFLOW),
        (DIV_I, int(1), int(0), ZERO),
        (DIV_I, int(0), int(0), ZERO),
        (MOD_I, int(7), int(2), "ok 1 steps=1"),
        (MOD_I, int(-7), int(2), "ok -1 steps=1"),
        (MOD_I, int(7), int(-2), "ok 1 steps=1"),
        (MOD_I, int(MIN), int(-1), "ok 0 steps=1"),
        (MOD_I, int(5), int(0), ZERO),
    ]);
    let negations = [
        (5, "ok -5 steps=1"),
        (0, "ok 0 steps=1"),
        (-MAX, "ok 9223372036854775807 steps=1"),
        // the unary file has the op at pc 2
        (MIN, "err RUNTIME-INTEGER-OVERFLOW span=2 steps=1"),
    ];
    for (n, expected) in negations {
        assert_eq!(run(&unary(NEG_I, int(n)), None), expected, "{n}");
    }
    assert_eq!(run(&unary(NEG_I, K::Float(1.0)), None), TAG);
}

#[test]
fn int_comparisons_give_bools() {
    check(vec![
        (LT_I, int(1), int(2), "ok true steps=1"),
        (LT_I, int(2), int(2), "ok false steps=1"),
        (LE_I, int(2), int(2), "ok true steps=1"),
        (LE_I, int(3), int(2), "ok false steps=1"),
        (LT_I, int(i64::MIN), int(i64::MAX), "ok true steps=1"),
        (LT_I, int(i64::MAX), int(i64::MIN), "ok false steps=1"),
        (ADD_I, int(1), K::Float(1.0), TAG),
        (LT_I, K::Nil, int(1), TAG),
    ]);
}

#[test]
fn float_arithmetic_follows_ieee_and_a_zero_divisor_fails() {
    let (nan, inf) = (f64::NAN, f64::INFINITY);
    let f = K::Float;
    check(vec![
        (ADD_F, f(0.1), f(0.2), "ok 0.30000000000000004 steps=1"),
        (SUB_F, f(0.5), f(0.25), "ok 0.25 steps=1"),
        (MUL_F, f(f64::MAX), f(2.0), "ok +inf.0 steps=1"),
        (SUB_F, f(inf), f(inf), "ok +nan.0 steps=1"),
        (MUL_F, f(inf), f(0.0), "ok +nan.0 steps=1"),
        (ADD_F, f(-0.0), f(0.0), "ok 0.0 steps=1"),
        (ADD_F, f(-0.0), f(-0.0), "ok -0.0 steps=1"),
        (DIV_F, f(1.0), f(2.0), "ok 0.5 steps=1"),
        (DIV_F, f(1.0), f(0.0), ZERO),
        (DIV_F, f(1.0), f(-0.0), ZERO),
        (DIV_F, f(0.0), f(0.0), ZERO),
        (DIV_F, f(nan), f(0.0), ZERO),
        (DIV_F, int(1), f(0.0), ZERO),
        (DIV_F, f(1.0), f(nan), "ok +nan.0 steps=1"),
        (DIV_F, int(1), f(2.0), TAG),
        (ADD_F, f(1.0), int(1), TAG),
    ]);
    let negations = [
        (0.0, "ok -0.0 steps=1"),
        (-0.0, "ok 0.0 steps=1"),
        (nan, "ok +nan.0 steps=1"),
        (inf, "ok -inf.0 steps=1"),
    ];
    for (x, expected) in negations {
        assert_eq!(run(&unary(NEG_F, f(x)), None), expected, "{x}");
    }
    assert_eq!(run(&unary(NEG_F, int(1)), None), TAG);
}

#[test]
fn float_comparisons_with_nan_zero_and_infinity() {
    let (nan, inf) = (f64::NAN, f64::INFINITY);
    let f = K::Float;
    check(vec![
        (LT_F, f(1.0), f(2.0), "ok true steps=1"),
        (LT_F, f(nan), f(1.0), "ok false steps=1"),
        (LT_F, f(1.0), f(nan), "ok false steps=1"),
        (LE_F, f(nan), f(nan), "ok false steps=1"),
        (LT_F, f(-0.0), f(0.0), "ok false steps=1"),
        (LE_F, f(-0.0), f(0.0), "ok true steps=1"),
        (LT_F, f(-inf), f(inf), "ok true steps=1"),
        (LE_F, f(inf), f(inf), "ok true steps=1"),
        (LT_F, int(1), f(2.0), TAG),
    ]);
}

#[test]
fn not_wants_a_bool() {
    let rows = [
        (K::Bool(true), "ok false steps=1"),
        (K::Bool(false), "ok true steps=1"),
        (int(0), TAG),
        (K::Nil, TAG),
    ];
    for (k, expected) in rows {
        assert_eq!(run(&unary(NOT, k), None), expected);
    }
}

#[test]
fn eq_ne_and_same_across_kinds() {
    let (nan, f) = (f64::NAN, K::Float);
    let s = K::Str;
    let t = "ok true steps=1";
    let n = "ok false steps=1";
    check(vec![
        (EQ, int(1), int(1), t),
        (EQ, int(1), int(2), n),
        (EQ, f(nan), f(nan), n),
        (NE, f(nan), f(nan), t),
        (EQ, f(0.0), f(-0.0), t),
        (EQ, f(1.5), f(1.5), t),
        (EQ, s("ab"), s("ab"), t),
        (EQ, s("ab"), s("abc"), n),
        (NE, s("ab"), s("abc"), t),
        (NE, s("ab"), s("ab"), n),
        (EQ, K::Nil, K::Nil, t),
        (NE, K::Nil, K::Nil, n),
        (EQ, K::Bool(true), K::Bool(true), t),
        (EQ, K::Bool(true), K::Bool(false), n),
        (NE, K::Bool(true), K::Bool(false), t),
        (EQ, int(1), f(1.0), TAG),
        (NE, int(1), f(1.0), TAG),
        (EQ, int(1), s("1"), TAG),
        (EQ, K::Nil, K::Bool(false), TAG),
        (EQ, K::Void, K::Void, TAG),
        (SAME, f(nan), f(nan), t),
        (SAME, f(0.0), f(-0.0), n),
        (SAME, f(nan), f(1.0), n),
        (SAME, f(1.0), f(nan), n),
        (SAME, f(0.0), f(0.0), t),
        (SAME, f(-0.0), f(-0.0), t),
        (SAME, f(1.5), f(2.5), n),
        (SAME, int(1), f(1.0), n),
        (SAME, K::Nil, K::Void, n),
        (SAME, K::Nil, K::Nil, t),
        (SAME, s("ab"), s("ab"), t),
        (SAME, s("ab"), s("ac"), n),
        (SAME, int(1), int(1), t),
        (SAME, K::Void, K::Void, TAG),
    ]);
}

/// `STEP; CONST R1 K0; CONST R0 K1 (10); <jump on R1 to pc 5>; CONST R0 K2
/// (20); RETURN R0`.
fn branch(jump: u16, condition: K) -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        opx(CONST, 0, 1),
        opx(jump, 1, 5),
        opx(CONST, 0, 2),
        op(RETURN, 0, 0, 0),
    ];
    file(
        &[condition, int(10), int(20)],
        0,
        &[F {
            params: 0,
            registers: 2,
            code,
        }],
        0,
    )
}

#[test]
fn conditional_jumps_go_forward_on_their_condition() {
    let rows = [
        (JUMP_IF_FALSE, K::Bool(false), "ok 10 steps=1"),
        (JUMP_IF_FALSE, K::Bool(true), "ok 20 steps=1"),
        (JUMP_IF_TRUE, K::Bool(true), "ok 10 steps=1"),
        (JUMP_IF_TRUE, K::Bool(false), "ok 20 steps=1"),
        (JUMP_IF_FALSE, int(0), TAG),
        (JUMP_IF_TRUE, K::Nil, TAG),
    ];
    for (jump, condition, expected) in rows {
        assert_eq!(run(&branch(jump, condition), None), expected, "{jump}");
    }
}

#[test]
fn a_jump_skips_forward() {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 0, 0),
        opx(JUMP, 0, 4),
        opx(CONST, 0, 1),
        op(RETURN, 0, 0, 0),
    ];
    let bytes = file(
        &[int(1), int(2)],
        0,
        &[F {
            params: 0,
            registers: 1,
            code,
        }],
        0,
    );
    assert_eq!(run(&bytes, None), "ok 1 steps=1");
}

/// A loop that counts R0 up to 5: the head is a `STEP`, so every pass charges.
fn counting_loop() -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 0, 0),
        opx(CONST, 1, 2),
        opx(CONST, 2, 1),
        op(STEP, 1, 0, 0),
        op(LT_I, 3, 0, 1),
        opx(JUMP_IF_FALSE, 3, 9),
        op(ADD_I, 0, 0, 2),
        opx(JUMP, 0, 4),
        op(RETURN, 0, 0, 0),
    ];
    file(
        &[int(0), int(1), int(5)],
        0,
        &[F {
            params: 0,
            registers: 4,
            code,
        }],
        0,
    )
}

#[test]
fn a_backward_jump_loops_and_every_pass_charges_a_step() {
    let bytes = counting_loop();
    assert_eq!(run(&bytes, None), "ok 5 steps=7");
    assert_eq!(run(&bytes, Some(7)), "ok 5 steps=7");
    // the head's third pass has no step left: the run stops at the head
    assert_eq!(
        run(&bytes, Some(3)),
        "err RUNTIME-STEP-LIMIT span=4 steps=3"
    );
}

fn u64k(n: u64) -> K {
    K::UInt64(n)
}

#[test]
fn uint64_arithmetic_and_comparisons() {
    const MID: u64 = 1 << 63;
    const MAX: u64 = u64::MAX;
    check(vec![
        (ADD_U, u64k(0), u64k(0), "ok 0 steps=1"),
        (
            ADD_U,
            u64k(MID),
            u64k(MID - 1),
            "ok 18446744073709551615 steps=1",
        ),
        (ADD_U, u64k(MAX), u64k(1), OVERFLOW),
        (ADD_U, u64k(MID), u64k(MID), OVERFLOW),
        (
            SUB_U,
            u64k(MAX),
            u64k(MID),
            "ok 9223372036854775807 steps=1",
        ),
        (SUB_U, u64k(0), u64k(1), OVERFLOW),
        (SUB_U, u64k(MID - 1), u64k(MID), OVERFLOW),
        (MUL_U, u64k(MID), u64k(1), "ok 9223372036854775808 steps=1"),
        (MUL_U, u64k(0), u64k(MAX), "ok 0 steps=1"),
        (MUL_U, u64k(MID), u64k(2), OVERFLOW),
        (MUL_U, u64k(MAX), u64k(2), OVERFLOW),
        (DIV_U, u64k(MAX), u64k(MID), "ok 1 steps=1"),
        (DIV_U, u64k(1), u64k(0), ZERO),
        (
            MOD_U,
            u64k(MAX),
            u64k(MID),
            "ok 9223372036854775807 steps=1",
        ),
        (MOD_U, u64k(1), u64k(0), ZERO),
        (LT_U, u64k(0), u64k(MID), "ok true steps=1"),
        (LT_U, u64k(MID), u64k(MAX), "ok true steps=1"),
        (LT_U, u64k(MAX), u64k(0), "ok false steps=1"),
        (LE_U, u64k(MID), u64k(MID), "ok true steps=1"),
        (LE_U, u64k(MAX), u64k(MID), "ok false steps=1"),
        (EQ, u64k(MID), u64k(MID), "ok true steps=1"),
        (EQ, u64k(0), u64k(MAX), "ok false steps=1"),
        (NE, u64k(0), u64k(MAX), "ok true steps=1"),
        (SAME, u64k(MAX), u64k(MAX), "ok true steps=1"),
        (SAME, u64k(0), int(0), "ok false steps=1"),
        (ADD_U, u64k(0), int(0), TAG),
        (EQ, u64k(0), int(0), TAG),
    ]);
    let bytes = binary(ADD_U, u64k(MAX), u64k(1));
    let mut vm = micro_vm::Vm::load(&bytes).unwrap();
    let mut host = micro_testkit::FakeHost::new();
    let micro_vm::Exit::Failed(d) =
        micro_vm::run_to_end(&mut vm, &mut host, 10, |_, _| panic!("parked")).unwrap()
    else {
        panic!("expected failure");
    };
    assert_eq!(d.code, micro_vm::Code::RuntimeIntegerOverflow);
    assert!(
        vm.diagnostic_json(&d)
            .contains("UInt64 result is outside 0 to 18446744073709551615")
    );
}
