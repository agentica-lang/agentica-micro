use std::fs;
use std::path::{Path, PathBuf};

use crate::hex;

/// One row of a table: `<name>.hex` is the input, `<name>.expect` the output.
pub struct Case {
    pub name: String,
    pub bytes: Vec<u8>,
    pub expect: String,
}

/// The folder of the workspace, so tests do not depend on the working directory.
fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Every `*.hex` of `fixtures/<dir>`, in name order, with its `.expect`.
pub fn hex_cases(dir: &str) -> Vec<Case> {
    let folder = fixtures_root().join(dir);
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", folder.display()))
        .map(|entry| entry.expect("directory entry").path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "hex"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let text = fs::read_to_string(path).expect("fixture is readable");
            let expect_path = path.with_extension("expect");
            let expect = fs::read_to_string(&expect_path)
                .unwrap_or_else(|e| panic!("missing {}: {e}", expect_path.display()));
            Case {
                name: path.file_stem().unwrap().to_string_lossy().into_owned(),
                bytes: hex::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
                expect: expect.trim_end().to_string(),
            }
        })
        .collect()
}

/// Runs every case and fails once, listing all the rows that differ. An empty
/// table fails too, so a moved folder cannot make a test pass by testing nothing.
pub fn check_cases(cases: &[Case], run: impl Fn(&Case) -> String) {
    assert!(!cases.is_empty(), "no fixture cases found");
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let got = run(case);
            (got != case.expect)
                .then(|| format!("  {}: expected {:?}, got {:?}", case.name, case.expect, got))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
