#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `CONCAT`, `TO_TEXT`, `INSPECT` and the builtin calls, on whole files built by
//! `common`. Text rows print through `puts` and compare the bytes of stdout.

mod common;

use common::*;
use micro_ports::WriteError;
use micro_testkit::FakeHost;

const PUTS: (&str, u32) = ("puts", 1);
/// A wrong operand and a failed write are `RUNTIME-INTERNAL` at span 0.
const TAG: &str = "err RUNTIME-INTERNAL span=0 steps=1";

/// `main`: R1 = K0; R2 = K1 (when there are two); `OP` on them into R1 (or
/// none); `puts(R1)`; return R0 (nil).
fn print_of(opcode: Option<u16>, constants: Vec<K>) -> Vec<u8> {
    let mut code = vec![op(STEP, 1, 0, 0), opx(CONST, 1, 0)];
    if constants.len() == 2 {
        code.push(opx(CONST, 2, 1));
    }
    if let Some(opcode) = opcode {
        code.push(op(opcode, 1, 1, 2));
    }
    code.push(opx(CALL_BUILTIN, 1, 0));
    code.push(op(RETURN, 0, 0, 0));
    file_with(
        &[PUTS],
        &constants,
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    )
}

fn stdout_of(bytes: &[u8]) -> String {
    let ran = run_on(bytes, None, "", FakeHost::new());
    assert!(ran.line.starts_with("ok nil"), "{}", ran.line);
    assert_eq!(ran.stderr, "");
    ran.stdout
}

fn s(text: &'static str) -> K {
    K::Str(text)
}

#[test]
fn concat_joins_two_strings_and_nothing_else() {
    let rows = [
        (s("ab"), s("cd"), "abcd\n"),
        (s(""), s("x"), "x\n"),
        (s("x"), s(""), "x\n"),
        (
            s("caf\u{e9} "),
            s("\u{65e5}\u{672c}"),
            "caf\u{e9} \u{65e5}\u{672c}\n",
        ),
    ];
    for (x, y, expected) in rows {
        assert_eq!(stdout_of(&print_of(Some(CONCAT), vec![x, y])), expected);
    }
    for (x, y) in [
        (s("a"), K::Int(1)),
        (K::Int(1), s("a")),
        (K::Int(1), K::Int(2)),
    ] {
        let found = run(&print_of(Some(CONCAT), vec![x, y]), None);
        assert_eq!(found, "err RUNTIME-INTERNAL span=0 steps=1");
    }
}

#[test]
fn to_text_prints_every_kind_in_its_text_form() {
    let rows = [
        (K::Int(42), "42"),
        (K::Int(0), "0"),
        (K::Int(i64::MIN), "-9223372036854775808"),
        (K::Int(i64::MAX), "9223372036854775807"),
        (K::Float(2.5), "2.5"),
        (K::Float(-0.0), "-0.0"),
        (K::Float(f64::NAN), "+nan.0"),
        (K::Float(f64::INFINITY), "+inf.0"),
        (K::Float(f64::NEG_INFINITY), "-inf.0"),
        (K::Float(1e21), "1e+21"),
        (K::Float(0.1 + 0.2), "0.30000000000000004"),
        (K::Bool(true), "true"),
        (K::Bool(false), "false"),
        (K::Bytes(b"hi"), "<Bytes 2>"),
        (K::Nil, "nil"),
        (s("a\"b\n"), "a\"b\n"),
    ];
    for (k, expected) in rows {
        let bytes = print_of(Some(TO_TEXT), vec![k]);
        assert_eq!(stdout_of(&bytes), format!("{expected}\n"));
    }
    let found = run(&print_of(Some(TO_TEXT), vec![K::Void]), None);
    assert_eq!(found, "err RUNTIME-INTERNAL span=0 steps=1");
}

#[test]
fn to_text_of_a_string_is_the_string() {
    // the result is the string itself
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        op(TO_TEXT, 2, 1, 0),
        op(RETURN, 2, 0, 0),
    ];
    let bytes = file(
        &[s("x")],
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    );
    assert_eq!(run(&bytes, None), "ok \"x\" steps=1");
}

