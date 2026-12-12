#![cfg(target_os = "linux")]

use std::fs::OpenOptions;
use std::io::{Read, pipe};
use std::path::Path;
use std::process::{Command, Stdio};

fn run(name: &str, arg: &str, json: bool) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
    cmd.arg("run");
    if json {
        cmd.arg("--json");
    }
    cmd.arg(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/tasks")
            .join(format!("{name}.agcb")),
    )
    .arg(arg);
    cmd
}

fn failed(gone: bool) -> Stdio {
    if gone {
        let (_, writer) = pipe().unwrap();
        writer.into()
    } else {
        OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap()
            .into()
    }
}

fn merged_output(mut cmd: Command) -> String {
    let (mut reader, writer) = pipe().unwrap();
    let mut child = cmd
        .stdout(writer.try_clone().unwrap())
        .stderr(writer)
        .spawn()
        .unwrap();
    drop(cmd);
    let mut merged = String::new();
    reader.read_to_string(&mut merged).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(1));
    merged
}

#[test]
fn worker_output_matches_c_at_the_ring_boundary() {
    for json in [true, false] {
        let expected = |kind: &str| {
            let suffix = if json { "-json" } else { "" };
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../../fixtures/tasks/output_worker.{kind}{suffix}"
            )))
            .unwrap()
        };
        let report = expected("final");
        let records = report
            .split_once(if json {
                r#"{"code":"RUNTIME-INTERNAL""#
            } else {
                "output_worker.agc:1:1 error"
            })
            .unwrap()
            .0;
        for n in [8192, 65534, 65535, 65536] {
            let worker = || run("output_worker", &n.to_string(), json);
            let stdout = format!("{}\n", "X".repeat(n));
            for gone in [true, false] {
                let out = worker().stdout(failed(gone)).output().unwrap();
                let live = n + 1 > 65536;
                assert_eq!(
                    out.status.code(),
                    Some(if live && gone { 141 } else { 1 }),
                    "{n}"
                );
                let stack = expected("live");
                let want = match (live, gone) {
                    (true, true) => "",
                    (true, false) => &stack,
                    (false, true) => records,
                    (false, false) => &report,
                };
                assert_eq!(String::from_utf8_lossy(&out.stderr), want, "{n}");
                let out = worker().stderr(failed(gone)).output().unwrap();
                assert_eq!(out.status.code(), Some(1));
                assert_eq!(out.stdout, stdout.as_bytes());
            }
            let merged = merged_output(worker());
            assert_eq!(merged.strip_prefix(&stdout), Some(records));
        }
    }
}

#[test]
fn unread_crashes_leave_stdout_running() {
    let mut child = run("crash_wave", "20000", true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut line = [0; 6];
    stdout.read_exact(&mut line).unwrap();
    assert_eq!(&line, b"20000\n");
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = std::str::from_utf8(&out.stderr).unwrap();
    assert!(stderr.len() >= 1024 * 1024 + 65536);
    assert!(stderr.lines().all(|l| l.ends_with("\"task\":true}")));
}

#[test]
fn explicit_flush_reports_the_worker() {
    for gone in [true, false] {
        let out = run("output_flush", "", true)
            .stdout(failed(gone))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(if gone { 141 } else { 1 }));
        let expected: &[u8] = if gone {
            b""
        } else {
            include_bytes!("../../../../fixtures/tasks/output_flush.live-json")
        };
        assert_eq!(out.stderr, expected);
    }
}

#[test]
fn crash_wave_preserves_failures_and_merged_order() {
    let wave = || run("crash_wave", "3", true);
    for gone in [false, true] {
        let out = wave().stderr(failed(gone)).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stdout, b"3\n");
        let out = wave().stdout(failed(gone)).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let stderr = String::from_utf8(out.stderr).unwrap();
        let mut lines = stderr.lines();
        for _ in 0..3 {
            assert!(lines.next().unwrap().ends_with("\"task\":true}"));
        }
        assert!(
            lines
                .next()
                .unwrap()
                .starts_with("{\"unobserved_crashes\":3,")
        );
        if !gone {
            assert!(
                lines
                    .next()
                    .unwrap()
                    .contains("cannot write to standard output")
            );
        }
        assert!(lines.next().is_none());
    }
    let merged = merged_output(wave());
    assert!(merged.contains("\"task\":true}\n3\n{\"unobserved_crashes\":3,"));
}

#[test]
fn a_warning_that_needs_more_than_the_ring_sees_the_failure() {
    for size in ["65535", "65536", "70000"] {
        for task in ["main", "worker"] {
            for (end, code) in [("exit", 42), ("divide", 1)] {
                for json in [true, false] {
                    for gone in [true, false] {
                        let out = run("output_warn", size, json)
                            .args([task, end])
                            .stderr(failed(gone))
                            .output()
                            .unwrap();
                        let expected = if !gone {
                            1
                        } else if size == "65535" {
                            code
                        } else {
                            141
                        };
                        assert_eq!(
                            out.status.code(),
                            Some(expected),
                            "{size} {task} {end} json={json} gone={gone}"
                        );
                        assert!(out.stdout.is_empty());
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "waits for the 30 second flush deadline"]
fn unread_crashes_expire_at_shutdown() {
    let mut child = run("crash_wave", "20000", true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = [0; 6];
    child.stdout.take().unwrap().read_exact(&mut line).unwrap();
    assert_eq!(&line, b"20000\n");
    assert_eq!(child.wait().unwrap().code(), Some(1));
}

#[test]
fn separate_warnings_leave_stdout_buffered_and_merged_writes_stay_ordered() {
    let x = format!("{}\n", "X".repeat(100));
    let y = format!("{}\n", "Y".repeat(100));
    let z = format!("{}\n", "Z".repeat(100));
    for (end, code) in [("exit", 42), ("crash", 1), ("normal", 141)] {
        for (out_closed, err_closed) in [(true, false), (false, true), (true, true)] {
            let mut cmd = run("output_mixed", end, true);
            if out_closed {
                cmd.stdout(failed(true));
            }
            if err_closed {
                cmd.stderr(failed(true));
            }
            let out = cmd.output().unwrap();
            assert_eq!(
                out.status.code(),
                Some(code),
                "{end} stdout={out_closed} stderr={err_closed}"
            );
            if !out_closed {
                assert_eq!(out.stdout, format!("{x}{z}").as_bytes());
            }
            if !err_closed {
                let err = std::str::from_utf8(&out.stderr)
                    .unwrap()
                    .strip_prefix(&y)
                    .unwrap();
                if end == "crash" {
                    assert!(err.starts_with(r#"{"code":"RUNTIME-DIVISION-BY-ZERO""#));
                } else {
                    assert!(err.is_empty());
                }
            }
        }
        let (_, writer) = pipe().unwrap();
        let out = run("output_mixed", end, true)
            .stdout(writer.try_clone().unwrap())
            .stderr(writer)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{end} merged");
    }
    let merged = merged_output(run("output_mixed", "crash", true));
    assert!(merged.starts_with(&format!("{x}{y}{z}")));
}
