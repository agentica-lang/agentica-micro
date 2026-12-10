//! The goldens that a phase committed in `fixtures/conformance/`, run in
//! process on `FakeHost` (18.7 of the format spec): each must be in the `core`
//! profile by its row of the MANIFEST, give its exit code, stdout, stderr,
//! diagnostic code and steps, and give the golden outcome or stop at
//! `RUNTIME-STEP-LIMIT` with a prefix of it under `--max-steps`.
//!
//! `MICRO_GOLDEN_DIR=<dir>` runs the `.agcb` and `.expected` of that folder
//! instead and only reports which pass (how a phase picks the goldens it adds).

use std::fs;
use std::path::{Path, PathBuf};

use micro_testkit::FakeHost;
use micro_testkit::golden::{self, Golden, Observed};
use micro_vm::{Exit, Run, Status, TURN_STEPS, Vm};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/conformance")
}

fn run(bytes: &[u8], limit: Option<u64>) -> Observed {
    let mut vm = Vm::load(bytes).unwrap();
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let mut host = FakeHost::new();
    let status = loop {
        match vm.run(&mut host, TURN_STEPS) {
            Status::Yielded => {}
            other => break other,
        }
    };
    let (exit, code) = match status {
        Status::Finished(Exit::Code(raw)) => (u8::try_from(raw).map_or(0, i32::from), None),
        Status::Finished(Exit::Failed(d)) => (1, Some(d.code.as_str().to_string())),
        other => panic!("{other:?}"),
    };
    Observed {
        exit,
        code,
        steps: Some(vm.steps()),
        stdout: String::from_utf8(host.stdout().to_vec()).unwrap(),
        stderr: String::from_utf8(host.stderr().to_vec()).unwrap(),
    }
}

fn check(name: &str, bytes: &[u8], golden: &Golden) -> Result<(), String> {
    golden::check(golden, &run(bytes, None)).map_err(|e| format!("{name}: {e}"))?;
    for limit in golden::sweep_limits(golden.steps) {
        golden::check_limited(golden, &run(bytes, Some(limit)))
            .map_err(|e| format!("{name} --max-steps {limit}: {e}"))?;
    }
    Ok(())
}

fn goldens(dir: &Path) -> Vec<(String, Vec<u8>, Golden)> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            e.unwrap()
                .path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .filter(|n| dir.join(format!("{n}.agcb")).is_file())
        .collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|n| {
            let bytes = fs::read(dir.join(format!("{n}.agcb"))).unwrap();
            let text = fs::read_to_string(dir.join(format!("{n}.expected"))).unwrap();
            let golden = golden::parse(&text).unwrap_or_else(|e| panic!("{n}.expected: {e}"));
            (n, bytes, golden)
        })
        .collect()
}

#[test]
fn every_committed_golden_passes_in_process() {
    if let Some(dir) = std::env::var_os("MICRO_GOLDEN_DIR") {
        for (name, bytes, golden) in goldens(Path::new(&dir)) {
            let loads = Vm::load(&bytes).is_ok();
            let verdict = if loads {
                check(&name, &bytes, &golden)
            } else {
                Err("refused".into())
            };
            println!("{} {name}", if verdict.is_ok() { "pass" } else { "FAIL" });
        }
        return;
    }
    let manifest = fs::read_to_string(folder().join("MANIFEST")).unwrap();
    let all = goldens(&folder());
    assert!(!all.is_empty(), "a phase commits the goldens it makes pass");
    for (name, bytes, golden) in all {
        let row = manifest
            .lines()
            .find(|l| l.starts_with(&format!("{name}\t")))
            .unwrap_or_default();
        assert!(
            row.split('\t').nth(1) == Some("core"),
            "{name} is not a core golden"
        );
        for sidecar in ["args", "stdin", "env", "channel"] {
            assert!(
                !folder().join(format!("{name}.{sidecar}")).exists(),
                "{name}: {sidecar}"
            );
        }
        check(&name, &bytes, &golden).unwrap();
    }
}
