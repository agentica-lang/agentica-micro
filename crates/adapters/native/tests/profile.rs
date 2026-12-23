//! The profile of a run, through the binary (`cargo test -p micro-native
//! --features profile --test profile`). The program is in
//! `fixtures/profile/`.
#![cfg(feature = "profile")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/profile")
        .join(name)
}

fn run(program: &str, env: &[(&str, &str)]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_agentica-micro"))
        .args(["run", "--"])
        .arg(fixture(program))
        .env_remove("AGENTICA_VM_TRACE")
        .env_remove("AGENTICA_VM_TRACE_FILE")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    String::from_utf8(out.stderr).unwrap()
}

/// The report with `_` for what a clock or a faster VM changes, and the
/// builtins, which it ranks by time, by name.
fn stable(report: &str) -> String {
    let mut lines: Vec<String> = report
        .lines()
        .map(|line| {
            let words = line.split(' ').map(|word| match word.split_once('=') {
                Some((key @ ("wall_ms" | "builtin_ms" | "us" | "clones" | "drops"), _)) => {
                    format!("{key}=_")
                }
                _ => word.to_string(),
            });
            words.collect::<Vec<_>>().join(" ")
        })
        .collect();
    let is_builtin = |line: &String| line.starts_with("profile builtin ");
    let first = lines.iter().position(is_builtin).unwrap();
    let count = lines.iter().filter(|line| is_builtin(line)).count();
    lines[first..first + count].sort();
    lines.join("\n") + "\n"
}

#[test]
fn a_run_reports_its_counts() {
    const ON: (&str, &str) = ("AGENTICA_VM_TRACE", "profile");
    const FILE: &str = "AGENTICA_VM_TRACE_FILE";
    let report = run("counts.agcb", &[ON, (FILE, "")]);
    if std::env::var("MICRO_BLESS").is_ok_and(|v| v == "1") {
        assert!(std::env::var_os("CI").is_none(), "MICRO_BLESS in CI");
        fs::write(fixture("counts.profile"), stable(&report)).unwrap();
    }
    let expected = fs::read_to_string(fixture("counts.profile")).unwrap();
    assert_eq!(stable(&report), expected, "{report}");
    assert!(
        report.contains(" clones=37 drops=37 name=const\n"),
        "{report}"
    );
    assert_eq!(run("counts.agcb", &[]), "", "only when asked");

    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("counts.profile");
    let _ = fs::remove_file(&path);
    let to_file = [ON, (FILE, path.to_str().unwrap())];
    assert_eq!(run("counts.agcb", &to_file), "");
    assert_eq!(stable(&fs::read_to_string(&path).unwrap()), expected);
}
