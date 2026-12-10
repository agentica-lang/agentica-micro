//! The command line through the binary: a file that loads exits 0, a refusal or
//! a bad command line exits 2. The files are the `.hex` rows of
//! `fixtures/cli/`, written under the target folder of the test run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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
    ("run --max-steps 100 --json -- ok a --json", 0, ""),
    ("run ok", 0, ""),
    ("run --max-steps 99999999999999999999 -- ok", 0, ""),
    (
        "run -- uint64",
        2,
        "invalid bytecode: UInt64 is not supported",
    ),
    (
        "run --json -- uint64",
        2,
        "invalid bytecode: UInt64 is not supported",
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
                "ok" | "uint64" | "bad-magic" => fixture(word).display().to_string(),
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