#[test]
fn inspect_escapes_a_string_and_prints_the_other_kinds() {
    let rows = [
        (s("hi"), "\"hi\""),
        (s(""), "\"\""),
        (s("a\"b\\c"), "\"a\\\"b\\\\c\""),
        (s("\x07"), "\"\\a\""),
        (s("\x08"), "\"\\b\""),
        (s("\t"), "\"\\t\""),
        (s("\n"), "\"\\n\""),
        (s("\x0b"), "\"\\v\""),
        (s("\x0c"), "\"\\f\""),
        (s("\r"), "\"\\r\""),
        (s("\x1b"), "\"\\e\""),
        (s("\x00\x01\x1f\x7f"), "\"\\u0000\\u0001\\u001F\\u007F\""),
        (s("\u{3bb} \u{65e5}"), "\"\u{3bb} \u{65e5}\""),
        (K::Int(-7), "-7"),
        (K::Float(1.5), "1.5"),
        (K::Float(-0.0), "-0.0"),
        (K::Float(f64::NAN), "+nan.0"),
        (K::Bool(false), "false"),
        (K::Nil, "nil"),
    ];
    for (k, expected) in rows {
        let bytes = print_of(Some(INSPECT), vec![k]);
        assert_eq!(stdout_of(&bytes), format!("{expected}\n"));
    }
    let found = run(&print_of(Some(INSPECT), vec![K::Void]), None);
    assert_eq!(found, "err RUNTIME-INTERNAL span=0 steps=1");
    assert_eq!(
        stdout_of(&print_of(Some(INSPECT), vec![K::Bytes(b"hi")])),
        "<Bytes 2 6869>\n"
    );
}

#[test]
fn puts_writes_the_text_form_and_one_newline() {
    let rows = [
        (s("hi"), "hi\n"),
        (s(""), "\n"),
        (s("a\n"), "a\n\n"),
        (K::Int(5), "5\n"),
        (K::Float(2.0), "2.0\n"),
        (K::Nil, "nil\n"),
        (K::Bool(true), "true\n"),
    ];
    for (k, expected) in rows {
        assert_eq!(stdout_of(&print_of(None, vec![k])), expected);
    }
    let found = run(&print_of(None, vec![K::Void]), None);
    assert_eq!(found, "err RUNTIME-INTERNAL span=0 steps=1");
}

/// `main`: for each `(builtin index, constant)`: R1 = K; call the builtin on R1.
fn calls(builtins: &[(&str, u32)], constants: &[K], steps: &[(u32, u32)], ret: u16) -> Vec<u8> {
    let mut code = vec![op(STEP, 1, 0, 0)];
    for (builtin, constant) in steps {
        code.push(opx(CONST, 1, *constant));
        code.push(opx(CALL_BUILTIN, 1, *builtin));
    }
    code.push(op(RETURN, ret, 0, 0));
    file_with(
        builtins,
        constants,
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    )
}

#[test]
fn print_and_warn_write_to_their_own_stream() {
    let builtins = [("IO.print", 1), ("IO.warn", 1), ("puts", 1)];
    let constants = [s("ab"), s("cd"), s("e")];
    let bytes = calls(&builtins, &constants, &[(0, 0), (0, 1), (1, 2), (2, 2)], 0);
    let ran = run_on(&bytes, None, "", FakeHost::new());
    assert_eq!(ran.stdout, "abcde\n");
    assert_eq!(ran.stderr, "e\n");
}

#[test]
fn inspect_prints_the_debug_form_and_returns_its_argument() {
    let bytes = calls(&[("IO.inspect", 1)], &[s("a\tb")], &[(0, 0)], 1);
    let ran = run_on(&bytes, None, "", FakeHost::new());
    assert_eq!(ran.stdout, "\"a\\tb\"\n");
    assert_eq!(ran.line, "ok \"a\\tb\" steps=1");
}

#[test]
fn flush_and_program_name() {
    use micro_testkit::Counting;
    use micro_value::Value;
    use micro_vm::{Code, Exit, Run, Status, TURN_STEPS, Vm};

    let builtins = [("IO.flush", 0), ("System.program_name", 0)];
    // flush leaves a Void in R1; the name goes to R2 through a second window
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CALL_BUILTIN, 1, 0),
        opx(CALL_BUILTIN, 2, 1),
        op(RETURN, 2, 0, 0),
    ];
    let bytes = file_with(
        &builtins,
        &[],
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    );
    assert_eq!(
        run_on(&bytes, None, "prog", FakeHost::new()).line,
        "ok \"prog\" steps=1"
    );
    assert_eq!(run(&bytes, None), "ok \"\" steps=1");

    let mut vm = Vm::load(&bytes).unwrap();
    vm.set_program_name("prog").unwrap();
    let failure = Counting::with_limit(0, || vm.set_program_name("a longer name")).unwrap_err();
    assert_eq!(failure.code, Code::RuntimeHeapLimit);
    let mut host = FakeHost::new();
    assert_eq!(
        vm.run(&mut host, TURN_STEPS),
        Status::Finished(Exit::Code(0))
    );
    assert_eq!(host.flushes, 1);
    assert_eq!(vm.result().and_then(Value::as_str), Some("prog"));
}

