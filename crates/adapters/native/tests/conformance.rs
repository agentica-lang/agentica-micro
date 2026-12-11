//! The second conformance runner: the goldens of `fixtures/conformance/`
//! through the binary, with `--json` as the conformance check reads it (18.7 of
//! the format spec). The runner in process is `crates/tests/tests/golden.rs`;
//! both use the rules of `micro_testkit::golden`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_testkit::golden::{self, Golden, Observed};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/conformance")
}

fn run(path: &Path, args: &[String], stdin: Option<&[u8]>, limit: Option<u64>) -> Observed {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
    command.args(["run", "--json"]);
    if let Some(limit) = limit {
        command.arg("--max-steps").arg(limit.to_string());
    }
    command.arg("--").arg(path).args(args);
    let out = if let Some(bytes) = stdin {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(bytes).unwrap();
        child.wait_with_output().unwrap()
    } else {
        command.stdin(Stdio::null()).output().unwrap()
    };
    let exit = out
        .status
        .code()
        .unwrap_or_else(|| panic!("{path:?} ended by a signal: {:?}", out.status));
    let stderr = String::from_utf8(out.stderr).unwrap();
    let (stderr, code) = golden::split_diagnostic(exit, &stderr);
    Observed {
        exit,
        code,
        steps: None,
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr,
    }
}

fn check(path: &Path) -> Result<(), String> {
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let text =
        fs::read_to_string(path.with_extension("expected")).map_err(|e| format!("{name}: {e}"))?;
    let golden: Golden = golden::parse(&text).map_err(|e| format!("{name}: {e}"))?;
    let args = fs::read_to_string(path.with_extension("args"))
        .map_or_else(|_| Ok(vec![]), |text| golden::parse_args(&text))
        .map_err(|e| format!("{name}: {e}"))?;
    let stdin = fs::read(path.with_extension("stdin")).ok();
    let limits = if golden::slow_sweep() {
        golden::sweep_limits(golden.steps)
    } else {
        golden::end_limits(golden.steps)
    };
    let runs: Vec<_> = limits
        .into_iter()
        .map(|limit| (limit, run(path, &args, stdin.as_deref(), Some(limit))))
        .collect();
    if let Some((_, last)) = runs.last() {
        golden::check(&golden, last).map_err(|e| format!("{name}: {e}"))?;
    }
    golden::check_sweep(&golden, &runs).map_err(|e| format!("{name} {e}"))
}

#[test]
fn every_committed_golden_passes_through_the_binary() {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "agcb"))
        .collect();
    paths.sort();
    assert!(
        !paths.is_empty(),
        "a phase commits the goldens it makes pass"
    );
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(paths.len());
    let next = AtomicUsize::new(0);
    let failures: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut failed = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(i) else { break };
                        if let Err(err) = check(path) {
                            failed.push(err);
                        }
                    }
                    failed
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "{} golden(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
