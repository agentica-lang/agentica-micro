//! The dependency direction of the workspace (docs/design.md, "Dependency
//! rule"). The graph comes from `cargo tree --target all --all-features`, so
//! every way to write a dependency is seen: a table, a target section, an
//! optional dependency, a transitive edge. A crate that is not in the table
//! below fails, so a new crate states its place.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, PartialEq)]
enum Ring {
    Core,
    Adapter,
    Testkit,
    Tests,
}

struct Rule {
    name: &'static str,
    folder: &'static str,
    ring: Ring,
    /// The workspace crates it may depend on (directly).
    may_use: &'static [&'static str],
}

const RULES: &[Rule] = &[
    Rule {
        name: "micro-diag",
        folder: "core/diag",
        ring: Ring::Core,
        may_use: &[],
    },
    Rule {
        name: "micro-format",
        folder: "core/format",
        ring: Ring::Core,
        may_use: &["micro-diag"],
    },
    Rule {
        name: "micro-ports",
        folder: "core/ports",
        ring: Ring::Core,
        may_use: &[],
    },
    Rule {
        name: "micro-value",
        folder: "core/value",
        ring: Ring::Core,
        may_use: &["micro-diag"],
    },
    Rule {
        name: "micro-builtins",
        folder: "core/builtins",
        ring: Ring::Core,
        may_use: &["micro-diag", "micro-ports", "micro-value"],
    },
    Rule {
        name: "micro-vm",
        folder: "core/vm",
        ring: Ring::Core,
        may_use: &[
            "micro-builtins",
            "micro-diag",
            "micro-format",
            "micro-ports",
            "micro-value",
        ],
    },
    Rule {
        name: "micro-native",
        folder: "adapters/native",
        ring: Ring::Adapter,
        may_use: &["micro-vm", "micro-ports"],
    },
    Rule {
        name: "micro-wasi",
        folder: "adapters/wasi",
        ring: Ring::Adapter,
        may_use: &["micro-vm", "micro-ports"],
    },
    Rule {
        name: "micro-browser",
        folder: "adapters/browser",
        ring: Ring::Adapter,
        may_use: &["micro-vm", "micro-ports"],
    },
    Rule {
        name: "micro-esp32",
        folder: "adapters/esp32",
        ring: Ring::Adapter,
        may_use: &["micro-vm", "micro-ports"],
    },
    Rule {
        name: "micro-pico",
        folder: "adapters/pico",
        ring: Ring::Adapter,
        may_use: &["micro-vm", "micro-ports"],
    },
    Rule {
        name: "micro-testkit",
        folder: "testkit",
        ring: Ring::Testkit,
        may_use: &["micro-ports"],
    },
    Rule {
        name: "micro-tests",
        folder: "tests",
        ring: Ring::Tests,
        may_use: &[
            "micro-testkit",
            "micro-vm",
            "micro-format",
            "micro-diag",
            "micro-ports",
        ],
    },
];

/// Crates that are not part of the workspace, as (crate that uses it, name).
/// Each crate it brings in must be listed too. The policy is in AGENTS.md.
const EXTERNAL: &[(&str, &str)] = &[];

#[derive(Default, Debug)]
struct Node {
    path: String,
    direct: BTreeSet<String>,
    all: BTreeSet<String>,
}

type Tree = BTreeMap<String, Node>;

/// Parses `cargo tree --prefix depth --no-dedupe`: one block per workspace
/// member, each line a depth number and `name vX (path)`.
fn parse_tree(text: &str, root: &str) -> Tree {
    let mut tree = Tree::new();
    let mut current = String::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let depth: usize = line[..digits].parse().expect("a depth");
        let mut words = line[digits..].split_whitespace();
        let name = words.next().expect("a name").to_string();
        let path = line
            .split(" (")
            .nth(1)
            .and_then(|p| p.strip_suffix(')'))
            .and_then(|p| p.strip_prefix(root))
            .map(|p| p.trim_start_matches('/').to_string());
        if depth == 0 {
            current = name.clone();
            tree.entry(name).or_default().path = path.unwrap_or_default();
        } else {
            let node = tree.get_mut(&current).expect("a root before its children");
            if depth == 1 {
                node.direct.insert(name.clone());
            }
            node.all.insert(name);
        }
    }
    tree
}

fn closure(name: &str) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    let mut todo: Vec<&str> = RULES
        .iter()
        .find(|r| r.name == name)
        .map_or(vec![], |r| r.may_use.to_vec());
    while let Some(next) = todo.pop() {
        if let Some(rule) = RULES.iter().find(|r| r.name == next)
            && out.insert(rule.name)
        {
            todo.extend(rule.may_use);
        }
    }
    out
}

fn external_ok(krate: &str, dep: &str) -> bool {
    EXTERNAL.contains(&(krate, dep))
}

