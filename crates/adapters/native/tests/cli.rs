//! The command line through the binary: a file that loads and runs exits with
//! its code, a refusal or a bad command line exits 2. The loading rows use the
//! `.hex` files of `fixtures/cli/`, written under the target folder of the
//! test run; the running rows use the goldens of `fixtures/conformance/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn fixture(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli");
    let text = fs::read_to_string(root.join(format!("{name}.hex"))).unwrap();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.agcb"));
    fs::write(&path, micro_testkit::hex::parse(&text, &[]).unwrap()).unwrap();
    path
}

/// (arguments, exit code, text in stderr). A fixture name stands for its file.
const ROWS: &[(&str, i32, &str)] = &[
    ("run -- ok", 0, ""),
    ("run -- host-unused", 0, ""),
    (
        "run -- hello-043",
        2,
        "agentica-micro run: invalid bytecode: built for another Agentica version\n",
    ),
    (
        "run -- host-called",
        2,
        "invalid bytecode: unknown builtin: Serial.open/2",
    ),
    ("run --max-steps 100 --json -- ok a --json", 0, ""),
    ("run ok", 0, ""),
    ("run --max-steps 99999999999999999999 -- ok", 0, ""),
    (
        "run -- float32",
        2,
        "invalid bytecode: Float32 is not supported",
    ),
    (
        "run --json -- float32",
        2,
        "invalid bytecode: Float32 is not supported",
    ),
    ("run -- bad-magic", 2, "invalid bytecode: not an .agcb file"),
    ("run -- missing", 2, "cannot read"),
    ("run", 2, "usage:"),
    ("", 2, "usage:"),
    ("check -- ok", 2, "usage:"),
    ("run --fast -- ok", 2, "unknown option --fast"),
    ("run --json --json -- ok", 2, "repeated"),
    ("run --max-steps -- ok", 2, "positive integer"),
    ("run --max-steps 0 -- ok", 2, "positive integer"),
    ("run --max-steps abc -- ok", 2, "positive integer"),
    ("run --max-steps +5 -- ok", 2, "positive integer"),
    ("run --max-steps", 2, "positive integer"),
];

#[test]
fn the_command_line_exits_as_agentica_run_does() {
    for (line, code, stderr) in ROWS {
        let args: Vec<String> = line
            .split_whitespace()
            .map(|word| match word {
                "ok" | "float32" | "bad-magic" => fixture(word).display().to_string(),
                "host-called" | "host-unused" | "hello-043" => {
                    program(&format!("{word}.agcb")).display().to_string()
                }
                "missing" => "no-such-file.agcb".to_string(),
                other => other.to_string(),
            })
            .collect();
        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(&args)
            .output()
            .unwrap();
        let (found, text) = (out.status.code(), String::from_utf8_lossy(&out.stderr));
        assert_eq!(found, Some(*code), "{line}: {text}");
        assert!(text.contains(stderr), "{line}: {text}");
        assert!(*code != 0 || text.is_empty(), "{line}: {text}");
        assert!(out.stdout.is_empty(), "{line}");
    }
}

#[cfg(unix)]
#[test]
fn an_argument_that_is_not_utf8_exits_2() {
    use std::os::unix::ffi::OsStrExt;

    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--"])
        .arg(std::ffi::OsStr::from_bytes(b"\xff"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot read"));
}

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/conformance")
        .join(format!("{name}.agcb"))
}

fn run(args: &[&str], stdout: impl Into<std::process::Stdio>) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(args)
        .stdout(stdout.into())
        .output()
        .unwrap()
}

const OVERFLOW: &str = "{\"code\":\"RUNTIME-INTEGER-OVERFLOW\",\"file\":\"add-overflow.agc\",\"message\":\"Int result is outside the 64-bit range\",\"range\":{\"end\":{\"column\":16,\"line\":5},\"start\":{\"column\":15,\"line\":5}}}\n";
const ZERO: &str = "{\"code\":\"RUNTIME-DIVISION-BY-ZERO\",\"file\":\"division-by-zero.agc\",\"message\":\"division by zero\",\"range\":{\"end\":{\"column\":11,\"line\":4},\"start\":{\"column\":10,\"line\":4}}}\n";

/// The `--json` lines of the C VM (0.44.0 `agentica run --json`) for
/// `add-overflow` under `--max-steps 1, 2, 4, 5, 6`: the span of a step limit
/// moves with the step that stopped the run.
const LIMITED: [(&str, &str); 5] = [
    (
        "1",
        "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"add-overflow.agc\",\"message\":\"execution step budget exhausted\",\"range\":{\"end\":{\"column\":28,\"line\":2},\"start\":{\"column\":9,\"line\":2}}}\n",
    ),
    (
        "2",
        "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"add-overflow.agc\",\"message\":\"execution step budget exhausted\",\"range\":{\"end\":{\"column\":1,\"line\":4},\"start\":{\"column\":3,\"line\":3}}}\n",
    ),
    (
        "4",
        "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"add-overflow.agc\",\"message\":\"execution step budget exhausted\",\"range\":{\"end\":{\"column\":1,\"line\":8},\"start\":{\"column\":3,\"line\":4}}}\n",
    ),
    (
        "5",
        "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"add-overflow.agc\",\"message\":\"execution step budget exhausted\",\"range\":{\"end\":{\"column\":13,\"line\":4},\"start\":{\"column\":9,\"line\":4}}}\n",
    ),
    (
        "6",
        "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"add-overflow.agc\",\"message\":\"execution step budget exhausted\",\"range\":{\"end\":{\"column\":1,\"line\":6},\"start\":{\"column\":5,\"line\":5}}}\n",
    ),
];

#[test]
fn a_failure_prints_the_json_line_of_the_c_vm_and_exits_1() {
    let seven = (1..=7)
        .map(|n| format!("922337203685477580{n}\n"))
        .collect::<String>();
    let overflow = golden("add-overflow");
    let overflow = overflow.to_str().unwrap();
    let zero = golden("division-by-zero");
    let rows = [
        (
            vec!["run", "--json", "--", overflow],
            seven.as_str(),
            OVERFLOW,
        ),
        (
            vec!["run", "--json", "--", zero.to_str().unwrap()],
            "3\n",
            ZERO,
        ),
    ];
    for (args, stdout, stderr) in rows {
        let out = run(&args, std::process::Stdio::piped());
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), stdout, "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), stderr, "{args:?}");
    }
    for (limit, line) in LIMITED {
        let out = run(
            &["run", "--json", "--max-steps", limit, "--", overflow],
            std::process::Stdio::piped(),
        );
        assert_eq!(out.status.code(), Some(1), "limit {limit}");
        assert!(out.stdout.is_empty(), "limit {limit}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), line, "limit {limit}");
    }
}

#[test]
fn a_prelude_error_reports_the_user_argument_in_both_formats() {
    let path = program("prelude-argument.agcb");
    let path = path.to_str().unwrap();
    let rows = [
        (vec!["run", "--", path], "prelude-argument.stderr"),
        (vec!["run", "--json", "--", path], "prelude-argument.json"),
    ];
    for (args, fixture) in rows {
        let out = run(&args, std::process::Stdio::piped());
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stdout, b"before\n");
        assert_eq!(out.stderr, fs::read(program(fixture)).unwrap());
    }
}

#[test]
fn conversions_return_the_c_vm_values_and_error_locations() {
    let path = program("conversion-results.agcb");
    let out = run(
        &["run", "--json", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    assert_eq!(
        out.stdout,
        fs::read(program("conversion-results.expected")).unwrap()
    );
}

#[test]
fn without_json_the_first_line_names_the_place_and_the_code() {
    let path = golden("division-by-zero");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        text.starts_with("division-by-zero.agc:4:10 error[RUNTIME-DIVISION-BY-ZERO]\n"),
        "{text}"
    );
}

#[test]
fn a_limit_past_i64_max_is_clamped_and_arguments_are_ignored_for_now() {
    let path = golden("system-exit-255");
    let args = [
        "run",
        "--max-steps",
        "99999999999999999999",
        "--",
        path.to_str().unwrap(),
        "x",
        "y",
    ];
    let out = run(&args, std::process::Stdio::piped());
    assert_eq!(out.status.code(), Some(255));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "bye\n");
    assert!(out.stderr.is_empty());
}

