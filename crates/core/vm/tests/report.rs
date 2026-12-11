#![allow(clippy::unwrap_used, clippy::panic)]
//! The `--json` line of a failed run, as the C VM prints it (`vm/diag.c`):
//! the keys in the order code, file, message, range, and the message of the
//! code. The builder's one source is `m`, and every span is 1:1 to 1:1.

mod common;

use common::*;
use micro_testkit::FakeHost;
use micro_vm::{Exit, Run, Status, Vm};

fn line_of(bytes: &[u8], limit: Option<u64>) -> String {
    let mut vm = Vm::load(bytes).unwrap();
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let mut host = FakeHost::new();
    loop {
        match vm.run(&mut host, 2000) {
            Status::Yielded => {}
            Status::Finished(Exit::Failed(d)) => return vm.diagnostic_json(&d),
            other => panic!("{other:?}"),
        }
    }
}

fn divide(x: i64, y: i64) -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        opx(CONST, 2, 1),
        op(DIV_I, 0, 1, 2),
        op(RETURN, 0, 0, 0),
    ];
    file(
        &[K::Int(x), K::Int(y)],
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    )
}

fn two_steps() -> Vec<u8> {
    let code = vec![op(STEP, 1, 0, 0), op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)];
    file(
        &[],
        0,
        &[F {
            params: 0,
            registers: 1,
            code,
        }],
        0,
    )
}

fn recursion() -> Vec<u8> {
    let f = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(CALL, 0, 0), op(RETURN, 0, 0, 0)],
    };
    file(&[], 0, &[f], 0)
}

fn unsupported_builtin() -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CALL_BUILTIN, 0, 0),
        op(RETURN, 0, 0, 0),
    ];
    let f = F {
        params: 0,
        registers: 1,
        code,
    };
    file_with(&[("Bytes.new", 1)], &[], 0, &[f], 0)
}

fn json(code: &str, message: &str) -> String {
    format!(
        "{{\"code\":\"{code}\",\"file\":\"m\",\"message\":\"{message}\",\"range\":{{\"end\":{{\"column\":1,\"line\":1}},\"start\":{{\"column\":1,\"line\":1}}}}}}\n"
    )
}

#[test]
fn a_failure_is_one_json_line_with_the_message_of_its_code() {
    let rows = [
        (
            line_of(&divide(1, 0), None),
            json("RUNTIME-DIVISION-BY-ZERO", "division by zero"),
        ),
        (
            line_of(&divide(i64::MIN, -1), None),
            json(
                "RUNTIME-INTEGER-OVERFLOW",
                "Int result is outside the 64-bit range",
            ),
        ),
        (
            line_of(&two_steps(), Some(1)),
            json("RUNTIME-STEP-LIMIT", "execution step budget exhausted"),
        ),
        (
            line_of(&recursion(), None),
            json("RUNTIME-STACK-OVERFLOW", "call depth limit exceeded"),
        ),
        (
            line_of(&unsupported_builtin(), None),
            json(
                "RUNTIME-UNSUPPORTED-BUILTIN",
                "Bytes.new/1 is not in this VM's profile",
            ),
        ),
    ];
    for (seen, expected) in rows {
        assert_eq!(seen, expected);
    }
}
