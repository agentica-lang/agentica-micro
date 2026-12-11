#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `ok`, `error` and `Result.*`, and `TRY`, `IS_OK` and `RESULT_VALUE`, on
//! whole files built by `common` that have no `Error` record, so an error holds
//! its String. Every `stdout` and outcome line below is what the pinned C VM
//! printed for the same file.

mod common;

use common::*;
use micro_testkit::FakeHost;

const OK1: u32 = 0;
const OK0: u32 = 1;
const ERROR: u32 = 2;
const IS_OK_CALL: u32 = 3;
const UNWRAP: u32 = 4;
const UNWRAP_OR: u32 = 5;
const MESSAGE: u32 = 6;
const INSPECT: u32 = 7;
const EQUAL: u32 = 8;

const MAP: u32 = 9;

const BUILTINS: [(&str, u32); 10] = [
    ("ok", 1),
    ("ok", 0),
    ("error", 1),
    ("Result.ok?", 1),
    ("Result.unwrap!", 1),
    ("Result.unwrap_or", 2),
    ("Result.message", 1),
    ("IO.inspect", 1),
    ("Value.equal", 2),
    ("List.map", 2),
];

const IS_OK: u16 = 41;
const RESULT_VALUE: u16 = 42;
const TRY: u16 = 40;

fn call(a: u16, builtin: u32) -> [u16; 4] {
    opx(CALL_BUILTIN, a, builtin)
}

/// Prints R`r` with `IO.inspect`, through R12.
fn show(r: u16) -> Vec<[u16; 4]> {
    vec![op(MOVE, 12, r, 0), call(12, INSPECT)]
}

fn main_of(registers: u32, code: Vec<[u16; 4]>, constants: &[K], extra: Vec<F>) -> Vec<u8> {
    let mut functions = vec![F {
        params: 0,
        registers,
        code,
    }];
    functions.extend(extra);
    file_with(&BUILTINS, constants, 0, &functions, 0)
}

fn ran(bytes: &[u8], limit: Option<u64>) -> (String, String) {
    let ran = run_on(bytes, limit, "", FakeHost::new());
    (ran.line, ran.stdout)
}

#[test]
fn results_are_made_read_and_compared() {
    let mut code = vec![
        op(STEP, 1, 0, 0),
        // R1 = ok(7), R2 = ok(), R3 = error("bad"), R4 = ok(ok(7))
        opx(CONST, 1, 0),
        call(1, OK1),
        call(2, OK0),
        opx(CONST, 3, 1),
        call(3, ERROR),
        op(MOVE, 4, 1, 0),
        call(4, OK1),
    ];
    for r in [1, 2, 3, 4] {
        code.extend(show(r));
    }
    code.extend([
        // ok?, unwrap!, unwrap_or and message, on both kinds
        op(MOVE, 5, 1, 0),
        call(5, IS_OK_CALL),
        op(MOVE, 6, 3, 0),
        call(6, IS_OK_CALL),
        op(MOVE, 7, 1, 0),
        call(7, UNWRAP),
        op(MOVE, 8, 3, 0),
        opx(CONST, 9, 2),
        call(8, UNWRAP_OR),
        op(MOVE, 9, 1, 0),
        opx(CONST, 10, 2),
        call(9, UNWRAP_OR),
        op(MOVE, 10, 3, 0),
        call(10, MESSAGE),
        op(MOVE, 11, 1, 0),
        call(11, MESSAGE),
    ]);
    for r in 5..=11 {
        code.extend(show(r));
    }
    // equality: ok(7) with ok(7), with error, ok(7) with ok(8), error with error
    for (x, y) in [(1, 1), (1, 3), (1, 13), (3, 14)] {
        code.extend([op(MOVE, 5, x, 0), op(MOVE, 6, y, 0), call(5, EQUAL)]);
        code.extend(show(5));
    }
    code.push(op(RETURN, 0, 0, 0));
    // R13 = ok(8), R14 = error("bad")
    let mut prelude = vec![
        opx(CONST, 13, 3),
        call(13, OK1),
        opx(CONST, 14, 1),
        call(14, ERROR),
    ];
    let mut all = vec![code.remove(0)];
    all.append(&mut prelude);
    all.extend(code);
    let bytes = main_of(
        16,
        all,
        &[K::Int(7), K::Str("bad"), K::Int(9), K::Int(8)],
        vec![],
    );
    let (line, stdout) = ran(&bytes, None);
    assert_eq!(line, "ok nil steps=1");
    assert_eq!(
        stdout,
        "ok(7)\nok()\nerror(\"bad\")\nok(ok(7))\n\
         true\nfalse\n7\n9\n7\n\"bad\"\n\"\"\n\
         true\nfalse\nfalse\ntrue\n"
    );
}

/// `f(r)`: TRY of R0, then `ok(r + 10)`.
fn plus_ten() -> F {
    F {
        params: 1,
        registers: 3,
        code: vec![
            op(STEP, 1, 0, 0),
            op(TRY, 1, 0, 0),
            opx(CONST, 2, 2),
            op(ADD_I, 1, 1, 2),
            call(1, OK1),
            op(RETURN, 1, 0, 0),
        ],
    }
}