/// A reader that left before the run (`prog | head`): the final flush finds
/// it gone, and `vm/launch.c` ends with 141 when the program ended or exited
/// with 0. The raw code decides: `System.exit(-1)` and `System.exit(256)` are 0
/// and stay 0, and 1 to 255 win.
#[test]
fn a_gone_reader_is_exit_141_unless_the_program_chose_a_code() {
    let rows = [
        ("system-exit-negative", 0),
        ("system-exit-range", 0),
        ("system-exit-zero", 141),
        ("system-exit-255", 255),
        ("system-exit", 3),
        ("add-overflow", 1),
    ];
    for (name, code) in rows {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let path = golden(name);
        let out = run(&["run", "--", path.to_str().unwrap()], writer);
        assert_eq!(out.status.code(), Some(code), "{name}");
    }
}

/// More than the 64 KiB buffer: the reader is found gone in the middle of the
/// run, which ends quietly with 141 (and not at the step limit).
#[test]
fn a_reader_that_leaves_in_the_middle_of_a_big_output_is_exit_141() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli/flood.agcb");
    let args = ["run", "--max-steps", "100000", "--", path.to_str().unwrap()];
    let out = run(&args, writer);
    assert_eq!(out.status.code(), Some(141));
    assert!(out.stderr.is_empty());
}

/// A write that fails for another reason (a full disk) shows as a
/// `RUNTIME-INTERNAL` diagnostic in the chosen style, exit 1; a program that
/// failed on its own keeps its diagnostic.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_a_runtime_internal_diagnostic() {
    let flood = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli/flood.agcb");
    let rows = [
        (golden("system-exit-255"), "RUNTIME-INTERNAL"),
        (flood, "RUNTIME-INTERNAL"),
        (golden("add-overflow"), "RUNTIME-INTEGER-OVERFLOW"),
    ];
    for (path, code) in rows {
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let args = [
            "run",
            "--json",
            "--max-steps",
            "100000",
            "--",
            path.to_str().unwrap(),
        ];
        let out = run(&args, full);
        assert_eq!(out.status.code(), Some(1), "{path:?}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(
            text.starts_with(&format!("{{\"code\":\"{code}\"")),
            "{path:?}: {text}"
        );
    }
}

/// With a reader that stays, the raw code decides: `System.exit(-1)` and
/// `System.exit(0)` end with 0, and 3 stays 3.
#[test]
fn a_live_reader_gets_the_exit_code_of_the_program() {
    let rows = [
        ("system-exit-negative", 0),
        ("system-exit-zero", 0),
        ("system-exit", 3),
    ];
    for (name, code) in rows {
        let path = golden(name);
        let out = run(
            &["run", "--", path.to_str().unwrap()],
            std::process::Stdio::piped(),
        );
        assert_eq!(out.status.code(), Some(code), "{name}");
    }
}

/// Standard output is flushed before the diagnostic is written, so on one pipe
/// the output comes first.
#[test]
fn stdout_is_flushed_before_the_diagnostic() {
    use std::io::Read;

    let (mut reader, writer) = std::io::pipe().unwrap();
    let path = golden("division-by-zero");
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
    command
        .args(["run", "--json", "--", path.to_str().unwrap()])
        .stdout(writer.try_clone().unwrap())
        .stderr(writer);
    let mut child = command.spawn().unwrap();
    drop(command);
    let mut text = String::new();
    reader.read_to_string(&mut text).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(1));
    assert_eq!(text, format!("3\n{ZERO}"));
}

/// The `--json` line without its `message`, which this VM words once per code
/// where the C VM words each builtin (`docs/design.md`).
fn without_message(line: &str) -> String {
    let start = line.find(",\"message\":").unwrap();
    let end = line.find(",\"range\"").unwrap();
    format!("{}{}", &line[..start], &line[end..])
}

/// The lines of the C VM (0.44.0 `agentica run --json`) for the `Int.*`,
/// `Float.*`, `Math.sqrt` and `String.*` goldens: the code, the file and the
/// range, which for an argument error is the range of the argument (one or two
/// spans after the call).
#[test]
fn a_builtin_error_is_reported_at_the_call_or_at_its_argument() {
    let rows = [
        (
            "int-abs-overflow",
            "{\"code\":\"RUNTIME-INTEGER-OVERFLOW\",\"file\":\"int-abs-overflow.agc\",\"message\":\"Int result is outside the 64-bit range\",\"range\":{\"end\":{\"column\":17,\"line\":4},\"start\":{\"column\":8,\"line\":4}}}\n",
        ),
        (
            "int-clamp-range",
            "{\"code\":\"RUNTIME-INVALID-RANGE\",\"file\":\"int-clamp-range.agc\",\"message\":\"clamp needs min <= max\",\"range\":{\"end\":{\"column\":21,\"line\":3},\"start\":{\"column\":8,\"line\":3}}}\n",
        ),
        (
            "int-pow-negative",
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"int-pow-negative.agc\",\"message\":\"pow needs an exponent >= 0\",\"range\":{\"end\":{\"column\":19,\"line\":3},\"start\":{\"column\":14,\"line\":3}}}\n",
        ),
        (
            "math-sqrt-negative",
            "{\"code\":\"RUNTIME-INVALID-NUMBER\",\"file\":\"math-sqrt-negative.agc\",\"message\":\"Math.sqrt of a negative number\",\"range\":{\"end\":{\"column\":28,\"line\":3},\"start\":{\"column\":18,\"line\":3}}}\n",
        ),
        (
            "float-to-int-nan",
            "{\"code\":\"RUNTIME-INVALID-NUMBER\",\"file\":\"float-to-int-nan.agc\",\"message\":\"cannot convert +nan.0 to Int\",\"range\":{\"end\":{\"column\":25,\"line\":5},\"start\":{\"column\":8,\"line\":5}}}\n",
        ),
        (
            "float-clamp-nan",
            "{\"code\":\"RUNTIME-INVALID-RANGE\",\"file\":\"float-clamp-nan.agc\",\"message\":\"clamp needs min <= max, and no NaN bound\",\"range\":{\"end\":{\"column\":33,\"line\":4},\"start\":{\"column\":8,\"line\":4}}}\n",
        ),
        (
            "float-round-overflow",
            "{\"code\":\"RUNTIME-INTEGER-OVERFLOW\",\"file\":\"float-round-overflow.agc\",\"message\":\"Int result is outside the 64-bit range\",\"range\":{\"end\":{\"column\":20,\"line\":3},\"start\":{\"column\":8,\"line\":3}}}\n",
        ),
        (
            "int-shift-right-negative",
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"int-shift-right-negative.agc\",\"message\":\"shift count must be nonnegative\",\"range\":{\"end\":{\"column\":29,\"line\":3},\"start\":{\"column\":27,\"line\":3}}}\n",
        ),
        (
            "int-shift-right-unsigned-negative",
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"int-shift-right-unsigned-negative.agc\",\"message\":\"shift count must be nonnegative\",\"range\":{\"end\":{\"column\":60,\"line\":3},\"start\":{\"column\":36,\"line\":3}}}\n",
        ),
        (
            "int-shift-negative",
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"int-shift-negative.agc\",\"message\":\"shift count must be nonnegative\",\"range\":{\"end\":{\"column\":26,\"line\":4},\"start\":{\"column\":21,\"line\":4}}}\n",
        ),
        (
            "string-at-range",
            "{\"code\":\"RUNTIME-INDEX-OUT-OF-RANGE\",\"file\":\"string-at-range.agc\",\"message\":\"string index is out of range\",\"range\":{\"end\":{\"column\":26,\"line\":4},\"start\":{\"column\":24,\"line\":4}}}\n",
        ),
        (
            "string-code-length",
            "{\"code\":\"RUNTIME-INVALID-CHARACTER\",\"file\":\"string-code-length.agc\",\"message\":\"String.code needs exactly one character\",\"range\":{\"end\":{\"column\":12,\"line\":3},\"start\":{\"column\":8,\"line\":3}}}\n",
        ),
        (
            "string-from-code-invalid",
            "{\"code\":\"RUNTIME-INVALID-CHARACTER\",\"file\":\"string-from-code-invalid.agc\",\"message\":\"not a Unicode scalar value\",\"range\":{\"end\":{\"column\":30,\"line\":3},\"start\":{\"column\":25,\"line\":3}}}\n",
        ),
        (
            "string-slice-range",
            "{\"code\":\"RUNTIME-INDEX-OUT-OF-RANGE\",\"file\":\"string-slice-range.agc\",\"message\":\"slice 4,3 is outside a string of length 6\",\"range\":{\"end\":{\"column\":24,\"line\":4},\"start\":{\"column\":8,\"line\":4}}}\n",
        ),
    ];
    for (name, expected) in rows {
        let path = golden(name);
        let out = run(
            &["run", "--json", "--", path.to_str().unwrap()],
            std::process::Stdio::piped(),
        );
        assert_eq!(out.status.code(), Some(1), "{name}");
        let line = String::from_utf8_lossy(&out.stderr);
        assert_eq!(line, expected, "{name}");
    }
}