/// All the violations of the dependency rule, as sentences.
fn violations(prod: &Tree, dev: &Tree) -> Vec<String> {
    let mut out = Vec::new();
    for (name, node) in prod {
        let Some(rule) = RULES.iter().find(|r| r.name == name) else {
            out.push(format!("{name} is not in the table of architecture.rs"));
            continue;
        };
        if node.path != format!("crates/{}", rule.folder) {
            out.push(format!(
                "{name} is in {:?}, the table says crates/{}",
                node.path, rule.folder
            ));
        }
        let reach = closure(name);
        for dep in &node.direct {
            let ok = rule.may_use.contains(&dep.as_str()) || external_ok(name, dep);
            if !ok {
                out.push(format!("{name} may not depend on {dep}"));
            }
        }
        for dep in &node.all {
            let ok = reach.contains(dep.as_str()) || external_ok(name, dep);
            if !ok && !node.direct.contains(dep) {
                out.push(format!("{name} reaches {dep}, which is outside its rule"));
            }
        }
    }
    for (name, node) in dev {
        let Some(rule) = RULES.iter().find(|r| r.name == name) else {
            continue;
        };
        for dep in &node.direct {
            let ok = match rule.ring {
                Ring::Core | Ring::Adapter => dep == "micro-testkit" || external_ok(name, dep),
                Ring::Testkit => false,
                Ring::Tests => true,
            };
            if !ok {
                out.push(format!("{name} dev-depends on {dep}"));
            }
        }
    }
    out
}

/// What a core manifest may not have: a build script, a proc macro, build
/// dependencies. Comments are skipped; `[dependencies.x]` tables are covered
/// by `cargo tree`, so only the keys below matter here.
fn manifest_problems(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
    {
        let key = line.split('=').next().unwrap_or("").trim();
        if key == "build" {
            out.push("a build script".to_string());
        }
        if key == "proc-macro" || key == "proc_macro" {
            out.push("a proc macro".to_string());
        }
        if line.starts_with("[build-dependencies") || line.contains(".build-dependencies") {
            out.push("build dependencies".to_string());
        }
    }
    out
}