#[test]
fn exit_ends_the_run_with_its_raw_code() {
    let rows = [3, 1, 255, 256, 0, -1, i64::MIN, i64::MAX];
    for n in rows {
        let expected = format!("exit {n}");
        let builtins = [("System.exit", 1), ("puts", 1)];
        let bytes = calls(
            &builtins,
            &[K::Int(n), s("not reached")],
            &[(0, 0), (1, 1)],
            0,
        );
        let ran = run_on(&bytes, None, "", FakeHost::new());
        assert_eq!(ran.line, format!("{expected} steps=1"), "{n}");
        assert_eq!(ran.stdout, "");
    }
    let found = run(
        &calls(&[("System.exit", 1)], &[K::Float(1.0)], &[(0, 0)], 0),
        None,
    );
    assert_eq!(found, "err RUNTIME-INTERNAL span=0 steps=1");
}

#[test]
fn an_unknown_pair_is_refused_even_without_a_call() {
    let bytes = calls(&[("puts", 2)], &[], &[], 0);
    assert_eq!(
        micro_vm::Vm::load(&bytes).err().unwrap().code(),
        micro_vm::Code::LoadUnknownBuiltin
    );
}

#[test]
fn a_pair_outside_the_profile_is_refused_at_the_call() {
    for pair in [
        ("Task.unobserved_crash", 0),
        ("Bytes.incomplete_utf8_length", 1),
    ] {
        let bytes = calls(&[pair], &[s("x")], &[(0, 0)], 0);
        assert_eq!(
            run(&bytes, None),
            "err RUNTIME-UNSUPPORTED-BUILTIN span=2 steps=1",
            "{pair:?}"
        );
    }
}

#[test]
fn a_refused_pair_off_the_path_does_not_stop_the_program() {
    // JUMP over the call
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 0, 0),
        opx(JUMP, 0, 4),
        opx(CALL_BUILTIN, 0, 0),
        op(RETURN, 0, 0, 0),
    ];
    let f = F {
        params: 0,
        registers: 3,
        code,
    };
    let bytes = file_with(
        &[("Bytes.incomplete_utf8_length", 1)],
        &[K::Int(1)],
        0,
        &[f],
        0,
    );
    assert_eq!(run(&bytes, None), "ok 1 steps=1");
}

#[test]
fn a_write_that_fails_ends_the_run() {
    // a reader that is gone ends the run quietly with 141; any other failure
    // is RUNTIME-INTERNAL at span 0; the writes before it stay
    let exit = "exit 141 steps=1";
    let out = |key: &'static str, k: K| calls(&[(key, 1)], &[k], &[(0, 0)], 0);
    let stdout_fails = |n, e| FakeHost::new().with_stdout_fail_after(n, e);
    let stderr_fails = |n, e| FakeHost::new().with_stderr_fail_after(n, e);
    // (file, host, outcome, stdout, stderr)
    let rows = [
        (
            out("puts", s("x")),
            stdout_fails(0, WriteError::Gone),
            exit,
            "",
            "",
        ),
        (
            out("puts", s("x")),
            stdout_fails(1, WriteError::Gone),
            exit,
            "x",
            "",
        ),
        (
            out("puts", s("x")),
            stdout_fails(1, WriteError::Failed),
            TAG,
            "x",
            "",
        ),
        (
            out("puts", s("x")),
            stdout_fails(2, WriteError::Gone),
            "ok nil steps=1",
            "x\n",
            "",
        ),
        (
            out("IO.warn", s("x")),
            stderr_fails(1, WriteError::Gone),
            exit,
            "",
            "x",
        ),
        (
            out("IO.warn", s("x")),
            stderr_fails(1, WriteError::Failed),
            TAG,
            "",
            "x",
        ),
        (
            out("puts", K::Int(5)),
            stdout_fails(0, WriteError::Failed),
            TAG,
            "",
            "",
        ),
        (
            out("puts", K::Int(5)),
            stdout_fails(1, WriteError::Gone),
            "ok nil steps=1",
            "5\n",
            "",
        ),
        (
            out("IO.inspect", s("x")),
            stdout_fails(0, WriteError::Gone),
            exit,
            "",
            "",
        ),
        (
            out("IO.inspect", s("x")),
            stdout_fails(0, WriteError::Failed),
            TAG,
            "",
            "",
        ),
        (
            out("IO.print", s("x")),
            stdout_fails(0, WriteError::Failed),
            TAG,
            "",
            "",
        ),
        (
            out("IO.print", s("x")),
            stdout_fails(1, WriteError::Failed),
            "ok nil steps=1",
            "x",
            "",
        ),
        // an empty text sends no write: the newline is the only one
        (
            out("puts", s("")),
            stdout_fails(1, WriteError::Failed),
            "ok nil steps=1",
            "\n",
            "",
        ),
    ];
    for (bytes, host, line, stdout, stderr) in rows {
        let ran = run_on(&bytes, None, "", host);
        assert_eq!(ran.line, line);
        assert_eq!((ran.stdout.as_str(), ran.stderr.as_str()), (stdout, stderr));
    }
    // the other stream is not affected
    let to_stderr = out("IO.warn", s("x"));
    let ran = run_on(&to_stderr, None, "", stdout_fails(0, WriteError::Gone));
    assert_eq!(ran.stderr, "x\n");
}