#[test]
fn log_reports_the_c_vm_diagnostic() {
    let path = golden("math-log-negative");
    let out = run(
        &["run", "--json", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        concat!(
            r#"{"code":"RUNTIME-INVALID-NUMBER","file":"math-log-negative.agc","#,
            r#""message":"Math.log of a negative number","range":{"end":{"column":26,"line":3},"#,
            r#""start":{"column":17,"line":3}}}"#,
            "\n",
        ),
    );
}

fn program(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/cli")
        .join(name)
}

/// `just qemu-check` keeps its own copies of these programs, next to its
/// expected files; they must stay the same bytes as the ones here.
#[test]
fn the_qemu_copies_match_the_cli_programs() {
    for name in ["hello-043.agcb", "heap-growth.agc", "heap-growth.agcb"] {
        let copy = program("../qemu").join(name);
        assert_eq!(
            fs::read(copy).unwrap(),
            fs::read(program(name)).unwrap(),
            "{name}"
        );
    }
}

/// `lists-text.expected` is what the C VM of the pin prints for the program:
/// the text and the equality of nested lists, strings with escapes, Floats.
#[test]
fn lists_print_and_compare_as_the_c_vm_does() {
    let path = program("lists-text.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    let expected = fs::read_to_string(program("lists-text.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

/// `lists-lib.expected` is what the C VM of the pin prints: the list entries
/// on shared lists (the originals unchanged), then an index past the end at
/// the span of the argument.
#[test]
fn list_entries_print_as_the_c_vm_does() {
    let path = program("lists-lib.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    let expected = fs::read_to_string(program("lists-lib.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.starts_with("lists-lib.agc:28:14 error[RUNTIME-INDEX-OUT-OF-RANGE]"));
}

/// `bytes-lib.expected` is what the C VM of the pin prints: Bytes built from
/// text, lists, joins and interpolations, read by index, slice, `index` and
/// `to_i`, decoded as UTF-8 (empty, above 127, invalid), then a byte index
/// past the end at the span of the argument.
#[test]
fn bytes_entries_print_as_the_c_vm_does() {
    let path = program("bytes-lib.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    let expected = fs::read_to_string(program("bytes-lib.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.starts_with("bytes-lib.agc:61:14 error[RUNTIME-INDEX-OUT-OF-RANGE]"));
}

/// `bytes-cost.agcb` runs in 114 steps on the C VM of the pin
/// (`--max-steps` 113 stops it). Steps count instructions only: what the
/// Bytes entries charge for their bytes ends turns, which the next tests see.
#[test]
fn bytes_entries_cost_the_steps_of_the_c_vm() {
    let path = program("bytes-cost.agcb");
    let expected = fs::read_to_string(program("bytes-cost.expected")).unwrap();
    let out = run(
        &["run", "--max-steps", "114", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    let out = run(
        &["run", "--max-steps", "113", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("RUNTIME-STEP-LIMIT")
    );
}

/// `bytes-turns.expected` is what the C VM of the pin prints with one
/// scheduler: how many values a task that joins and cuts Bytes sends in each
/// of its turns, which ends when the bytes it handled use up the turn.
#[test]
fn bytes_entries_end_turns_as_the_c_vm_does() {
    let path = program("bytes-turns.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    let expected = fs::read_to_string(program("bytes-turns.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

/// `bytes-charges.expected` is what the C VM of the pin prints with one
/// scheduler: the turns of a task that calls one charged entry 300 times,
/// for `==`, a found `index`, `to_i`, `String.from_bytes`, `to_a`,
/// `from_list`, an interpolated `.bytes` of a list, `Bytes.concat` of a list
/// and an interpolated `.bytes` of a JSON value.
#[test]
fn each_bytes_charge_ends_turns_as_the_c_vm_does() {
    let path = program("bytes-charges.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    let expected = fs::read_to_string(program("bytes-charges.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

/// A `to_i` range outside the bytes fails as the C VM of the pin does: the
/// same `--json` line, its message naming the call.
#[test]
fn a_bytes_range_outside_fails_as_the_c_vm_does() {
    let path = program("bytes-range.agcb");
    let out = run(
        &["run", "--json", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        out.stdout,
        fs::read(program("bytes-range.expected")).unwrap()
    );
    assert_eq!(out.stderr, fs::read(program("bytes-range.json")).unwrap());
}

/// `string-index.expected` is what the C VM of the pin prints for the program
/// that `string_index_gen.py` writes: `length`, `at` and `slice` on random
/// texts and on texts the program builds, walked in order, backwards and at
/// random, and out of range in a task, whose crash message holds the code and
/// the place.
#[test]
fn string_length_at_and_slice_match_the_c_vm() {
    let path = program("string-index.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    let expected = fs::read_to_string(program("string-index.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

/// `while i < s.length ... s.at(i)` over 200,000 ASCII characters and 40,000
/// of 2 to 4 bytes. The C VM of the pin takes 0.03 s and this one well under
/// a second; a VM that walks the text from its start on each call takes
/// about 20 s, and one without the cursor about 10 s.
#[test]
fn walking_a_string_by_index_takes_linear_time() {
    let path = program("string-walk.agcb");
    let start = std::time::Instant::now();
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    let took = start.elapsed();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout,
        fs::read(program("string-walk.expected")).unwrap()
    );
    assert!(took.as_secs_f64() < 5.0, "took {took:?}");
}

/// `ranges-lib.expected` is what the C VM of the pin prints: ranges as
/// values, their text and equality, `for` over a range held in a variable,
/// the ends of Int, and `to_a` at its limit.
#[test]
fn ranges_print_and_iterate_as_the_c_vm_does() {
    let path = program("ranges-lib.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    let expected = fs::read_to_string(program("ranges-lib.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

#[test]
fn conversion_range_ends_and_optional_equality_match_the_c_vm() {
    let path = program("conversion-ends.agcb");
    let out = run(
        &["run", "--json", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        out.stdout,
        fs::read(program("conversion-ends.expected")).unwrap()
    );
    assert_eq!(
        out.stderr,
        fs::read(program("conversion-ends.json")).unwrap()
    );
}

/// `maps-lib.expected` is what the C VM of the pin prints: maps and sets in
/// the order of insertion, equal whatever their order, the entries on shared
/// maps (the originals unchanged), then a key that is not in the map at the
/// span of its index.
#[test]
fn maps_and_sets_print_and_compare_as_the_c_vm_does() {
    let path = program("maps-lib.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    let expected = fs::read_to_string(program("maps-lib.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.starts_with("maps-lib.agc:39:13 error[RUNTIME-KEY-NOT-FOUND]"));
}

/// `errors-lib.expected` is what the C VM of the pin prints: Result values and
/// the program's `Error` records in their `error(...)` form, `Enum.parse`
/// errors of kind `argument`, the place of the call that made an error (a
/// prelude function's call is the user's), and the text of an unwrap of an
/// error with a kind in the message and at the call span.
#[test]
fn errors_print_and_fail_as_the_c_vm_does() {
    let path = program("errors-lib.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    let expected = fs::read_to_string(program("errors-lib.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        stderr,
        "errors-lib.agc:68:8 error[RUNTIME-UNWRAP-ERROR]\nbad 4 (db.constraint)\n\n68 |   puts(fail(4).unwrap!)\n   |        ^^^^^^^^^^^^^^^\n"
    );
}

/// The place of an `Error` made in a user file under a `std/` folder (which
/// the front end names `./std/NAME.agc`) is printed without the `./`, as the C
/// VM prints it.
#[test]
fn the_place_of_an_error_drops_the_dot_slash_of_a_std_folder() {
    let path = program("location-std.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "std/location.agc:2:3\n"
    );
}

/// The arguments after the file are the program's, whatever they look like;
/// `system-args` with its `.args` is the golden of the same rule.
#[test]
fn the_arguments_after_the_file_are_system_args() {
    let path = golden("system-args");
    let path = path.to_str().unwrap();
    let rows: [(&[&str], &str); 4] = [
        (&[], "[]\n"),
        (
            &["--max-steps", "5", "--", "", "\u{e9}\""],
            "0 \"--max-steps\"\n1 \"5\"\n2 \"--\"\n3 \"\"\n4 \"\u{e9}\\\"\"\n[\"--max-steps\", \"5\", \"--\", \"\", \"\u{e9}\\\"\"]\n",
        ),
        (&["--json"], "0 \"--json\"\n[\"--json\"]\n"),
        (
            &["--x", "-", ""],
            "0 \"--x\"\n1 \"-\"\n2 \"\"\n[\"--x\", \"-\", \"\"]\n",
        ),
    ];
    for (args, stdout) in rows {
        let mut all = vec!["run", "--", path];
        all.extend(args);
        let out = run(&all, std::process::Stdio::piped());
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), stdout, "{args:?}");
    }
}

/// Bytes that are not UTF-8 in an argument: one `?` for each bad sequence, as
/// `agentica run` of the pinned release prints them.
#[cfg(unix)]
#[test]
fn an_argument_that_is_not_utf8_has_one_question_mark_per_bad_sequence() {
    use std::os::unix::ffi::OsStrExt;

    let rows: [(&[u8], &str); 9] = [
        (b"a\xffb", "a?b"),
        (b"\xed\xa0\x80", "???"),
        (b"\xe2\x82", "?"),
        (b"\xc3\xa9\xff", "\u{e9}?"),
        (b"\xef\xbf\xbd", "\u{fffd}"),
        (b"\xf4\x90\x80\x80", "????"),
        (b"\xc0\xaf", "??"),
        (b"\xf0\x9f\x98", "?"),
        (b"\xffa", "?a"),
    ];
    let path = golden("system-args");
    for (bytes, text) in rows {
        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--"])
            .arg(&path)
            .arg(std::ffi::OsStr::from_bytes(bytes))
            .output()
            .unwrap();
        let expected = format!("0 \"{text}\"\n[\"{text}\"]\n");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            expected,
            "{bytes:?}"
        );
    }
}

/// Standard input through the binary, given in pieces with a pause between them
/// (the VM waits for the thread that reads it), against the lines of the C VM
/// (0.44.0) for the same bytes.
#[test]
fn standard_input_is_read_in_pieces_as_the_c_vm_reads_it() {
    use std::io::Write as _;
    use std::process::Stdio;

    let program =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli/stdin-lines.agcb");
    let rows: [(&[&[u8]], &str); 4] = [
        (
            &[b"ab\r", b"\ncd\n", b"\r\xff\xc3", b"(e"],
            "\"ab\"\n\"cd\"\n\"\"\n\"\u{fffd}\u{fffd}(e\"\n\"\"\n",
        ),
        (&[b"hello\nworld\n"], "\"hello\"\n\"world\"\n\"\"\n"),
        (&[], "\"\"\n"),
        (&[b"x\r"], "\"x\"\n\"\"\n"),
    ];
    for (pieces, stdout) in rows {
        let mut child = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--max-heap", "64k", "--json", "--"])
            .arg(&program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        // Written in pieces (they may arrive as one read).
        for piece in pieces {
            stdin.write_all(piece).unwrap();
            stdin.flush().unwrap();
        }
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), stdout, "{pieces:?}");
        assert_eq!(out.status.code(), Some(1));
        let line = String::from_utf8(out.stderr).unwrap();
        assert_eq!(
            without_message(&line),
            "{\"code\":\"RUNTIME-END-OF-INPUT\",\"file\":\"stdin-lines.agc\",\"range\":{\"end\":{\"column\":18,\"line\":6},\"start\":{\"column\":8,\"line\":6}}}\n"
        );
    }
}

/// A read that fails is not an end of input: `RUNTIME-INTERNAL` at span 0, as
/// the C VM gives (reading a directory is the failure).
#[test]
fn a_standard_input_that_cannot_be_read_is_an_internal_error() {
    let program =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli/stdin-lines.agcb");
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--json", "--"])
        .arg(&program)
        .stdin(std::process::Stdio::from(std::fs::File::open(".").unwrap()))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stdout, b"");
    assert_eq!(
        without_message(&String::from_utf8(out.stderr).unwrap()),
        "{\"code\":\"RUNTIME-INTERNAL\",\"file\":\"stdin-lines.agc\",\"range\":{\"end\":{\"column\":1,\"line\":8},\"start\":{\"column\":1,\"line\":1}}}\n"
    );
}

/// One `IO.gets!` takes one chunk of 64 KiB from a file and no more, as the C
/// VM does: the thread reads only when asked.
#[test]
fn a_program_that_reads_one_line_takes_one_chunk_of_the_input() {
    use std::io::Seek as _;

    let program =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli/stdin-one-line.agcb");
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stdin-200k.txt");
    std::fs::write(&path, format!("{}\n", "x".repeat(98)).repeat(2000)).unwrap();
    let mut file = std::fs::File::open(&path).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--"])
        .arg(&program)
        .stdin(std::process::Stdio::from(file.try_clone().unwrap()))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout.len(), 99);
    assert_eq!(file.stream_position().unwrap(), 65536);
}

/// A width out of range in a `format` conversion (the checker keeps it from a
/// source, so a constant of the bytecode is changed) is `RUNTIME-INVALID-COUNT`
/// at the width, as the C VM reports it; the lines before it were printed.
/// `format-limits.agc` has the widths 777, 44 and 12, each once in the file.
#[test]
fn a_format_width_out_of_range_is_reported_at_the_width() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/cli/format-limits.agcb");
    let bytes = std::fs::read(path).unwrap();
    let rows: [(i64, usize, &str); 3] = [
        (
            777,
            0,
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"format-limits.agc\",\"message\":\"a format width, precision or flag is out of range\",\"range\":{\"end\":{\"column\":33,\"line\":2},\"start\":{\"column\":28,\"line\":2}}}\n",
        ),
        (
            44,
            1,
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"format-limits.agc\",\"message\":\"a format width, precision or flag is out of range\",\"range\":{\"end\":{\"column\":33,\"line\":3},\"start\":{\"column\":30,\"line\":3}}}\n",
        ),
        (
            12,
            2,
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"format-limits.agc\",\"message\":\"a format width, precision or flag is out of range\",\"range\":{\"end\":{\"column\":29,\"line\":4},\"start\":{\"column\":26,\"line\":4}}}\n",
        ),
    ];
    for (width, printed, json) in rows {
        let old = width.to_le_bytes();
        let at: Vec<usize> = (0..bytes.len() - 7)
            .filter(|&i| bytes[i..i + 8] == old)
            .collect();
        assert_eq!(at.len(), 1, "{width}");
        let mut patched = bytes.clone();
        patched[at[0]..at[0] + 8].copy_from_slice(&1001_i64.to_le_bytes());
        let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("format-limits-patched.agcb");
        fs::write(&file, &patched).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json", "--"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{width}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().lines().count(),
            printed,
            "{width}"
        );
        assert_eq!(String::from_utf8(out.stderr).unwrap(), json, "{width}");
    }
}

/// The `--json` line up to the end of its range: the C VM adds a `stack`
/// member (or `stack_omitted`), which is skipped (`docs/design.md`).
fn without_stack(line: &str) -> String {
    let line = without_message(line);
    let from = line.find("\"start\":").unwrap();
    let end = from + line[from..].find("}}").unwrap() + 2;
    format!("{}}}\n", &line[..end])
}

/// The native builtins (`List.map`, `filter`, `each`, `reduce`, `any?`,
/// `all?`, `sort_by`, `Range.each`, `Int.times`, `upto`, `downto`) run as the
/// C VM runs them, steps included. `blocks-lib.expected` is the output of the
/// pin, whose program takes 226 steps: a limit of 225 stops it in the last
/// block, and limits of 82, 85 and 89 stop it at `3.times` itself, the first
/// at its first step and the others after a block returned. A block fails at
/// the third item; and 4,000 levels of a function that maps with a block that
/// calls it would be 12,000 frames if native frames counted, while 6,000
/// overflow at the call of `map`. `blocks-more` (658 steps) runs the others,
/// and a limit stops it at `Range.each`, at `upto` and in the last block;
/// `blocks-ends` counts to the ends of the integers. All the lines are from
/// `agentica run --json` of the pin.
#[test]
fn blocks_run_as_the_c_vm_runs_them() {
    let run_json = |name: &str, extra: &[&str]| {
        let path = program(name);
        let mut args = vec!["run", "--json"];
        args.extend(extra);
        args.extend(["--", path.to_str().unwrap()]);
        run(&args, std::process::Stdio::piped())
    };
    let out = run_json("blocks-lib.agcb", &["--max-steps", "226"]);
    assert_eq!(out.status.code(), Some(0));
    let expected = fs::read_to_string(program("blocks-lib.expected")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);

    for name in ["blocks-more", "blocks-ends"] {
        let limit = if name == "blocks-more" { "658" } else { "100" };
        let out = run_json(&format!("{name}.agcb"), &["--max-steps", limit]);
        assert_eq!(out.status.code(), Some(0), "{name}");
        let expected = fs::read_to_string(program(&format!("{name}.expected"))).unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected, "{name}");
    }

    let times = "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"blocks-lib.agc\",\"range\":{\"end\":{\"column\":26,\"line\":10},\"start\":{\"column\":3,\"line\":10}}}\n";
    let rows: [(&str, &[&str], &str, &str); 9] = [
        (
            "blocks-lib.agcb",
            &["--max-steps", "225"],
            "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"blocks-lib.agc\",\"range\":{\"end\":{\"column\":78,\"line\":15},\"start\":{\"column\":77,\"line\":15}}}\n",
            "",
        ),
        ("blocks-lib.agcb", &["--max-steps", "82"], times, ""),
        ("blocks-lib.agcb", &["--max-steps", "85"], times, ""),
        ("blocks-lib.agcb", &["--max-steps", "89"], times, ""),
        (
            "blocks-more.agcb",
            &["--max-steps", "346"],
            "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"blocks-more.agc\",\"range\":{\"end\":{\"column\":30,\"line\":30},\"start\":{\"column\":3,\"line\":30}}}\n",
            "",
        ),
        (
            "blocks-more.agcb",
            &["--max-steps", "391"],
            "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"blocks-more.agc\",\"range\":{\"end\":{\"column\":1,\"line\":34},\"start\":{\"column\":3,\"line\":33}}}\n",
            "",
        ),
        (
            "blocks-more.agcb",
            &["--max-steps", "657"],
            "{\"code\":\"RUNTIME-STEP-LIMIT\",\"file\":\"blocks-more.agc\",\"range\":{\"end\":{\"column\":75,\"line\":39},\"start\":{\"column\":74,\"line\":39}}}\n",
            "",
        ),
        (
            "blocks-error.agcb",
            &[],
            "{\"code\":\"RUNTIME-DIVISION-BY-ZERO\",\"file\":\"blocks-error.agc\",\"range\":{\"end\":{\"column\":32,\"line\":1},\"start\":{\"column\":31,\"line\":1}}}\n",
            "",
        ),
        (
            "blocks-deep.agcb",
            &[],
            "{\"code\":\"RUNTIME-STACK-OVERFLOW\",\"file\":\"blocks-deep.agc\",\"range\":{\"end\":{\"column\":36,\"line\":5},\"start\":{\"column\":3,\"line\":5}}}\n",
            "4000\n",
        ),
    ];
    for (name, extra, json, stdout) in rows {
        let out = run_json(name, extra);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert!(
            String::from_utf8(out.stdout).unwrap().ends_with(stdout),
            "{name}"
        );
        assert_eq!(
            without_stack(&String::from_utf8(out.stderr).unwrap()),
            json,
            "{name}"
        );
    }
}

/// A case that no arm matches names the value: the line of the C VM
/// (0.44.0 `agentica run --json`) for `fixtures/cli/no-match.hex`.
#[test]
fn a_case_with_no_arm_names_the_value_in_its_message() {
    let path = fixture("no-match");
    let out = run(
        &["run", "--json", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "{\"code\":\"RUNTIME-CASE-NO-MATCH\",\"file\":\"m\",\"message\":\"no case arm matches Shape.Circle(1)\",\"range\":{\"end\":{\"column\":1,\"line\":1},\"start\":{\"column\":1,\"line\":1}}}\n"
    );
}

const HEAP_LIMIT_REPORT: &str =
    "agentica: RUNTIME-HEAP-LIMIT: the program needs more memory than --max-heap allows\n";

/// A join of Bytes, and the `.bytes` of an interpolation, that the heap
/// cannot hold stop the run with `RUNTIME-HEAP-LIMIT`, not an abort. The
/// `.bytes` of three 40000-byte parts copies once: 200128 bytes are enough.
#[test]
fn a_bytes_join_past_the_heap_limit_exits_70() {
    let path = program("bytes-heap.agcb");
    let path = path.to_str().unwrap();
    for extra in [&[][..], &["interpolated"][..]] {
        let args = [&["run", "--max-heap", "150000", "--", path][..], extra].concat();
        let out = run(&args, std::process::Stdio::piped());
        assert_eq!(out.status.code(), Some(70), "{args:?}");
        assert_eq!(out.stdout, b"before\n");
        assert_eq!(out.stderr, HEAP_LIMIT_REPORT.as_bytes());
    }
    let out = run(
        &["run", "--max-heap", "200128", "--", path, "three", "parts"],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"before\n120000\n");
}

#[test]
fn heap_limit_exits_70_with_plain_and_json_diagnostics() {
    let path = program("heap-growth.agcb");
    let path = path.to_str().unwrap();
    let rows = [
        (
            vec!["run", "--max-heap", "1M", "--", path],
            HEAP_LIMIT_REPORT,
        ),
        (
            vec!["run", "--max-heap", "1M", "--json", "--", path],
            "{\"code\":\"RUNTIME-HEAP-LIMIT\",\"message\":\"the program needs more memory than --max-heap allows\"}\n",
        ),
    ];
    for (args, expected) in rows {
        let out = run(&args, std::process::Stdio::piped());
        assert_eq!(out.status.code(), Some(70), "{args:?}");
        assert_eq!(out.stdout, b"before\n");
        assert_eq!(out.stderr, expected.as_bytes());
    }
}

#[test]
fn heap_sizes_allow_a_program_under_the_limit_to_run_unchanged() {
    let path = program("lists-text.agcb");
    let expected = fs::read(program("lists-text.expected")).unwrap();
    let mut sizes = vec!["065536", "64k", "64K", "1M", "1m", "1g"];
    if usize::BITS >= 64 {
        sizes.extend(["1024G", "1099511627776"]);
    }
    for size in sizes {
        let out = run(
            &["run", "--max-heap", size, "--", path.to_str().unwrap()],
            std::process::Stdio::piped(),
        );
        assert_eq!(out.status.code(), Some(0), "{size}");
        assert_eq!(out.stdout, expected, "{size}");
        assert!(out.stderr.is_empty(), "{size}");
    }
}

#[test]
fn the_heap_budget_starts_after_loading_bytecode() {
    for (name, cap) in [("map-large", "1M"), ("list-chunks", "100k")] {
        let path = golden(name);
        let path = path.to_str().unwrap();
        let capped = run(
            &["run", "--max-heap", cap, "--", path],
            std::process::Stdio::piped(),
        );
        let uncapped = run(&["run", "--", path], std::process::Stdio::piped());
        assert_eq!(uncapped.status.code(), Some(0), "{name}");
        assert_eq!(capped.status.code(), Some(0), "{name}");
        assert_eq!(capped.stdout, uncapped.stdout, "{name}");
        assert!(capped.stderr.is_empty(), "{name}");
    }
}

#[test]
fn a_heap_below_the_step_margin_exits_70() {
    let path = program("lists-text.agcb");
    let out = run(
        &["run", "--max-heap", "1K", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(70));
    assert!(out.stdout.is_empty());
    assert_eq!(out.stderr, HEAP_LIMIT_REPORT.as_bytes());
}

#[cfg(unix)]
#[test]
fn formatting_large_arguments_uses_the_runtime_heap_budget() {
    let arg = "a".repeat(1000);
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--max-heap", "64k", "--"])
        .arg(golden("system-args"))
        .args(std::iter::repeat_n(&arg, 100))
        .output()
        .unwrap();
    let expected: String = (0..100)
        .map(|index| format!("{index} \"{arg}\"\n"))
        .collect();
    assert_eq!(out.status.code(), Some(70));
    assert!(out.stdout == expected.as_bytes());
    assert_eq!(out.stderr, HEAP_LIMIT_REPORT.as_bytes());
}

#[test]
fn invalid_heap_sizes_match_the_pinned_cli() {
    let bad_size = "agentica run: --max-heap needs a size in bytes, such as 268435456 or 256M (K, M or G), up to 1024G\n";
    let repeated = "agentica run: the --max-heap option can only be specified once\n";
    let mut cases = vec![
        (vec!["run", "--max-heap"], bad_size),
        (vec!["run", "--max-heap", "--", "unused.agcb"], bad_size),
        (vec!["run", "--max-heap", "2M", "--max-heap"], repeated),
        (
            vec!["run", "--max-heap=1M", "--", "unused.agcb"],
            "agentica run: unknown option --max-heap=1M\n",
        ),
    ];
    for size in [
        "",
        "abc",
        "+5",
        "-1",
        " 5",
        "1KiB",
        "1.5M",
        "0",
        "0g",
        "1025G",
        "1099511627777",
        "18446744073709551616",
    ] {
        cases.push((
            vec!["run", "--max-heap", size, "--", "unused.agcb"],
            bad_size,
        ));
    }
    for (args, expected) in cases {
        let out = run(&args, std::process::Stdio::piped());
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert_eq!(out.stderr, expected.as_bytes(), "{args:?}");
    }
}

#[test]
fn json_parse_beyond_the_heap_budget_exits_70() {
    let path = program("json-deep-parse.agcb");
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json"])
            .args(extra)
            .arg("--")
            .arg(&path)
            .output()
            .unwrap()
    };
    let unlimited = run(&[]);
    assert_eq!(unlimited.status.code(), Some(0));
    assert_eq!(unlimited.stdout, b"parsing\nok(<JSON.Value>)\n");
    let limited = run(&["--max-heap", "1M"]);
    assert_eq!(limited.status.code(), Some(70));
    assert_eq!(limited.stdout, b"parsing\n");
    assert!(
        String::from_utf8(limited.stderr)
            .unwrap()
            .contains("\"code\":\"RUNTIME-HEAP-LIMIT\"")
    );
}

#[test]
fn json_encode_output_beyond_the_heap_budget_exits_70() {
    let path = program("json-encode-heap.agcb");
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json"])
            .args(extra)
            .arg("--")
            .arg(&path)
            .output()
            .unwrap()
    };
    let unlimited = run(&[]);
    assert_eq!(unlimited.status.code(), Some(0));
    assert_eq!(unlimited.stdout, b"encoding\n1200002\n");
    let limited = run(&["--max-heap", "1M"]);
    assert_eq!(limited.status.code(), Some(70));
    assert_eq!(limited.stdout, b"encoding\n");
    assert!(
        String::from_utf8(limited.stderr)
            .unwrap()
            .contains("\"code\":\"RUNTIME-HEAP-LIMIT\"")
    );
}

#[test]
fn json_encode_native_values_matches_the_pinned_vm() {
    let path = program("json-encode-native.agcb");
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--"])
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout,
        include_bytes!("../../../../fixtures/cli/json-encode-native.stdout")
    );
}

#[test]
fn sleep_waits_for_real_time_on_native() {
    let start = std::time::Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--"])
        .arg(golden("time-monotonic-ns"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"true\ntrue\ntrue\ntrue\n");
    assert!(out.stderr.is_empty());
    assert!(start.elapsed() >= std::time::Duration::from_millis(15));
}

#[test]
fn task_crash_cli_output_matches_c() {
    use std::io::{Read, pipe};
    use std::process::Stdio;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks");
    for (name, json, expected) in [
        ("crash_chain", false, "crash_chain.plain"),
        ("crash_chain", true, "crash_chain.stderr"),
        ("crash_summary", true, "crash_summary.merged"),
        ("cancel_stack", false, "cancel_stack.plain"),
        ("cancel_stack", true, "cancel_stack.stderr"),
        ("crash_unwrap", false, "crash_unwrap.plain"),
        ("crash_unwrap", true, "crash_unwrap.stderr"),
    ] {
        let (mut reader, writer) = pipe().unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
        command.arg("run");
        if json {
            command.arg("--json");
        }
        let mut child = command
            .arg(root.join(format!("{name}.agcb")))
            .stdout(Stdio::from(writer.try_clone().unwrap()))
            .stderr(Stdio::from(writer))
            .spawn()
            .unwrap();
        drop(command);
        let mut actual = String::new();
        reader.read_to_string(&mut actual).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(1));
        assert_eq!(
            actual,
            fs::read_to_string(root.join(expected)).unwrap(),
            "{name}"
        );
    }
}

#[test]
#[ignore = "release timing check"]
fn crash_waves_match_c_without_scanning_the_ready_queue() {
    use std::time::{Duration, Instant};

    let wave =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks/crash_wave.agcb");
    for count in ["20000", "50000"] {
        let start = Instant::now();
        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json"])
            .arg(&wave)
            .arg(count)
            .output()
            .unwrap();
        let elapsed = start.elapsed();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stdout, format!("{count}\n").as_bytes());
        let stderr = std::str::from_utf8(&out.stderr).unwrap();
        assert_eq!(
            stderr
                .lines()
                .filter(|line| line.ends_with("\"task\":true}"))
                .count(),
            count.parse().unwrap()
        );
        assert_eq!(
            stderr.lines().last().unwrap(),
            format!(
                "{{\"unobserved_crashes\":{count},\"first\":\"task crashed: RUNTIME-DIVISION-BY-ZERO at crash_wave.agc:3:13: division by zero\"}}"
            )
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "{count} crashes took {elapsed:?}"
        );
    }
}

#[test]
#[cfg(target_os = "linux")]
fn failed_stderr_writes_settle_like_c() {
    use std::process::Stdio;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks");
    for (name, args, stdout, gone_code, full_code) in [
        (
            "crash_timeout",
            &[][..],
            include_str!("../../../../fixtures/tasks/crash_timeout.stdout"),
            141,
            1,
        ),
        (
            "crash_summary",
            &[][..],
            "main before crash\nworker before crash\nworker before crash\ntask.crashed\n0\n",
            1,
            1,
        ),
        ("cancel_stack", &[][..], "", 1, 1),
        ("missing", &[][..], "", 2, 2),
        ("stderr_writes", &["warn"][..], "before\nafter\n", 141, 1),
        (
            "stderr_writes",
            &["inspect"][..],
            "before\n\"inspected\"\nafter\n",
            0,
            0,
        ),
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        for (stderr, code) in [
            (Stdio::from(writer), gone_code),
            (Stdio::from(full), full_code),
        ] {
            let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
                .args(["run", "--json"])
                .arg(root.join(format!("{name}.agcb")))
                .args(args)
                .stderr(stderr)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(code), "{name} {args:?}");
            assert_eq!(out.stdout, stdout.as_bytes(), "{name} {args:?}");
        }
    }
}

#[test]
fn a_reader_leaving_before_only_the_summary_preserves_the_crash_exit() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks/crash_summary.agcb");
    let mut child = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--json"])
        .arg(fixture)
        .arg("pause")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    for _ in 0..2 {
        let mut line = String::new();
        stderr.read_line(&mut line).unwrap();
        assert!(line.ends_with("\"task\":true}\n"), "{line}");
    }
    drop(stderr);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"continue\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.ends_with(b"task.crashed\n0\n"));
}

#[test]
#[cfg(target_os = "linux")]
fn stdout_failure_after_a_crash_names_the_stream() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks");
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--json"])
        .arg(root.join("crash_summary.agcb"))
        .stdout(full)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .lines()
            .last()
            .unwrap()
            .contains(r#""message":"cannot write to standard output""#)
    );
}

#[test]
#[cfg(target_os = "linux")]
fn program_writes_see_stream_failures_recorded_during_a_crash() {
    use std::process::Stdio;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks");
    for (gone, codes, stdout_report) in [
        (true, [141, 141], "stdout_after_crash.gone"),
        (false, [1, 1], "stdout_after_crash.full"),
    ] {
        let failed_stream = || {
            if gone {
                let (reader, writer) = std::io::pipe().unwrap();
                drop(reader);
                Stdio::from(writer)
            } else {
                Stdio::from(
                    fs::OpenOptions::new()
                        .write(true)
                        .open("/dev/full")
                        .unwrap(),
                )
            }
        };
        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json"])
            .arg(golden("task-fail-unawaited"))
            .stdout(failed_stream())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(codes[0]));
        assert_eq!(out.stderr, fs::read(root.join(stdout_report)).unwrap());

        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json"])
            .arg(root.join("stderr_after_crash.agcb"))
            .stderr(failed_stream())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(codes[1]));
        assert!(out.stdout.is_empty(), "{:?}", out.stdout);

        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--json"])
            .arg(root.join("stderr_after_crash.agcb"))
            .arg("final")
            .stdout(failed_stream())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(if gone { 7 } else { 1 }));
        let stderr = std::str::from_utf8(&out.stderr).unwrap();
        assert!(stderr.contains(r#""task":true"#));
        assert_eq!(stderr.contains("cannot write to standard output"), !gone);
    }
}

