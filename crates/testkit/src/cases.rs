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

/// The folder of the workspace, so tests do not depend on the working directory.
fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Every `*.hex` of `fixtures/<dir>`, in name order, with its `.expect`. An
/// `.expect` without a `.hex` fails: it is a fixture someone forgot to delete.
pub fn hex_cases(dir: &str, macros: &[(&str, Vec<u8>)]) -> Vec<Case> {
    let folder = fixtures_root().join(dir);
    let names = |ext: &str| -> BTreeSet<String> {
        fs::read_dir(&folder)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", folder.display()))
            .map(|entry| entry.expect("directory entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == ext))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect()
    };
    let (hexes, expects) = (names("hex"), names("expect"));
    let orphans = orphans(&hexes, &expects);
    assert!(
        orphans.is_empty(),
        "no .hex for the .expect of: {orphans:?}"
    );
    hexes
        .iter()
        .map(|name| {
            let hex_path = folder.join(format!("{name}.hex"));
            let expect_path = folder.join(format!("{name}.expect"));
            let text = fs::read_to_string(&hex_path).expect("fixture is readable");
            let expect = fs::read_to_string(&expect_path)
                .unwrap_or_else(|e| panic!("missing {}: {e}", expect_path.display()));
            Case {
                name: name.clone(),
                bytes: hex::parse(&text, macros)
                    .unwrap_or_else(|e| panic!("{}: {e}", hex_path.display())),
                expect: expect.trim_end().to_string(),
                expect_path,
            }
        })
        .collect()
}

fn orphans(hexes: &BTreeSet<String>, expects: &BTreeSet<String>) -> Vec<String> {
    expects.difference(hexes).cloned().collect()
}

/// `MICRO_CASE=name` keeps the row with exactly that name.
fn select<'a>(cases: &'a [Case], only: Option<&str>) -> Vec<&'a Case> {
    match only {
        None => cases.iter().collect(),
        Some(name) => cases.iter().filter(|c| c.name == name).collect(),
    }
}

fn is_bless(value: Option<&str>) -> bool {
    value == Some("1")
}

/// Runs every row and fails once, listing all the rows that differ. An empty
/// table fails too, so a moved folder cannot make a test pass by testing nothing.
///
/// `MICRO_CASE=name` runs one row. `MICRO_BLESS=1` writes the actual output
/// into the `.expect` files that differ; the author reads the diff before
/// committing. It is refused when `CI` is set.
pub fn check_cases(cases: &[Case], run: impl Fn(&Case) -> String) {
    assert!(!cases.is_empty(), "no fixture cases found");
    let only = std::env::var("MICRO_CASE").ok();
    let selected = select(cases, only.as_deref());
    assert!(!selected.is_empty(), "no case named {only:?}");
    let bless = is_bless(std::env::var("MICRO_BLESS").ok().as_deref());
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
            eprintln!("blessed {}: {got:?}", case.name);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn case(name: &str) -> Case {
        Case {
            name: name.to_string(),
            bytes: Vec::new(),
            expect: String::new(),
            expect_path: PathBuf::new(),
        }
    }

    #[test]
    fn an_expect_without_a_hex_is_an_orphan() {
        let set = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        assert_eq!(orphans(&set(&["a", "b"]), &set(&["a", "c"])), ["c"]);
    }

    #[test]
    fn only_one_blesses() {
        assert!(is_bless(Some("1")));
        assert!(!is_bless(Some("0")));
        assert!(!is_bless(Some("")));
        assert!(!is_bless(None));
    }

    #[test]
    fn case_filter_matches_the_exact_name() {
        let cases = [case("format-5"), case("format-7")];
        assert_eq!(select(&cases, Some("format-5")).len(), 1);
        assert_eq!(select(&cases, Some("format")).len(), 0);
        assert_eq!(select(&cases, None).len(), 2);
    }
}
