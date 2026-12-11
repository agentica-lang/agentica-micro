//! The second conformance runner: the goldens of `fixtures/conformance/`
//! through the binary, with `--json` as the conformance check reads it (18.7 of
//! the format spec). The runner in process is `crates/tests/tests/golden.rs`;
//! both use the rules of `micro_testkit::golden`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use micro_testkit::golden::{self, Golden, Observed};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/conformance")
}

fn run(path: &Path, args: &[String], limit: Option<u64>) -> Observed {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentica-micro"));
    command.args(["run", "--json"]);
    if let Some(limit) = limit {
        command.arg("--max-steps").arg(limit.to_string());
    }
    let out = command.arg("--").arg(path).args(args).output().unwrap();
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

#[test]
fn every_committed_golden_passes_through_the_binary() {
    let mut count = 0;
    for entry in fs::read_dir(folder()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|x| x != "agcb") {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(path.with_extension("expected")).unwrap();
        let golden: Golden = golden::parse(&text).unwrap();
        let args = fs::read_to_string(path.with_extension("args"))
            .map_or_else(|_| Ok(vec![]), |text| golden::parse_args(&text))
            .unwrap();
        golden::check(
            &golden,
            &run(&path, &args, Some(golden::last_limit(golden.steps))),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        let runs: Vec<_> = golden::end_limits(golden.steps)
            .into_iter()
            .map(|limit| (limit, run(&path, &args, Some(limit))))
            .collect();
        golden::check_sweep(&golden, &runs).unwrap_or_else(|e| panic!("{name} {e}"));
        count += 1;
    }
    assert!(count > 0, "a phase commits the goldens it makes pass");
}
