//! The dependency rule of the workspace (docs/design.md, section 2). The graph
//! comes from `cargo tree --target all --all-features`, so a dependency behind a
//! target, a feature or a table is seen. A crate missing from `RULES` fails.
//! The crates the workspace excludes (`EXCLUDED`, each its own workspace) are
//! read the same way, through their manifests.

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
    ("micro-board", "adapters/board", &["micro-vm", "micro-ports"]),
    ("micro-canvas", "adapters/canvas", &["micro-hosted", "micro-ports"]),
    ("micro-link", "adapters/link", &["micro-vm", "micro-ports"]),
    ("micro-hosted", "adapters/hosted", &["micro-board", "micro-vm", "micro-ports", "micro-link"]),
    ("micro-native", "adapters/native", &["micro-hosted", "micro-vm", "micro-ports"]),
    ("micro-wasi", "adapters/wasi", &["micro-hosted", "micro-vm", "micro-ports"]),
    ("micro-vulkan", "adapters/vulkan", &["micro-canvas"]),
    ("micro-vorbis", "adapters/vorbis", &[]),
    ("micro-android", "adapters/android", &["micro-canvas", "micro-hosted", "micro-link", "micro-vm", "micro-ports", "micro-vulkan"]),
    ("micro-ios", "adapters/ios", &["micro-canvas", "micro-hosted", "micro-link", "micro-vm", "micro-ports", "micro-vorbis", "micro-vulkan"]),
    ("micro-browser", "adapters/browser", &["micro-canvas", "micro-hosted", "micro-link", "micro-vm", "micro-ports"]),
    ("micro-esp32s3", "adapters/esp32s3", &["micro-board", "micro-vm", "micro-ports"]),
    ("micro-pico", "adapters/pico", &["micro-vm", "micro-ports"]),
    ("micro-qemu", "adapters/qemu", &["micro-board", "micro-vm", "micro-ports"]),
    ("micro-testkit", "testkit", &["micro-ports"]),
    ("micro-tests", "tests", &["micro-testkit", "micro-vm", "micro-format"]),
];

/// Outside crates, as (crate that uses it, name). The policy is in AGENTS.md.
/// The platform crates of a board adapter are allowed for that crate only.
#[rustfmt::skip]
const EXTERNAL: &[(&str, &str)] = &[
    ("micro-builtins", "libm"),
    ("micro-esp32s3", "critical-section"),
    ("micro-esp32s3", "embedded-alloc"),
    ("micro-esp32s3", "esp-bootloader-esp-idf"),
    ("micro-esp32s3", "embedded-graphics"),
    ("micro-esp32s3", "embedded-hal"),
    ("micro-esp32s3", "esp-hal"),
    ("micro-esp32s3", "mipidsi"),
    ("micro-qemu", "cortex-m"),
    ("micro-qemu", "cortex-m-rt"),
    ("micro-qemu", "cortex-m-semihosting"),
    ("micro-qemu", "embedded-alloc"),
];

/// The external crates that only the tests of a crate may use.
const DEV_EXTERNAL: &[(&str, &str)] = &[("micro-vulkan", "ash")];

/// The crates that may have a build script. That of `vorbis` compiles its C file.
const BUILD_SCRIPTS: &[&str] = &["adapters/esp32s3", "adapters/qemu", "adapters/vorbis"];

/// The crates with a workspace of their own, which the root excludes.
const EXCLUDED: &[&str] = &["crates/adapters/esp32s3", "crates/adapters/qemu"];

/// Every crate of a workspace with its folder and its direct dependencies.
type Graph = BTreeMap<String, (String, Vec<String>)>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("root")
}

/// `--offline` needs the sources of every target's crates in the cargo home:
/// run `cargo fetch --locked` once when a crate for one target only appears
/// (`just test` fetches those of the excluded crates).
fn graph(workspace: &Path, kinds: &str) -> Graph {
    graph_of(workspace, None, kinds)
}

