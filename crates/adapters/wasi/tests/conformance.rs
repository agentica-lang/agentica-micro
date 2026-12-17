//! Conformance runner for the WASI adapter (`wasm32-wasip1`) under `wasmtime`.
//!
//! Drives the built release module over `fixtures/conformance/` with `--json`
//! and the sidecars (`.args`, `.stdin`, `.max-heap`, `--max-steps`), using the
//! same `micro_testkit::golden` rules as the native runner.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_testkit::golden::{self, Golden, Observed};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn pinned_wasmtime() -> (&'static str, &'static str) {
    let text = include_str!("../../../../.wasmtime-version").trim();
    let mut parts = text.split_whitespace();
    let ver = parts.next().expect(".wasmtime-version has version");
    let sha = parts.next().expect(".wasmtime-version has sha256");
    assert!(parts.next().is_none(), ".wasmtime-version has two fields");
    (ver, sha)
}

fn wasmtime_bin() -> PathBuf {
    let bin = std::env::var_os("WASMTIME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("wasmtime"));
    let out = Command::new(&bin)
        .arg("--version")
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "wasmtime is required at {} (set WASMTIME or add to PATH): {e}",
                bin.display()
            )
        });
    assert!(
        out.status.success(),
        "wasmtime --version failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let version = String::from_utf8_lossy(&out.stdout);
    let expected = pinned_wasmtime().0.trim_start_matches('v');
    assert!(
        version.split_whitespace().any(|tok| tok == expected),
        "expected wasmtime {expected} (from .wasmtime-version), got: {}",
        version.trim()
    );
    bin
}

fn wasm_module(root: &Path) -> PathBuf {
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let module = target_dir.join("wasm32-wasip1/release/agentica-micro-wasi.wasm");
    assert!(
        module.is_file(),
        "missing release WASI module at {}; build with `cargo build --locked --release --target wasm32-wasip1 -p micro-wasi`",
        module.display()
    );
    module
}

