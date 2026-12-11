//! The dependency rule of the workspace (docs/design.md, section 2). The graph
//! comes from `cargo tree --target all --all-features`, so a dependency behind a
//! target, a feature or a table is seen. A crate missing from `RULES` fails.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// (crate, folder under `crates/`, the workspace crates it may use).
#[rustfmt::skip]
const RULES: &[(&str, &str, &[&str])] = &[
    ("micro-diag", "core/diag", &[]),
    ("micro-format", "core/format", &["micro-diag"]),
    ("micro-ports", "core/ports", &[]),
    ("micro-value", "core/value", &["micro-diag"]),
    ("micro-builtins", "core/builtins", &["micro-diag", "micro-ports", "micro-value"]),
    ("micro-vm", "core/vm", &["micro-builtins", "micro-diag", "micro-format", "micro-ports", "micro-value"]),
    ("micro-native", "adapters/native", &["micro-vm", "micro-ports"]),
    ("micro-wasi", "adapters/wasi", &["micro-vm", "micro-ports"]),
    ("micro-browser", "adapters/browser", &["micro-vm", "micro-ports"]),
    ("micro-esp32", "adapters/esp32", &["micro-vm", "micro-ports"]),
    ("micro-pico", "adapters/pico", &["micro-vm", "micro-ports"]),
    ("micro-testkit", "testkit", &["micro-ports"]),
    ("micro-tests", "tests", &["micro-testkit", "micro-vm", "micro-diag", "micro-format"]),
];

/// Outside crates, as (crate that uses it, name). The policy is in AGENTS.md.
const EXTERNAL: &[(&str, &str)] = &[("micro-builtins", "libm")];

/// Every crate of a workspace with its folder and its direct dependencies.
type Graph = BTreeMap<String, (String, Vec<String>)>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("root")
}

/// `--offline` needs the sources of every target's crates in the cargo home:
/// run `cargo fetch --locked` once when a crate for one target only appears.
fn graph(workspace: &Path, kinds: &str) -> Graph {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let args = [
        "tree",
        "--workspace",
        "--locked",
        "--offline",
        "--target",
        "all",
    ];
    let out = Command::new(cargo)
        .current_dir(workspace)
        .args(args)
        .args([
            "--all-features",
            "--prefix",
            "depth",
            "--no-dedupe",
            "-e",
            kinds,
        ])
        .output()
        .expect("cargo tree runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (text, prefix) = (
        String::from_utf8_lossy(&out.stdout),
        workspace.to_str().unwrap_or(""),
    );
    let mut graph = Graph::new();
    let mut current = String::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let depth = line.bytes().take_while(u8::is_ascii_digit).count();
        let name = line[depth..].split(' ').next().unwrap_or("").to_string();
        if &line[..depth] == "0" {
            let folder = line.split(" (").nth(1).and_then(|p| p.strip_prefix(prefix));
            let folder = folder
                .unwrap_or("")
                .trim_end_matches(')')
                .trim_start_matches('/');
            graph.insert(name.clone(), (folder.to_string(), Vec::new()));
            current = name;
        } else if &line[..depth] == "1" {
            graph.get_mut(&current).expect("a root first").1.push(name);
        }
    }
    graph
}

/// The breaches of the rule: an unknown crate, a crate in another folder, an
/// edge that is not allowed, a dev edge to anything but the testkit.
fn violations(prod: &Graph, dev: &Graph) -> Vec<String> {
    let mut out = Vec::new();
    for (name, (folder, deps)) in prod {
        let Some((_, want, allowed)) = RULES.iter().find(|r| r.0 == name) else {
            out.push(format!("{name} is not in RULES"));
            continue;
        };
        if folder != &format!("crates/{want}") {
            out.push(format!("{name} is in {folder}, RULES says crates/{want}"));
        }
        for dep in deps.iter().filter(|d| !allowed.contains(&d.as_str())) {
            if !EXTERNAL.contains(&(name.as_str(), dep.as_str())) {
                out.push(format!("{name} may not depend on {dep}"));
            }
        }
    }
    for (name, (_, deps)) in dev {
        for dep in deps.iter().filter(|d| *d != "micro-testkit") {
            out.push(format!("{name} dev-depends on {dep}"));
        }
    }
    out
}

#[test]
fn the_workspace_follows_the_dependency_rule() {
    let found = violations(&graph(&root(), "normal,build"), &graph(&root(), "dev"));
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_dependency_behind_a_target_a_feature_or_a_table_is_caught() {
    let dir = root().join("fixtures/architecture");
    let found = violations(&graph(&dir, "normal,build"), &Graph::new());
    for krate in ["micro-vm", "micro-format", "micro-diag"] {
        assert!(
            found.contains(&format!("{krate} may not depend on extra")),
            "{found:?}"
        );
    }
}

/// Core crates are `no_std` and forbid `unsafe` (whole lines, so a comment does
/// not count) and use the workspace lints; every crate is a member or excluded.
#[test]
fn core_crates_are_no_std_and_every_crate_is_a_member() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("Cargo.toml");
    let excluded = manifest
        .split("exclude")
        .nth(1)
        .unwrap_or("")
        .split(']')
        .next()
        .unwrap_or("");
    for group in ["core", "adapters"] {
        let entries = fs::read_dir(root().join("crates").join(group))
            .into_iter()
            .flatten();
        for entry in entries.flatten() {
            let name = format!("{group}/{}", entry.file_name().to_string_lossy());
            assert!(RULES.iter().any(|r| r.1 == name), "{name} is not in RULES");
        }
    }
    for (_, folder, _) in RULES {
        let dir = root().join("crates").join(folder);
        let listed =
            manifest.contains(&format!("\"crates/{folder}\"")) || excluded.contains(folder);
        assert_eq!(
            dir.exists(),
            listed,
            "crates/{folder}: a folder is a member or excluded"
        );
        if dir.exists() && folder.starts_with("core/") {
            let src = fs::read_to_string(dir.join("src/lib.rs")).expect("lib.rs");
            let toml = fs::read_to_string(dir.join("Cargo.toml")).expect("Cargo.toml");
            let has = |line: &str| src.lines().any(|l| l.trim() == line);
            assert!(
                has("#![no_std]") && has("#![forbid(unsafe_code)]"),
                "{folder}"
            );
            assert!(
                toml.contains("[lints]\nworkspace = true"),
                "{folder}: workspace lints"
            );
            assert!(
                !dir.join("build.rs").exists(),
                "{folder} has a build script"
            );
        }
    }
}
