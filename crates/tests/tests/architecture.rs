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
    ("micro-tests", "tests", &["micro-testkit", "micro-vm", "micro-format"]),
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

const ALLOC_PATTERNS: &[&str] = &[
    "Value::string(",
    "Value::list(",
    "Rc::new(",
    "Rc::from(",
    "String::from(",
    ".to_string(",
    "format!(",
    ".collect::<Vec",
    ".collect::<String",
    ".collect::<Rc",
    "vec![",
];

/// (file under `crates/core/`, line substring, worst-case unasked bytes; 0 = load/pre-run only).
const ALLOC_ALLOWLIST: &[(&str, &str, usize)] = &[
    ("value/src/value.rs", "Ok(Rc::new(value))", 128),
    ("value/src/value.rs", "Self(Repr::List(Rc::new(list)))", 64),
    ("value/src/value.rs", "Self(Repr::Map(Rc::new(map)))", 48),
    ("value/src/value.rs", "Self(Repr::Set(Rc::new(set)))", 48),
    (
        "value/src/result.rs",
        "Self(Repr::Result(Rc::new(ResultVal",
        56,
    ),
    ("value/src/list.rs", "Ok(Rc::from(items))", 1040),
    ("value/src/list.rs", "tail: Rc::from([]),", 16),
    (
        "value/src/list.rs",
        "Self::from(items.into_iter().collect::<Vec<_>>())",
        0,
    ),
    ("value/src/object.rs", "Rc::new(Self {", 0),
    (
        "builtins/src/float.rs",
        "Outcome::ErrorResult(\"number.range\", Value::string(message))",
        64,
    ),
    (
        "builtins/src/input.rs",
        "Value::string(\"IO.gets reached the end of input\")",
        48,
    ),
    (
        "builtins/src/convert.rs",
        "Outcome::ErrorResult(\"number.range\", Value::string(INT_RANGE))",
        64,
    ),
    (
        "builtins/src/range.rs",
        "Outcome::ErrorResult(\"argument\", Value::string(\"the range is empty\"))",
        34,
    ),
    (
        "builtins/src/result.rs",
        "kind: Value::string(\"error\"),",
        0,
    ),
    (
        "builtins/src/result.rs",
        "argument: Value::string(\"argument\"),",
        0,
    ),
    (
        "builtins/src/result.rs",
        "(true, _) => Ok(Value::string(String::new())),",
        16,
    ),
    (
        "vm/src/interp/object.rs",
        "owners.extend(program.enums.iter().map(|e| Rc::from(written(e.name))));",
        0,
    ),
    (
        "vm/src/interp.rs",
        "Constant::String(s) => Value::string(*s),",
        0,
    ),
    ("vm/src/interp.rs", "args: Value::list(List::new()),", 0),
    (
        "vm/src/interp.rs",
        "self.program_name = String::from(name);",
        0,
    ),
    (
        "vm/src/interp.rs",
        "List::try_build(args.len(), args.iter().map(|a| Value::string(a.as_ref())))",
        0,
    ),
    ("vm/src/interp.rs", "self.args = Value::list(items);", 0),
];

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn runtime_infallible_allocations_are_allowlisted_and_bounded() {
    const MAX_SITES_PER_INSTRUCTION: usize = 2;

    let core_dir = root().join("crates/core");
    let mut files = Vec::new();
    for entry in fs::read_dir(&core_dir).expect("crates/core") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            collect_rs_files(&path.join("src"), &mut files);
        }
    }
    files.sort();

    let mut seen = vec![false; ALLOC_ALLOWLIST.len()];
    let mut violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&core_dir)
            .expect("under core")
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&path).expect("read rs");
        for (idx, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("#[cfg(test)]") {
                break;
            }
            if trimmed.starts_with("//") {
                continue;
            }
            if ALLOC_PATTERNS.iter().any(|p| line.contains(p)) {
                if let Some((i, _)) = ALLOC_ALLOWLIST
                    .iter()
                    .enumerate()
                    .find(|(_, (file, needle, _))| *file == rel && line.contains(needle))
                {
                    seen[i] = true;
                } else {
                    violations.push(format!("{rel}:{}: {trimmed}", idx + 1));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "unallowlisted infallible allocations in core:\n{}",
        violations.join("\n")
    );
    for (i, (file, needle, _)) in ALLOC_ALLOWLIST.iter().enumerate() {
        assert!(seen[i], "stale ALLOC_ALLOWLIST entry: {file}: {needle}");
    }
    let max_bound = ALLOC_ALLOWLIST
        .iter()
        .map(|(_, _, b)| *b)
        .max()
        .unwrap_or(0);
    assert!(
        micro_vm::HEAP_MARGIN > max_bound * MAX_SITES_PER_INSTRUCTION,
        "HEAP_MARGIN ({}) must exceed max_bound ({max_bound}) * {MAX_SITES_PER_INSTRUCTION}",
        micro_vm::HEAP_MARGIN
    );
}