#[test]
fn a_void_has_no_text_for_print_warn_and_inspect() {
    for key in ["IO.print", "IO.warn", "IO.inspect"] {
        let bytes = calls(&[(key, 1)], &[K::Void], &[(0, 0)], 0);
        assert_eq!(run(&bytes, None), TAG, "{key}");
    }
}

#[test]
fn flush_returns_void() {
    // R1 = flush(); R2 = nil; R0 = SAME R1 R2 is false: R1 is not a nil
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CALL_BUILTIN, 1, 0),
        opx(CONST, 2, 0),
        op(SAME, 0, 1, 2),
        op(RETURN, 0, 0, 0),
    ];
    let bytes = file_with(
        &[("IO.flush", 0)],
        &[K::Nil],
        0,
        &[F {
            params: 0,
            registers: 3,
            code,
        }],
        0,
    );
    assert_eq!(run(&bytes, None), "ok false steps=1");
}

#[global_allocator]
static COUNTING: micro_testkit::Counting = micro_testkit::Counting;

#[test]
fn text_opcodes_fail_at_the_reservation_boundary() {
    use micro_testkit::Counting;
    use micro_vm::{Code, Exit, Run, Status, Vm};

    let piece = "abcdefghijklmnopqrstuvwxyz0123456789";
    for (opcode, constant, expected) in [
        (CONCAT, s(piece), piece.repeat(2)),
        (TO_TEXT, K::Int(i64::MIN), i64::MIN.to_string()),
        (INSPECT, s(piece), format!("\"{piece}\"")),
    ] {
        let bytes = file(
            &[constant, s(piece)],
            0,
            &[F {
                params: 0,
                registers: 3,
                code: vec![
                    op(STEP, 1, 0, 0),
                    opx(CONST, 1, 0),
                    opx(CONST, 2, 1),
                    op(opcode, 1, 1, 2),
                    op(RETURN, 1, 0, 0),
                ],
            }],
            0,
        );
        struct UnlimitedMemory(FakeHost);
        impl micro_ports::Clock for UnlimitedMemory {
            fn now_ns(&self) -> u64 {
                self.0.now_ns()
            }
        }
        impl micro_ports::Console for UnlimitedMemory {
            fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), micro_ports::WriteError> {
                self.0.write_stdout(bytes)
            }
            fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), micro_ports::WriteError> {
                self.0.write_stderr(bytes)
            }
            fn read_stdin(&mut self, buf: &mut [u8]) -> micro_ports::StdinRead {
                self.0.read_stdin(buf)
            }
        }
        impl micro_ports::Memory for UnlimitedMemory {
            fn available(&self) -> usize {
                usize::MAX
            }
        }

        let baseline = Counting::live();
        let mut host = UnlimitedMemory(FakeHost::new());
        let mut vm = Vm::load(&bytes).unwrap();
        let (room, status) = Counting::peak_of(|| vm.run(&mut host, 100));
        assert_eq!(status, Status::Finished(Exit::Code(0)));
        assert_eq!(
            vm.result().and_then(micro_value::Value::as_str),
            Some(expected.as_str())
        );
        drop(vm);
        assert_eq!(Counting::live(), baseline);

        let mut vm = Vm::load(&bytes).unwrap();
        let status = Counting::with_limit(room - 1, || vm.run(&mut host, 100));
        assert!(
            matches!(
                status,
                Status::Finished(Exit::Failed(d))
                    if d.code == Code::RuntimeHeapLimit && d.span == Some(micro_vm::Span(3))
            ),
            "expected RUNTIME-HEAP-LIMIT at span 3, got {status:?}"
        );
        assert!(vm.result().is_none());
        drop(vm);
        assert_eq!(Counting::live(), baseline);

        let mut vm = Vm::load(&bytes).unwrap();
        let status = Counting::with_limit(room, || vm.run(&mut host, 100));
        assert_eq!(status, Status::Finished(Exit::Code(0)));
        assert_eq!(
            vm.result().and_then(micro_value::Value::as_str),
            Some(expected.as_str())
        );
        drop(vm);
        assert_eq!(Counting::live(), baseline);
    }
}