/// The graph of the workspace in `dir`, or of the one of `manifest` (run from
/// `dir`, so folders are under `dir` too).
fn graph_of(dir: &Path, manifest: Option<&Path>, kinds: &str) -> Graph {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let args = [
        "tree",
        "--workspace",
        "--locked",
        "--offline",
        "--target",
        "all",
    ];
    let mut command = Command::new(cargo);
    if let Some(manifest) = manifest {
        command.arg("tree").arg("--manifest-path").arg(manifest);
        command.args(&args[1..]);
    } else {
        command.args(args);
    }
    let out = command
        .current_dir(dir)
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
        dir.to_str().unwrap_or(""),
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
/// edge that is not allowed, a dev edge that is not to the testkit nor listed.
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
            if !DEV_EXTERNAL.contains(&(name.as_str(), dep.as_str())) {
                out.push(format!("{name} dev-depends on {dep}"));
            }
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
fn the_excluded_crates_follow_the_dependency_rule() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("Cargo.toml");
    assert_eq!(
        workspace_lists(&manifest).1,
        EXCLUDED,
        "EXCLUDED is the root's exclude"
    );
    let (mut prod, mut dev) = (Graph::new(), Graph::new());
    for folder in EXCLUDED {
        let manifest = root().join(folder).join("Cargo.toml");
        prod.extend(graph_of(&root(), Some(&manifest), "normal,build"));
        dev.extend(graph_of(&root(), Some(&manifest), "dev"));
    }
    assert_eq!(prod.len(), EXCLUDED.len(), "{prod:?}");
    let found = violations(&prod, &dev);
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

/// Strip `#` comments outside string literals.
fn strip_toml_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let mut quote: Option<char> = None;
        let mut escaped = false;
        for ch in line.chars() {
            if let Some(q) = quote {
                out.push(ch);
                if escaped {
                    escaped = false;
                } else if q == '"' && ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
            } else if ch == '#' {
                break;
            } else {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                }
                out.push(ch);
            }
        }
        out.push('\n');
    }
    out
}

/// Extract `members` and `exclude` string arrays from `[workspace]` only.
fn workspace_lists(manifest: &str) -> (Vec<String>, Vec<String>) {
    let clean = strip_toml_comments(manifest);
    let mut in_workspace = false;
    let mut body = String::new();
    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_workspace = trimmed == "[workspace]";
            continue;
        }
        if in_workspace {
            body.push_str(line);
            body.push('\n');
        }
    }
    (
        parse_string_array(&body, "members"),
        parse_string_array(&body, "exclude"),
    )
}

