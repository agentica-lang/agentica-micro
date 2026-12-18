#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! The `--json` line of a failed run, as the C VM prints it (`vm/diag.c`):
//! the keys in the order code, file, message, range, and the message of the
//! code. The builder's one source is `m`, and every span is 1:1 to 1:1.

mod common;

use common::*;
use micro_testkit::FakeHost;
use micro_vm::{Code, Diagnostic, Exit, LoadError, Run, Span, Status, Vm};

fn line_of(bytes: &[u8], limit: Option<u64>) -> String {
    let mut vm = Vm::load(bytes).unwrap();
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let mut host = FakeHost::new();
    loop {
        match vm.run(&mut host, 2000) {
            Status::Yielded => {}
            Status::Finished(Exit::Failed(d)) => return vm.diagnostic_json(&d).into_owned(),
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

fn unsupported_builtin(name: &str, arity: u32) -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CALL_BUILTIN, 0, 0),
        op(RETURN, 0, 0, 0),
    ];
    let f = F {
        params: 0,
        registers: arity,
        code,
    };
    file_with(&[(name, arity)], &[], 0, &[f], 0)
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
            json("RUNTIME-STACK-OVERFLOW", "call depth limit exceeded").replace(
                "}\n",
                concat!(r#","stack":[{"column":1,"file":"m","function":"f0","line":1,"repeat":10000}]}"#, "\n"),
            ),
        ),
        (
            line_of(&unsupported_builtin("Bytes.incomplete_utf8_length", 1), None),
            json(
                "RUNTIME-UNSUPPORTED-BUILTIN",
                "Bytes.incomplete_utf8_length/1 is not in this VM's profile",
            ),
        ),
    ];
    for (seen, expected) in rows {
        assert_eq!(seen, expected);
    }
}

#[cfg(not(feature = "http"))]
#[test]
fn http_and_codecs_are_refused_with_the_feature_off() {
    for (name, arity) in [("HttpWire.read_response", 4), ("Bytes.decode", 2)] {
        assert_eq!(
            line_of(&unsupported_builtin(name, arity), None),
            json(
                "RUNTIME-UNSUPPORTED-BUILTIN",
                &format!("{name}/{arity} is not in this VM's profile")
            ),
        );
    }
}

fn diagnostic_file(source: &str, span: [u32; 5]) -> Vec<u8> {
    let bytes = include_bytes!("../../../../fixtures/conformance/division-by-zero.agcb");
    let original = include_str!("../../../../fixtures/conformance/division-by-zero.agc");
    let start = bytes
        .windows(original.len())
        .position(|window| window == original.as_bytes())
        .unwrap();
    let spans = bytes.get(start.saturating_add(original.len())..).unwrap();
    let (count, records) = spans.split_first_chunk().unwrap();
    let count = u32::from_le_bytes(*count);
    let mut patched = bytes.get(..start.saturating_sub(4)).unwrap().to_vec();
    patched.extend(u32::try_from(source.len()).unwrap().to_le_bytes());
    patched.extend_from_slice(source.as_bytes());
    patched.extend(count.to_le_bytes());
    for _ in 0..count {
        patched.extend(span.into_iter().flat_map(u32::to_le_bytes));
    }
    let records_size = usize::try_from(count).unwrap().saturating_mul(20);
    patched.extend_from_slice(records.get(records_size..).unwrap());
    patched
}

#[test]
fn plain_diagnostics_mark_source_columns_as_the_c_vm_does() {
    let rows = [
        (
            "\té界 abc\n",
            [0, 1, 5, 1, 7],
            "division-by-zero.agc:1:5 error[RUNTIME-DIVISION-BY-ZERO]\ndivision by zero\n\n1 | \té界 abc\n  | \t   ^^\n",
        ),
        (
            "abcde\nxy\n",
            [0, 1, 3, 2, 2],
            "division-by-zero.agc:1:3 error[RUNTIME-DIVISION-BY-ZERO]\ndivision by zero\n\n1 | abcde\n  |   ^^^\n",
        ),
        (
            "abc\n",
            [0, 1, 4, 1, 4],
            "division-by-zero.agc:1:4 error[RUNTIME-DIVISION-BY-ZERO]\ndivision by zero\n\n1 | abc\n  |    ^\n",
        ),
    ];
    let diagnostic = Diagnostic::new(Code::RuntimeDivisionByZero);
    for (source, span, expected) in rows {
        let bytes = diagnostic_file(source, span);
        let vm = Vm::load(&bytes).unwrap();
        assert_eq!(vm.diagnostic_text(&diagnostic.at(Span(0))), expected);
        assert_eq!(vm.diagnostic_text(&diagnostic), expected);
        assert_eq!(
            vm.diagnostic_text(&diagnostic.at(Span(u32::MAX))),
            ":0:0 error[RUNTIME-DIVISION-BY-ZERO]\ndivision by zero\n\n0 | \n  | ^\n",
        );
    }

    for (span, expected) in [
        ([1, 1, 1, 1, 1], LoadError::SpanSource),
        ([0, 3, 1, 3, 1], LoadError::SpanPosition),
    ] {
        let bytes = diagnostic_file("abc\n", span);
        assert_eq!(Vm::load(&bytes).err(), Some(expected));
    }
}