fn observe_output(path: &Path, out: std::process::Output) -> Observed {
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

struct WasmRunner {
    wasmtime: PathBuf,
    module: PathBuf,
    root: PathBuf,
}

impl WasmRunner {
    fn new() -> Self {
        let root = workspace_root();
        let wasmtime = wasmtime_bin();
        let module = wasm_module(&root);
        Self {
            wasmtime,
            module,
            root,
        }
    }

    fn run(
        &self,
        prog: &Path,
        args: &[String],
        stdio: Stdio,
        max_steps: Option<u64>,
        max_heap: Option<&str>,
    ) -> Observed {
        let rel = prog.strip_prefix(&self.root).unwrap_or(prog);
        let mut command = Command::new(&self.wasmtime);
        command
            .current_dir(&self.root)
            .args(["run", "--dir=.", "--"])
            .arg(&self.module)
            .args(["run", "--json"]);
        if let Some(limit) = max_steps {
            command.arg("--max-steps").arg(limit.to_string());
        }
        if let Some(heap) = max_heap {
            command.arg("--max-heap").arg(heap);
        }
        command.arg("--").arg(rel).args(args).stdin(stdio);
        let out = command.output().unwrap();
        observe_output(prog, out)
    }
}

fn read_sidecars(path: &Path) -> Result<(Vec<String>, Option<String>), String> {
    let name = path.file_stem().unwrap().to_string_lossy();
    let args = match fs::read_to_string(path.with_extension("args")) {
        Ok(text) => golden::parse_args(&text).map_err(|e| format!("{name}: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("{name}: {e}")),
    };
    let max_heap = match fs::read_to_string(path.with_extension("max-heap")) {
        Ok(text) => Some(text.trim().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{name}: {e}")),
    };
    Ok((args, max_heap))
}

fn check_case_with<F>(path: &Path, expected_path: &Path, mut run_fn: F) -> Result<(), String>
where
    F: FnMut(&[String], Option<&Path>, Option<u64>, Option<&str>) -> Observed,
{
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let text = fs::read_to_string(expected_path).map_err(|e| format!("{name}: {e}"))?;
    let golden: Golden = golden::parse(&text).map_err(|e| format!("{name}: {e}"))?;
    let (args, max_heap) = read_sidecars(path)?;
    let stdin_path = path.with_extension("stdin");
    let stdin = stdin_path.exists().then_some(stdin_path.as_path());
    let limits = if golden::slow_sweep() {
        golden::sweep_limits(golden.steps)
    } else {
        golden::end_limits(golden.steps)
    };
    let runs: Vec<_> = limits
        .into_iter()
        .map(|limit| {
            (
                limit,
                run_fn(&args, stdin, Some(limit), max_heap.as_deref()),
            )
        })
        .collect();
    if let Some((_, last)) = runs.last() {
        golden::check(&golden, last).map_err(|e| format!("{name}: {e}"))?;
    }
    golden::check_sweep(&golden, &runs).map_err(|e| format!("{name} {e}"))
}

#[test]
fn pinned_wasmtime_version_is_valid() {
    let (v, sha) = pinned_wasmtime();
    assert!(v.starts_with('v'), "expected vX.Y.Z, got {v}");
    assert_eq!(sha.len(), 64, "expected 64-char sha256, got {sha}");
    assert!(
        sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "bad sha256: {sha}"
    );
}

#[test]
fn runner_fails_when_golden_output_differs() {
    let dir = std::env::temp_dir().join(format!("micro-wasi-mismatch-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let agcb = dir.join("case.agcb");
    let expected = dir.join("case.expected");
    fs::write(&agcb, b"").unwrap();
    fs::write(
        &expected,
        "{\n  \"exit\": 0,\n  \"code\": null,\n  \"steps\": 3,\n  \"stdout\": [\n    \"expected-line\",\n    \"\"\n  ],\n  \"stderr\": []\n}\n",
    )
    .unwrap();

    let err = check_case_with(&agcb, &expected, |_, _, limit, _| {
        let _ = limit;
        Observed {
            exit: 0,
            code: None,
            steps: None,
            stdout: "different-line\n".to_string(),
            stderr: String::new(),
        }
    })
    .unwrap_err();

    fs::remove_file(&agcb).unwrap();
    fs::remove_file(&expected).unwrap();
    fs::remove_dir(&dir).unwrap();
    assert!(err.contains("expected"), "unexpected error: {err}");
}

#[test]
#[ignore = "requires wasmtime and release wasm32-wasip1 build; run via `just wasi`"]
fn wasmtime_runner_fails_on_mismatched_golden() {
    let runner = WasmRunner::new();
    let agcb = runner
        .root
        .join("fixtures/conformance/system-exit-zero.agcb");
    let wrong =
        std::env::temp_dir().join(format!("micro-wasi-wrong-{}.expected", std::process::id()));
    fs::write(
        &wrong,
        "{\n  \"exit\": 0,\n  \"code\": null,\n  \"steps\": 10,\n  \"stdout\": [\"deliberately-wrong\", \"\"],\n  \"stderr\": []\n}\n",
    )
    .unwrap();

    let res = check_case_with(&agcb, &wrong, |args, stdin, limit, heap| {
        let stdio = match stdin {
            Some(file) => Stdio::from(fs::File::open(file).unwrap()),
            None => Stdio::null(),
        };
        runner.run(&agcb, args, stdio, limit, heap)
    });
    fs::remove_file(&wrong).unwrap();
    assert!(res.is_err(), "runner must fail on a mismatched golden");
}

#[test]
#[ignore = "requires wasmtime and release wasm32-wasip1 build; run via `just wasi`"]
fn stdin_file_dev_null_and_pipe_under_wasmtime() {
    let runner = WasmRunner::new();
    let prog = runner.root.join("fixtures/conformance/io-gets.agcb");
    let stdin_file = runner.root.join("fixtures/conformance/io-gets.stdin");
    let golden_text = fs::read_to_string(prog.with_extension("expected")).unwrap();
    let golden = golden::parse(&golden_text).unwrap();

    // 1. Stdin from a file.
    let from_file = runner.run(
        &prog,
        &[],
        Stdio::from(fs::File::open(&stdin_file).unwrap()),
        None,
        None,
    );
    golden::check(&golden, &from_file).unwrap();

    // 2. Stdin from /dev/null (immediate EOF, caught by io-gets.agc).
    let from_null = runner.run(&prog, &[], Stdio::null(), None, None);
    assert_eq!(from_null.exit, 0);
    assert_eq!(from_null.code, None);
    assert!(
        from_null
            .stdout
            .contains("IO.gets reached the end of input")
    );

    // 3. Stdin from a pipe.
    let rel = prog.strip_prefix(&runner.root).unwrap();
    let mut child = Command::new(&runner.wasmtime)
        .current_dir(&runner.root)
        .args(["run", "--dir=.", "--"])
        .arg(&runner.module)
        .args(["run", "--json", "--"])
        .arg(rel)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let bytes = fs::read(&stdin_file).unwrap();
    child.stdin.take().unwrap().write_all(&bytes).unwrap();
    let out = child.wait_with_output().unwrap();
    let from_pipe = observe_output(&prog, out);
    golden::check(&golden, &from_pipe).unwrap();
}

#[test]
#[ignore = "requires wasmtime and release wasm32-wasip1 build; run via `just wasi`"]
fn max_heap_limit_under_wasmtime() {
    let runner = WasmRunner::new();
    let prog = runner.root.join("fixtures/cli/heap-growth.agcb");

    let limited = runner.run(&prog, &[], Stdio::null(), None, Some("1M"));
    assert_eq!(limited.exit, 70);
    assert_eq!(limited.code.as_deref(), Some("RUNTIME-HEAP-LIMIT"));

    let allowed = runner.run(&prog, &[], Stdio::null(), None, Some("256M"));
    assert_eq!(allowed.exit, 0);
    assert_eq!(allowed.code, None);
}

/// Goldens skipped under WASI only, with the reason.
const NO_NETWORK: &str = "WASI preview 1 has no connect or listen, so TCP is unsupported";

const WASI_SKIP: &[(&str, &str)] = &[
    (
        "system-exit-255",
        "WASI preview 1 proc_exit accepts 0..126; wasmtime traps on others",
    ),
    ("tcp-close", NO_NETWORK),
    ("tcp-echo", NO_NETWORK),
    ("tcp-errors", NO_NETWORK),
    ("tcp-exit", NO_NETWORK),
    ("tcp-limits", NO_NETWORK),
    ("tcp-tasks", NO_NETWORK),
];

#[test]
#[ignore = "requires wasmtime and release wasm32-wasip1 build; run via `just wasi`"]
fn every_committed_golden_passes_under_wasmtime() {
    let runner = WasmRunner::new();
    let folder = runner.root.join("fixtures/conformance");
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "agcb"))
        .collect();
    paths.sort();
    for (name, reason) in WASI_SKIP {
        assert!(!reason.is_empty(), "WASI skip {name} needs a reason");
        assert!(
            folder.join(format!("{name}.agcb")).is_file(),
            "stale WASI skip: {name}"
        );
    }
    paths.retain(|p| {
        let stem = p.file_stem().unwrap().to_string_lossy();
        !WASI_SKIP.iter().any(|(name, _)| *name == stem)
    });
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
                        let expected = path.with_extension("expected");
                        let res = check_case_with(path, &expected, |args, stdin, limit, heap| {
                            let stdio = match stdin {
                                Some(file) => Stdio::from(fs::File::open(file).unwrap()),
                                None => Stdio::null(),
                            };
                            runner.run(path, args, stdio, limit, heap)
                        });
                        if let Err(err) = res {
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
        "{} golden(s) failed under wasmtime:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