fn parse_string_array(section: &str, key: &str) -> Vec<String> {
    let mut rest = section;
    let items_src = loop {
        let Some(pos) = rest.find(key) else {
            return Vec::new();
        };
        let before_ok = pos == 0
            || rest[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
        let after = rest[pos + key.len()..].trim_start();
        if before_ok && let Some(after_eq) = after.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(after_bracket) = after_eq.strip_prefix('[') {
                break after_bracket;
            }
        }
        rest = &rest[pos + key.len()..];
    };
    let mut items = Vec::new();
    let mut chars = items_src.chars();
    while let Some(ch) = chars.next() {
        match ch {
            ']' => break,
            '"' | '\'' => {
                let mut s = String::new();
                let mut escaped = false;
                for c in chars.by_ref() {
                    if escaped {
                        s.push(c);
                        escaped = false;
                    } else if ch == '"' && c == '\\' {
                        escaped = true;
                    } else if c == ch {
                        break;
                    } else {
                        s.push(c);
                    }
                }
                items.push(s);
            }
            _ => {}
        }
    }
    items
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let (mut pi, mut ti) = (0, 0);
    let (mut star_p, mut star_t) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_p
            && t[star_t] != b'/'
        {
            star_t += 1;
            ti = star_t;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn is_listed(patterns: &[String], folder: &str) -> bool {
    let path = format!("crates/{folder}");
    patterns.iter().any(|p| glob_match(p, &path))
}

fn crate_folders(crates_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(crates_dir).into_iter().flatten().flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "core" || name == "adapters" {
            for sub in fs::read_dir(entry.path()).into_iter().flatten().flatten() {
                if sub.path().is_dir() {
                    out.push(format!("{name}/{}", sub.file_name().to_string_lossy()));
                }
            }
        } else {
            out.push(name);
        }
    }
    out
}

fn core_crate_violations(
    folder: &str,
    lib_rs: &str,
    cargo_toml: &str,
    has_build_rs: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let has = |line: &str| lib_rs.lines().any(|l| l.trim() == line);
    if !has("#![no_std]") {
        out.push(format!("{folder}: missing #![no_std]"));
    }
    if !has("#![forbid(unsafe_code)]") {
        out.push(format!("{folder}: missing #![forbid(unsafe_code)]"));
    }
    if !cargo_toml.contains("[lints]\nworkspace = true") {
        out.push(format!("{folder}: workspace lints"));
    }
    if has_build_rs {
        out.push(format!("{folder} has a build script"));
    }
    out
}

/// Core crates are `no_std` and forbid `unsafe` (whole lines, so a comment does
/// not count) and use the workspace lints; every crate is a member or excluded.
#[test]
fn core_crates_are_no_std_and_every_crate_is_a_member() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("Cargo.toml");
    let (members, excluded) = workspace_lists(&manifest);
    for folder in crate_folders(&root().join("crates")) {
        assert!(
            RULES.iter().any(|r| r.1 == folder),
            "{folder} is not in RULES"
        );
        assert!(
            BUILD_SCRIPTS.contains(&folder.as_str())
                || !root()
                    .join("crates")
                    .join(&folder)
                    .join("build.rs")
                    .exists(),
            "{folder} has a build script"
        );
    }
    for (_, folder, _) in RULES {
        let dir = root().join("crates").join(folder);
        let listed = is_listed(&members, folder) || is_listed(&excluded, folder);
        assert_eq!(
            dir.exists(),
            listed,
            "crates/{folder}: a folder is a member or excluded"
        );
        if dir.exists() && folder.starts_with("core/") {
            let src = fs::read_to_string(dir.join("src/lib.rs")).expect("lib.rs");
            let toml = fs::read_to_string(dir.join("Cargo.toml")).expect("Cargo.toml");
            let bad = core_crate_violations(folder, &src, &toml, dir.join("build.rs").exists());
            assert!(bad.is_empty(), "{}", bad.join("\n"));
        }
    }
}

#[test]
fn dev_edge_rule_rejects_anything_but_testkit() {
    let bad = Graph::from([(
        "micro-vm".to_string(),
        ("crates/core/vm".to_string(), vec!["micro-diag".to_string()]),
    )]);
    assert_eq!(
        violations(&Graph::new(), &bad),
        vec!["micro-vm dev-depends on micro-diag"]
    );
    let ok = Graph::from([(
        "micro-vm".to_string(),
        (
            "crates/core/vm".to_string(),
            vec!["micro-testkit".to_string()],
        ),
    )]);
    assert!(violations(&Graph::new(), &ok).is_empty());
}

#[test]
fn core_line_checks_reject_missing_or_commented_attributes() {
    let ok_toml = "[package]\nname = \"x\"\n[lints]\nworkspace = true\n";
    assert!(
        core_crate_violations(
            "core/x",
            "#![no_std]\n#![forbid(unsafe_code)]\n",
            ok_toml,
            false
        )
        .is_empty()
    );
    assert!(
        !core_crate_violations(
            "core/x",
            "// #![no_std]\n#![forbid(unsafe_code)]\n",
            ok_toml,
            false
        )
        .is_empty()
    );
    assert!(
        !core_crate_violations(
            "core/x",
            "#![no_std]\n// #![forbid(unsafe_code)]\n",
            ok_toml,
            false
        )
        .is_empty()
    );
    assert_eq!(core_crate_violations("core/x", "", ok_toml, false).len(), 2);
}

#[test]
fn workspace_list_parser_ignores_comments_and_matches_globs() {
    let toml = r#"
# exclude = ["crates/core/vm"]
[workspace]
members = [
    "crates/core/*",
    # "crates/adapters/commented",
]
exclude = ["crates/adapters/esp32"]

[workspace.dependencies]
exclude = "not a workspace list"
"#;
    let (members, excluded) = workspace_lists(toml);
    assert!(is_listed(&members, "core/vm"));
    assert!(!is_listed(&members, "adapters/esp32"));
    assert!(!is_listed(&excluded, "core/vm"));
    assert!(!is_listed(&members, "adapters/commented"));
    assert!(is_listed(&excluded, "adapters/esp32"));
}