/// The quoted entries of `exclude = [...]` in the root manifest.
fn excluded_folders(manifest: &str) -> Vec<String> {
    let text: String = manifest
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let Some(start) = text.find("exclude") else {
        return Vec::new();
    };
    let rest = &text[start..];
    let (Some(open), Some(close)) = (rest.find('['), rest.find(']')) else {
        return Vec::new();
    };
    rest[open + 1..close]
        .split(',')
        .map(|item| item.trim().trim_matches('"').to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

fn has_workspace_lints(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines
        .windows(2)
        .any(|w| w[0] == "[lints]" && w[1] == "workspace = true")
}

/// A whole trimmed line, so a comment or a string cannot satisfy the check.
fn has_line(source: &str, wanted: &str) -> bool {
    source.lines().any(|l| l.trim() == wanted)
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `--target all --all-features`: a dependency behind a target or a feature
/// is still a dependency. `--offline` needs the sources of every target's
/// crates in the cargo home (`cargo fetch --locked` once, when a crate that is
/// only for one target appears).
fn cargo_tree(workspace: &Path, kinds: &str) -> Tree {
    let root = workspace.canonicalize().expect("workspace root");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(&root)
        .args([
            "tree",
            "--workspace",
            "--locked",
            "--offline",
            "--target",
            "all",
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
        output.status.success(),
        "cargo tree: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    parse_tree(
        &String::from_utf8_lossy(&output.stdout),
        root.to_str().expect("utf-8 path"),
    )
}

#[test]
fn the_workspace_follows_the_dependency_rule() {
    let root = workspace_root();
    let found = violations(
        &cargo_tree(&root, "normal,build"),
        &cargo_tree(&root, "dev"),
    );
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn every_crate_under_crates_is_a_workspace_member() {
    let root_manifest = fs::read_to_string(workspace_root().join("Cargo.toml")).expect("manifest");
    let excluded = excluded_folders(&root_manifest);
    let members: BTreeSet<String> = cargo_tree(&workspace_root(), "normal,build")
        .into_values()
        .map(|n| n.path)
        .collect();
    let mut manifests = Vec::new();
    let mut todo = vec![workspace_root().join("crates")];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(&dir)
            .expect("readable folder")
            .map(|e| e.expect("entry").path())
        {
            if entry.is_dir() {
                todo.push(entry);
            } else if entry.file_name().is_some_and(|n| n == "Cargo.toml") {
                let folder = entry
                    .parent()
                    .expect("a folder")
                    .canonicalize()
                    .expect("path");
                let root = workspace_root().canonicalize().expect("root");
                manifests.push(
                    folder
                        .strip_prefix(root)
                        .expect("inside")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    for folder in manifests {
        let listed = members.contains(&folder) || excluded.iter().any(|e| folder.starts_with(e));
        assert!(
            listed,
            "{folder} has a Cargo.toml but is neither a member nor in `exclude`"
        );
    }
}

#[test]
fn core_crates_are_no_std_safe_and_use_the_workspace_lints() {
    for rule in RULES.iter().filter(|r| r.ring == Ring::Core) {
        let dir = workspace_root().join("crates").join(rule.folder);
        if !dir.exists() {
            continue;
        }
        let source = fs::read_to_string(dir.join("src/lib.rs")).expect("src/lib.rs");
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).expect("Cargo.toml");
        assert!(
            has_line(&source, "#![no_std]"),
            "{} is not #![no_std]",
            rule.name
        );
        assert!(
            has_line(&source, "#![forbid(unsafe_code)]"),
            "{} allows unsafe code",
            rule.name
        );
        assert!(
            has_workspace_lints(&manifest),
            "{} does not use [lints] workspace = true",
            rule.name
        );
        assert!(
            manifest_problems(&manifest).is_empty(),
            "{}: {:?}",
            rule.name,
            manifest_problems(&manifest)
        );
        assert!(
            !dir.join("build.rs").exists(),
            "{} has a build.rs",
            rule.name
        );
    }
}

fn tree(text: &str) -> Tree {
    parse_tree(text, "/w")
}

#[test]
fn a_core_crate_that_depends_outward_is_caught() {
    let prod = tree(
        "0micro-format v0.0.0 (/w/crates/core/format)\n1micro-vm v0.0.0 (/w/crates/core/vm)\n",
    );
    let found = violations(&prod, &Tree::new());
    assert!(
        found
            .iter()
            .any(|v| v == "micro-format may not depend on micro-vm"),
        "{found:?}"
    );
}

#[test]
fn an_external_crate_is_caught_even_when_it_is_transitive() {
    let prod = tree(
        "0micro-vm v0.0.0 (/w/crates/core/vm)\n1micro-ports v0.0.0 (/w/crates/core/ports)\n1serde v1.0.0\n2serde_derive v1.0.0 (proc-macro)\n",
    );
    let found = violations(&prod, &Tree::new());
    assert!(
        found.iter().any(|v| v.ends_with("depend on serde")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|v| v.contains("serde_derive")),
        "{found:?}"
    );
}

#[test]
fn an_adapter_may_not_use_the_format_directly() {
    let prod = tree(
        "0micro-wasi v0.0.0 (/w/crates/adapters/wasi)\n1micro-format v0.0.0 (/w/crates/core/format)\n",
    );
    let found = violations(&prod, &Tree::new());
    assert!(
        found
            .iter()
            .any(|v| v == "micro-wasi may not depend on micro-format"),
        "{found:?}"
    );
}

#[test]
fn a_dev_dependency_must_be_the_testkit() {
    let dev = tree(
        "0micro-vm v0.0.0 (/w/crates/core/vm)\n1micro-testkit v0.0.0 (/w/crates/testkit)\n1micro-format v0.0.0 (/w/crates/core/format)\n",
    );
    let found = violations(&Tree::new(), &dev);
    assert_eq!(found, ["micro-vm dev-depends on micro-format"]);
}

#[test]
fn a_crate_in_the_wrong_folder_or_missing_from_the_table_is_caught() {
    let prod = tree("0micro-vm v0.0.0 (/w/crates/vm)\n\n0micro-new v0.0.0 (/w/crates/new)\n");
    let found = violations(&prod, &Tree::new());
    assert!(
        found.iter().any(|v| v.contains("micro-vm is in")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|v| v.contains("micro-new is not in the table")),
        "{found:?}"
    );
}

#[test]
fn manifest_forms_that_a_line_search_would_miss_are_caught() {
    let table_form = "[package]\nname = \"x\"\nbuild = \"build.rs\"\n\n[build-dependencies.cc]\nversion = \"1\"\n\n[lib]\nproc-macro = true\n";
    assert_eq!(
        manifest_problems(table_form),
        ["a build script", "build dependencies", "a proc macro"]
    );
    assert!(manifest_problems("[dependencies]\n# build = \"x\"\n").is_empty());
}

#[test]
fn an_attribute_counts_only_as_a_whole_line() {
    assert!(has_line("//! doc\n  #![no_std]\nfn f() {}\n", "#![no_std]"));
    assert!(!has_line("// #![no_std]\n", "#![no_std]"));
    assert!(!has_line("let s = \"#![no_std]\";\n", "#![no_std]"));
    assert!(has_workspace_lints(
        "[package]\n\n[lints]\nworkspace = true\n"
    ));
    assert!(!has_workspace_lints("[lints]\n# workspace = true\n"));
}

#[test]
fn a_dependency_hidden_behind_a_target_a_feature_or_a_table_is_caught() {
    for case in ["target-only", "optional", "table-form"] {
        let dir = workspace_root().join("fixtures/architecture").join(case);
        let found = violations(&cargo_tree(&dir, "normal,build"), &Tree::new());
        assert!(
            found
                .iter()
                .any(|v| v == "micro-vm may not depend on extra"),
            "{case}: {found:?}"
        );
    }
}

#[test]
fn the_exclude_list_is_read_from_the_root_manifest() {
    let manifest = "[workspace]\nmembers = [\"a\"]\nexclude = [\n  \"crates/adapters/esp32\", # a board\n  \"crates/adapters/pico\",\n]\n";
    assert_eq!(
        excluded_folders(manifest),
        ["crates/adapters/esp32", "crates/adapters/pico"]
    );
    assert!(excluded_folders("[workspace]\nmembers = []\n").is_empty());
}