#[test]
fn a_fatal_worker_error_retains_its_single_frame() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/tasks");
    for (json, expected) in [
        (true, "crash_chain.steps-json"),
        (false, "crash_chain.steps-plain"),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
        command.args(["run", "--max-steps", "10"]);
        if json {
            command.arg("--json");
        }
        let out = command.arg(root.join("crash_chain.agcb")).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert_eq!(out.stderr, fs::read(root.join(expected)).unwrap());
    }
}

#[test]
fn version_reports_the_workspace_release() {
    let output = run(&["--version"], std::process::Stdio::piped());
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        concat!("agentica-micro ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn the_screen_stub_fails_load_gif_for_any_name() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/esp32s3/gifs.agcb");
    let out = run(
        &["run", "--", path.to_str().unwrap()],
        std::process::Stdio::piped(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "demo: no screen here\nnope: no screen here\n"
    );
}

fn net_program(options: &[&str], name: &str) -> Command {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/net");
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
    command.arg("run").args(options);
    command.arg(root.join(format!("{name}.agcb")));
    command
}

#[test]
fn tcp_programs_over_localhost_print_what_the_c_vm_prints() {
    for (name, expected) in [
        (
            "owners",
            include_str!("../../../../fixtures/net/owners.stdout"),
        ),
        (
            "waits",
            include_str!("../../../../fixtures/net/waits.stdout"),
        ),
        (
            "sends",
            include_str!("../../../../fixtures/net/sends.stdout"),
        ),
        (
            "writes",
            include_str!("../../../../fixtures/net/writes.stdout"),
        ),
        ("ends", include_str!("../../../../fixtures/net/ends.stdout")),
    ] {
        let out = net_program(&[], name).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{name}");
    }
}

#[test]
fn idle_connections_hold_little_of_the_heap() {
    let out = net_program(&["--max-heap", "1M"], "parked")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "220\n");
}

