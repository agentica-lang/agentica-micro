use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::hex;

/// One row of a table: `<name>.hex` is the input, `<name>.expect` the output.
pub struct Case {
    pub name: String,
    pub bytes: Vec<u8>,
    pub expect: String,
    expect_path: PathBuf,
}

/// Every `*.hex` of `fixtures/<dir>`, in name order, with its `.expect`. An
/// `.expect` without a `.hex` fails: it is a fixture someone forgot to delete.
pub fn hex_cases(dir: &str, macros: &[(&str, Vec<u8>)]) -> Vec<Case> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(dir);
    let names = |ext: &str| -> BTreeSet<String> {
        fs::read_dir(&folder)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", folder.display()))
            .map(|entry| entry.expect("directory entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == ext))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect()
    };
    let (hexes, expects) = (names("hex"), names("expect"));
    let orphans: Vec<_> = expects.difference(&hexes).collect();
    assert!(
        orphans.is_empty(),
        "no .hex for the .expect of: {orphans:?}"
    );
    hexes
        .into_iter()
        .map(|name| {
            let hex_path = folder.join(format!("{name}.hex"));
            let expect_path = folder.join(format!("{name}.expect"));
            let text = fs::read_to_string(&hex_path).expect("fixture is readable");
            let expect = fs::read_to_string(&expect_path).expect("an .expect per .hex");
            Case {
                bytes: hex::parse(&text, macros)
                    .unwrap_or_else(|e| panic!("{}: {e}", hex_path.display())),
                expect: expect.trim_end().to_string(),
                name,
                expect_path,
            }
        })
        .collect()
}

/// Runs every row and fails once, listing all the rows that differ. An empty
/// table fails too. `MICRO_CASE=name` runs one row. `MICRO_BLESS=1` writes the
/// actual output into the `.expect` files that differ (not when `CI` is set).
pub fn check_cases(cases: &[Case], run: impl Fn(&Case) -> String) {
    assert!(!cases.is_empty(), "no fixture cases found");
    let only = std::env::var("MICRO_CASE").ok();
    let selected: Vec<&Case> = cases
        .iter()
        .filter(|c| only.as_deref().is_none_or(|name| c.name == name))
        .collect();
    assert!(!selected.is_empty(), "no case named {only:?}");
    let bless = std::env::var("MICRO_BLESS").is_ok_and(|v| v == "1");
    assert!(
        !(bless && std::env::var_os("CI").is_some()),
        "MICRO_BLESS is for a developer machine"
    );

    let mut failures = Vec::new();
    for case in &selected {
        let got = run(case);
        if got == case.expect {
            continue;
        }
        if bless {
            fs::write(&case.expect_path, format!("{got}\n")).expect("write .expect");
        } else {
            failures.push(format!(
                "  {}: expected {:?}, got {:?}",
                case.name, case.expect, got
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases failed:\n{}",
        failures.len(),
        selected.len(),
        failures.join("\n")
    );
}
