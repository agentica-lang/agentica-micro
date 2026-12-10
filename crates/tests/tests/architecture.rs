//! The dependency direction of the workspace (docs/design.md, "Dependency
//! rule"). A crate that is not listed here fails, so a new crate states its place.

use std::fs;
use std::path::{Path, PathBuf};

/// (folder under `crates/`, the `micro-*` crates it may depend on).
const CORE: &[(&str, &[&str])] = &[
    ("core/format", &[]),
    ("core/heap", &[]),
    ("core/ports", &[]),
    ("core/builtins", &["micro-heap", "micro-ports"]),
    (
        "core/vm",
        &[
            "micro-format",
            "micro-heap",
            "micro-ports",
            "micro-builtins",
        ],
    ),
];
const ADAPTERS: &[&str] = &[
    "adapters/native",
    "adapters/wasi",
    "adapters/browser",
    "adapters/esp32",
    "adapters/pico",
];
const ADAPTER_MAY_USE: &[&str] = &["micro-vm", "micro-ports"];
const TESTKIT: (&str, &[&str]) = ("testkit", &["micro-ports"]);

/// Non-`micro-*` dependencies, as (crate folder, dependency). The policy is in AGENTS.md.
const EXTERNAL: &[(&str, &str)] = &[];

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The names under `[dependencies]` and `[dev-dependencies]` of a crate.
fn dependencies(folder: &str) -> (Vec<String>, Vec<String>) {
    let path = crates_dir().join(folder).join("Cargo.toml");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut deps, mut dev) = (Vec::new(), Vec::new());
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if let Some(name) = line.split(['=', '.']).next().map(str::trim) {
            match section {
                "[dependencies]" if !name.is_empty() => deps.push(name.to_string()),
                "[dev-dependencies]" if !name.is_empty() => dev.push(name.to_string()),
                _ => {}
            }
        }
    }
    (deps, dev)
}

fn lib_source(folder: &str) -> String {
    let path = crates_dir().join(folder).join("src/lib.rs");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn core_depends_inward_only() {
    for (folder, allowed) in CORE {
        let (deps, dev) = dependencies(folder);
        for dep in &deps {
            let ok = allowed.contains(&dep.as_str()) || EXTERNAL.contains(&(*folder, dep.as_str()));
            assert!(ok, "{folder} may not depend on {dep}");
        }
        for dep in &dev {
            assert_eq!(dep, "micro-testkit", "{folder} dev-depends on {dep}");
        }
    }
}

#[test]
fn core_is_no_std_and_safe() {
    for (folder, _) in CORE {
        let source = lib_source(folder);
        assert!(source.contains("#![no_std]"), "{folder} is not #![no_std]");
        assert!(
            source.contains("#![forbid(unsafe_code)]"),
            "{folder} does not forbid unsafe code"
        );
    }
}

#[test]
fn adapters_use_only_the_vm_and_the_ports() {
    for folder in ADAPTERS {
        let (deps, dev) = dependencies(folder);
        for dep in deps.iter().chain(&dev) {
            let ok = ADAPTER_MAY_USE.contains(&dep.as_str())
                || EXTERNAL.contains(&(*folder, dep.as_str()));
            assert!(ok, "{folder} may not depend on {dep}");
        }
    }
}

#[test]
fn testkit_knows_only_the_ports() {
    let (deps, dev) = dependencies(TESTKIT.0);
    assert!(dev.is_empty());
    for dep in &deps {
        assert!(
            TESTKIT.1.contains(&dep.as_str()),
            "testkit may not depend on {dep}"
        );
    }
}

#[test]
fn every_crate_folder_is_listed_here_and_in_the_workspace() {
    let root = fs::read_to_string(crates_dir().join("../Cargo.toml")).unwrap();
    let mut listed: Vec<String> = CORE.iter().map(|(f, _)| f.to_string()).collect();
    listed.extend(ADAPTERS.iter().map(|f| f.to_string()));
    listed.extend(["testkit".to_string(), "tests".to_string()]);
    for folder in &listed {
        assert!(
            root.contains(&format!("\"crates/{folder}\"")),
            "{folder} is not a workspace member"
        );
    }
    for group in ["core", "adapters"] {
        for entry in fs::read_dir(crates_dir().join(group)).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                listed.contains(&format!("{group}/{name}")),
                "{group}/{name} is not listed"
            );
        }
    }
}