#[test]
fn a_wait_for_input_and_a_socket_ends_on_either() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::process::Stdio;

    let mut child = net_program(&[], "joint")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut next = || lines.next().unwrap().unwrap();
    let port: u16 = next().parse().unwrap();
    let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
    socket.write_all(b"socket\n").unwrap();
    assert_eq!(next(), r#"ok("socket")"#);
    stdin.write_all(b"typed\n").unwrap();
    assert_eq!(next(), r#"ok("typed")"#);
    socket.write_all(b"again\n").unwrap();
    assert_eq!(next(), r#"ok("again")"#);
    assert!(child.wait().unwrap().success());
}

/// The `websocket-client-micro` fixture against the raw scripted peer, both on the micro VM: the handshake
/// (pure SHA-1/Base64 accept, `NetRandom` key), two masked text messages echoed (the short and the 16-bit
/// length forms), and the close handshake. Lines synchronize the two programs; no time is waited out.
#[test]
fn websocket_client_talks_to_the_raw_peer() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/net");
    let binary = env!("CARGO_BIN_EXE_agentica-micro");
    let mut peer = Command::new(binary)
        .args(["run", "--"])
        .arg(root.join("raw_peer.agcb"))
        .args(["echo", "echo", "expect"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut peer_lines = BufReader::new(peer.stdout.take().unwrap()).lines();
    let port = peer_lines
        .next()
        .unwrap()
        .unwrap()
        .strip_prefix("listening on ")
        .unwrap()
        .to_string();

    let out = Command::new(binary)
        .args(["run", "--"])
        .arg(root.join("ws_client.agcb"))
        .arg(&port)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "client: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "got hello micro\ngot2 200 xxx\nclient done\n"
    );

    let echoed: Vec<String> = peer_lines.map(|line| line.unwrap()).collect();
    assert!(peer.wait().unwrap().success());
    assert_eq!(echoed.len(), 3, "{echoed:?}");
    assert!(echoed[0].contains("op=1"), "{}", echoed[0]);
    assert!(echoed[0].contains("masked=true"), "{}", echoed[0]);
    assert!(
        echoed[0].ends_with("payload=68656c6c6f206d6963726f"),
        "{}",
        echoed[0]
    );
    assert!(
        echoed[1].ends_with(&format!("payload={}", "78".repeat(200))),
        "{}",
        echoed[1]
    );
    assert_eq!(echoed[2], "frame op=8 fin=true masked=true payload=03e8");
}

#[test]
fn the_end_of_a_run_waits_for_the_write_buffer() {
    use std::io::Read;
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let mut child = net_program(&[], "leave").arg(port).spawn().unwrap();
    let (mut socket, _) = listener.accept().unwrap();
    // More than the system holds for a peer that does not read.
    std::thread::sleep(Duration::from_millis(100));
    let mut got = Vec::new();
    socket.read_to_end(&mut got).unwrap();
    assert_eq!(got.len(), 16_777_216);
    assert!(child.wait().unwrap().success());
}

/// Linux drops the connects to a listener whose queue is full, and tries again
/// for about two minutes.
#[test]
#[cfg(target_os = "linux")]
fn a_connect_with_no_answer_holds_neither_the_program_nor_its_end() {
    use std::net::{TcpListener, TcpStream};
    use std::os::fd::AsRawFd;
    use std::time::Instant;

    unsafe extern "C" {
        fn listen(socket: i32, backlog: i32) -> i32;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    // SAFETY: `listen` takes a live descriptor and no memory.
    assert_eq!(unsafe { listen(listener.as_raw_fd(), 0) }, 0);
    let address = listener.local_addr().unwrap();
    let _full = TcpStream::connect(address).unwrap();

    let start = Instant::now();
    let port = address.port().to_string();
    let out = net_program(&[], "silent")
        .args(["127.0.0.1", &port])
        .output()
        .unwrap();
    let expected = include_str!("../../../../fixtures/net/silent.stdout");
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    assert!(start.elapsed() < Duration::from_secs(45), "waited");
}

#[test]
#[cfg(target_os = "linux")]
fn closed_connections_leave_no_thread_and_no_descriptor() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    use std::time::Instant;

    let mut child = net_program(&[], "churn")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let process = Path::new("/proc").join(child.id().to_string());
    let held = || ["task", "fd"].map(|folder| fs::read_dir(process.join(folder)).unwrap().count());
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    stdin.write_all(b"go\n").unwrap();
    assert_eq!(lines.next().unwrap().unwrap(), "ready");
    let before = held();
    stdin.write_all(b"go\n").unwrap();
    assert_eq!(lines.next().unwrap().unwrap(), "done");
    let end = Instant::now() + Duration::from_secs(60);
    while held() != before {
        assert!(Instant::now() < end, "{before:?} became {:?}", held());
        std::thread::sleep(Duration::from_millis(20));
    }
    stdin.write_all(b"go\n").unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn link_runs_and_joins_native_vms() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/link");
    for (fixture, mode, code, stdout, diagnostic) in [
        ("demo", "test", 0, "1007\n", ""),
        (
            "lifecycle",
            "crash",
            0,
            "link.crashed\n",
            "RUNTIME-INDEX-OUT-OF-RANGE",
        ),
        (
            "lifecycle",
            "heap",
            0,
            "link.crashed\n",
            "RUNTIME-HEAP-LIMIT",
        ),
        (
            "lifecycle",
            "shutdown",
            23,
            "child asleep\nchild busy\nfirst done",
            "",
        ),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
            .args(["run", "--max-heap", "64K", "--"])
            .arg(dir.join(format!("{fixture}.agcb")))
            .arg(mode)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{mode}: {stderr}");
        assert!(
            stderr == diagnostic || (!diagnostic.is_empty() && stderr.contains(diagnostic)),
            "{mode}: {stderr}"
        );
        let text = String::from_utf8(out.stdout).unwrap();
        let mut lines: Vec<_> = text.lines().collect();
        lines.sort_unstable();
        assert_eq!(
            lines,
            stdout.lines().collect::<Vec<_>>(),
            "{mode}: {text:?}"
        );
    }
}

/// It is 300 KB, and the heap of the program has room for 64.
#[test]
fn a_line_with_no_end_comes_out_whole_beside_link() {
    let fixture = "../../../fixtures/link/long-line.agcb";
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--max-heap", "64K", "--"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(out.status.code(), Some(0));
    let line: String = (10000..60000).map(|i| format!("{i} ")).collect();
    assert!(out.stdout == format!("true\n{line}").as_bytes());
}

#[test]
fn http_wire_matches_official_vm() {
    let out = net_program(&[], "http_wire").output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = include_str!("../../../../fixtures/net/http_wire.stdout");
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

#[test]
fn http_client_end_to_end() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;
    use std::time::Instant;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let (stop, stopped) = std::sync::mpsc::channel();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let read_req = |reader: &mut BufReader<std::net::TcpStream>| -> Option<(String, usize)> {
            let mut first = String::new();
            if reader.read_line(&mut first).ok()? == 0 {
                return None;
            }
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).ok()? == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            if content_len > 0 {
                let mut body = vec![0u8; content_len];
                reader.read_exact(&mut body).ok()?;
            }
            Some((first, content_len))
        };

        let keep_alive = ["/keep1", "/keep2", "/head", "/gzip"];
        while Instant::now() < deadline {
            let (mut stream, _) = match listener.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    let wait = stopped.recv_timeout(Duration::from_millis(5));
                    if !matches!(wait, Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
                        break;
                    }
                    continue;
                }
                Err(error) => panic!("accept: {error}"),
            };
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            stream.set_read_timeout(Some(remaining)).unwrap();
            stream.set_write_timeout(Some(remaining)).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut kept = 0;
            while let Some((line, len)) = read_req(&mut reader) {
                let path = line.split_whitespace().nth(1).unwrap_or("");
                if keep_alive.contains(&path) || (kept > 0 && kept < keep_alive.len()) {
                    assert_eq!(
                        Some(&path),
                        keep_alive.get(kept),
                        "keep-alive socket request order"
                    );
                    kept += 1;
                }
                match path {
                    "/get" => {
                        let _ =
                            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello");
                    }
                    "/post" => {
                        let body = format!("len={len}");
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    "/chunked" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nab\xC3\r\n2\r\n\xB1z\r\n0\r\nX-Tr: 1\r\n\r\n",
                        );
                    }
                    "/no-length" => {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\neof-body");
                        break;
                    }
                    "/status404" => {
                        let _ = stream
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnope");
                    }
                    "/redirect" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n",
                        );
                    }
                    "/keep1" => {
                        let _ =
                            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\none");
                    }
                    "/keep2" => {
                        let _ =
                            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\ntwo");
                    }
                    "/head" => {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n");
                    }
                    "/gzip" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 3\r\n\r\n\x1f\x8b\x08",
                        );
                    }
                    "/bad-chunk" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\naXX",
                        );
                        break;
                    }
                    "/early-close" => {
                        let _ = stream.write_all(b"HTTP/1.1 200 ");
                        break;
                    }
                    _ => break,
                }
            }
            assert!(
                kept == 0 || kept == keep_alive.len(),
                "keep-alive socket closed early"
            );
        }
    });

    let base = format!("http://127.0.0.1:{port}");
    let mut child = net_program(&[], "http_client")
        .arg(base)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut timed_out = false;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            timed_out = true;
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = child.wait_with_output().unwrap();
    let _ = stop.send(());
    server.join().unwrap();
    assert!(!timed_out, "HTTP client exceeded the test deadline");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = "\
get: 200 hello
post: 200 len=5
chunked: 200 ab\u{00f1}z
no_length: 200 eof-body
error_status: 404 nope
redirect: 302 [\"/next\"]
keep1: 200 one
keep2: 200 two
head: 200 len=0
gzip: 200 enc=[\"gzip\"] bytes=[31, 139, 8]
bad_chunk: error(http.protocol, some(400))
early_close: error(http.closed, none)
";
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

/// The programs of `fixtures/bench/`, with what the pinned `agentica run`
/// prints for one round.
const BENCHES: [(&str, &str); 9] = [
    ("app", "app 20: 6213 15\n"),
    ("calls", "calls 1: 951253032\n"),
    ("draw", "draw 10: 951423\n"),
    ("floats", "floats 5000: 626 10402\n"),
    ("lists", "lists 1: 478748873\n"),
    ("maps", "maps 1: 507733\n"),
    ("strings", "strings 60: 2837\n"),
    ("structs", "structs 10: 99999880\n"),
    ("world", "world 20: 73 7990 69\n"),
];

#[test]
fn the_benchmark_programs_print_what_the_c_vm_prints() {
    for (name, stdout) in BENCHES {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/bench")
            .join(format!("{name}.agcb"));
        let out = run(
            &["run", "--", file.to_str().unwrap()],
            std::process::Stdio::piped(),
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), stdout);
    }
}