#[test]
fn try_returns_an_error_from_its_frame_and_unwraps_an_ok() {
    let mut code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        call(1, OK1),
        opx(CALL, 1, 1),
        opx(CONST, 2, 1),
        call(2, ERROR),
        opx(CALL, 2, 1),
    ];
    code.extend(show(1));
    code.extend(show(2));
    for (opcode, r) in [(IS_OK, 1), (IS_OK, 2), (RESULT_VALUE, 1), (RESULT_VALUE, 2)] {
        code.push(op(opcode, 3, r, 0));
        code.extend(show(3));
    }
    code.push(op(TRY, 3, 1, 0));
    code.extend(show(3));
    code.push(op(RETURN, 0, 0, 0));
    let bytes = main_of(
        16,
        code,
        &[K::Int(5), K::Str("bad"), K::Int(10)],
        vec![plus_ten()],
    );
    let (line, stdout) = ran(&bytes, None);
    assert_eq!(line, "ok nil steps=3");
    assert_eq!(
        stdout,
        "ok(15)\nerror(\"bad\")\ntrue\nfalse\n15\n\"bad\"\n15\n"
    );
}

#[test]
fn try_in_the_entry_function_is_an_internal_error_at_its_span() {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        call(1, ERROR),
        op(TRY, 2, 1, 0),
        op(RETURN, 0, 0, 0),
    ];
    let bytes = main_of(4, code, &[K::Str("bad")], vec![]);
    assert_eq!(ran(&bytes, None).0, "err RUNTIME-INTERNAL span=3 steps=1");
}

#[test]
fn try_in_a_block_ends_the_block_and_the_builtin_goes_on() {
    // R4 = [ok(1), error("e"), ok(3)].map { |r| ok(try r + 10) }
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        call(1, OK1),
        opx(CONST, 2, 1),
        call(2, ERROR),
        opx(CONST, 3, 3),
        call(3, OK1),
        op(LIST, 4, 1, 3),
        opx(CLOSURE, 5, 1),
        call(4, MAP),
        op(MOVE, 12, 4, 0),
        call(12, INSPECT),
        op(RETURN, 0, 0, 0),
    ];
    let bytes = main_of(
        16,
        code,
        &[K::Int(1), K::Str("e"), K::Int(10), K::Int(3)],
        vec![plus_ten()],
    );
    let ran = ran(&bytes, None);
    assert_eq!(ran.1, "[ok(11), error(\"e\"), ok(13)]\n");
    assert_eq!(ran.0, "ok nil steps=4");
}

#[test]
fn unwrap_of_an_error_and_wrong_operands_fail_where_the_c_vm_does() {
    let with = |body: Vec<[u16; 4]>, constants: &[K]| {
        let mut code = vec![op(STEP, 1, 0, 0)];
        code.extend(body);
        code.push(op(RETURN, 0, 0, 0));
        ran(&main_of(8, code, constants, vec![]), None).0
    };
    let bad = [K::Str("bad"), K::Int(7)];
    assert_eq!(
        with(
            vec![opx(CONST, 1, 0), call(1, ERROR), call(1, UNWRAP)],
            &bad
        ),
        "err RUNTIME-UNWRAP-ERROR span=3 steps=1"
    );
    let tag = "err RUNTIME-INTERNAL span=0 steps=1";
    let on_int = |instruction: [u16; 4]| with(vec![opx(CONST, 1, 1), instruction], &bad);
    assert_eq!(on_int(op(IS_OK, 2, 1, 0)), tag);
    assert_eq!(on_int(op(RESULT_VALUE, 2, 1, 0)), tag);
    assert_eq!(on_int(op(TRY, 2, 1, 0)), tag);
    for builtin in [ERROR, IS_OK_CALL, UNWRAP, MESSAGE] {
        assert_eq!(on_int(call(1, builtin)), tag, "{builtin}");
    }
    assert_eq!(
        with(
            vec![opx(CONST, 1, 1), opx(CONST, 2, 1), call(1, UNWRAP_OR)],
            &bad
        ),
        tag
    );
}

/// `__fail_arg` of the prelude raises the code it is given, but only a
/// `RUNTIME-` code of capitals, digits and dashes, 9 to 64 bytes long. The
/// golden `optional-unwrap-none` (whose prelude function raises
/// `RUNTIME-UNWRAP-NONE`) has that text patched; the outcome lines are the C
/// VM's for the same files. A code of the right shape that this VM has no
/// name for (`RUNTIME-X`) is `RUNTIME-INTERNAL` here and its own code in the C
/// VM; the prelude of the pin raises two codes, and both are known.
#[test]
fn fail_arg_raises_a_runtime_code_and_refuses_any_other_text() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures");
    let golden = std::fs::read(root.join("conformance/optional-unwrap-none.agcb")).unwrap();
    let constant = |text: &str| {
        let mut bytes = u32::try_from(text.len()).unwrap().to_le_bytes().to_vec();
        bytes.extend_from_slice(text.as_bytes());
        bytes
    };
    let original = constant("RUNTIME-UNWRAP-NONE");
    let at = golden
        .windows(original.len())
        .position(|w| w == original)
        .unwrap();
    let with = |text: &str| {
        let mut bytes = golden[..at].to_vec();
        bytes.extend(constant(text));
        bytes.extend_from_slice(&golden[at + original.len()..]);
        run_on(&bytes, None, "optional-unwrap-none.agc", FakeHost::new()).line
    };
    assert_eq!(
        with("RUNTIME-UNWRAP-NONE"),
        "err RUNTIME-UNWRAP-NONE span=38 steps=34"
    );
    let bad = "err RUNTIME-INTERNAL span=37 steps=34";
    let too_long = format!("RUNTIME-{}", "A".repeat(57));
    for text in [
        "runtime-unwrap-none",
        "RUNTIME-UNWRAP-none",
        "RUNTIME-",
        "LOAD-UNWRAP-NONE",
        &too_long,
    ] {
        assert_eq!(with(text), bad, "{text}");
    }
}
