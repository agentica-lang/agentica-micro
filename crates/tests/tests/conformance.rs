//! The conformance table: one row per golden of the pinned release in
//! `fixtures/conformance/MANIFEST`, with a status computed from its `.agcb` by
//! the rule of §18.7: `core` (every builtin pair is in `PROFILE`, no narrow
//! integer type), `outside` (a pair or a type outside the profile) or `refused`
//! (the loader refuses a feature that this VM leaves out). A phase adds the
//! `.agcb` of the goldens it makes pass; each one must have the status of its
//! row. `MICRO_CONF_AGCB=<dir>` checks all the goldens of a compile of the pin,
//! and with `MICRO_BLESS=1` rewrites the manifest (references/upstream-sync.md).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_format::{Op, Program, Type};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/conformance")
}

fn profile() -> BTreeSet<String> {
    let text = fs::read_to_string(folder().join("PROFILE")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(str::to_string)
        .collect()
}

const REFUSED: [&str; 2] = ["LOAD-UNSUPPORTED-FLOAT32", "LOAD-UNSUPPORTED-LAZY"];

/// A row of the manifest: the status and the reason.
type Row = (String, String);

/// The status of a compiled golden and why, by the rule of §18.7.
fn classify(bytes: &[u8], profile: &BTreeSet<String>) -> Row {
    let row = |status: &str, reason: String| (status.to_string(), reason);
    match Program::parse(bytes) {
        Err(e) => {
            let code = e.code().as_str();
            assert!(REFUSED.contains(&code), "a golden fails to load: {e:?}");
            row("refused", code.to_string())
        }
        Ok(program) => {
            let outside = program
                .builtins
                .iter()
                .map(|b| format!("{}/{}", b.key, b.arity))
                .find(|pair| !profile.contains(pair));
            let narrow = |t: &Type| {
                matches!(
                    t,
                    Type::Int8
                        | Type::Int16
                        | Type::Int32
                        | Type::UInt8
                        | Type::UInt16
                        | Type::UInt32
                )
            };
            if let Some(pair) = outside {
                row("outside", format!("builtin {pair}"))
            } else if program.types.iter().any(narrow) {
                row("outside", "narrow integer type".to_string())
            } else {
                row("core", "-".to_string())
            }
        }
    }
}

/// The manifest: a first line `# pin <version> goldens <count>`, then a line
/// `name<TAB>status<TAB>reason` per golden, in name order.
fn manifest() -> BTreeMap<String, Row> {
    let text = fs::read_to_string(folder().join("MANIFEST")).unwrap();
    let mut lines = text.lines();
    let header = lines.next().unwrap();
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split('\t').collect()).collect();
    assert_eq!(
        header,
        format!("# pin {AGENTICA_VERSION} goldens {}", rows.len()),
        "the header names the pin and the number of rows"
    );
    rows.iter()
        .map(|f| {
            assert_eq!(f.len(), 3, "name, status and reason: {f:?}");
            (f[0].to_string(), (f[1].to_string(), f[2].to_string()))
        })
        .collect()
}

#[test]
fn the_manifest_has_one_valid_row_per_golden() {
    let rows = manifest();
    assert!(
        rows.len() > 400,
        "the manifest lists the goldens of the pin"
    );
    for (name, (status, reason)) in &rows {
        assert!(!name.is_empty() && !reason.is_empty(), "{name}");
        assert!(
            ["core", "outside", "refused"].contains(&status.as_str()),
            "{name}: {status}"
        );
        assert_eq!(status == "core", reason == "-", "{name}");
    }
    let text = fs::read_to_string(folder().join("MANIFEST")).unwrap();
    let names: Vec<&str> = text
        .lines()
        .skip(1)
        .filter_map(|l| l.split('\t').next())
        .collect();
    assert!(
        names.windows(2).all(|w| w[0] < w[1]),
        "names are sorted and unique"
    );
    let profile = profile();
    for (name, (status, reason)) in &rows {
        match status.as_str() {
            "outside" if reason.starts_with("builtin ") => {
                let pair = &reason["builtin ".len()..];
                assert!(!profile.contains(pair), "{name}: {pair} is in PROFILE");
            }
            "refused" => assert!(REFUSED.contains(&reason.as_str()), "{name}: {reason}"),
            _ => {}
        }
    }
}

#[test]
fn profile_has_230_distinct_key_arity_lines() {
    let text = fs::read_to_string(folder().join("PROFILE")).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(lines.len(), 230);
    assert_eq!(
        lines.iter().collect::<BTreeSet<_>>().len(),
        230,
        "duplicate"
    );
    for line in lines {
        let (key, arity) = line.rsplit_once('/').unwrap_or_default();
        assert!(!key.is_empty(), "{line}");
        assert!(
            !arity.is_empty() && arity.bytes().all(|b| b.is_ascii_digit()),
            "{line}"
        );
    }
}

/// A minimal file: one function, the given types and builtins.
fn minimal(kinds: &[u8], builtins: &[(&str, u32)]) -> Vec<u8> {
    let u = |n: usize| u32::try_from(n).unwrap().to_le_bytes().to_vec();
    let text = |s: &str| [u(s.len()), s.as_bytes().to_vec()].concat();
    let span = [u(0), u(1), u(1), u(1), u(1)].concat();
    let pairs: Vec<u8> = builtins
        .iter()
        .flat_map(|(key, arity)| [text(key), u(*arity as usize)].concat())
        .collect();
    let function = [text("f"), u(0), u(0), u(1), u(0), u(0), u(1)].concat();
    [
        MAGIC.to_vec(),
        FORMAT_VERSION.to_le_bytes().to_vec(),
        text(AGENTICA_VERSION),
        [u(1), text("m"), text("ab\n")].concat(),
        [u(1), span].concat(),
        [u(0), u(0)].concat(),
        [u(kinds.len()), kinds.to_vec(), u(0)].concat(),
        [u(0), u(0), u(0)].concat(),
        [u(builtins.len()), pairs].concat(),
        [u(1), function, vec![19, 0, 0, 0, 0, 0, 0, 0], u(0), u(0)].concat(),
    ]
    .concat()
}

#[test]
fn a_file_is_classified_by_the_rule_of_18_7() {
    let profile = profile();
    assert_eq!(
        classify(&minimal(&[], &[]), &profile),
        ("core".into(), "-".into())
    );
    assert_eq!(
        classify(&minimal(&[0, 3], &[("puts", 1)]), &profile).0,
        "core"
    );
    assert_eq!(
        classify(&minimal(&[], &[("Bytes.decode", 2)]), &profile),
        ("outside".into(), "builtin Bytes.decode/2".into())
    );
    assert_eq!(
        classify(&minimal(&[0x0e], &[]), &profile).1,
        "narrow integer type"
    );
    assert_eq!(
        classify(&minimal(&[17], &[]), &profile),
        ("core".into(), "-".into())
    );
    assert_eq!(
        classify(&minimal(&[18], &[]), &profile),
        ("refused".into(), "LOAD-UNSUPPORTED-FLOAT32".into())
    );
}

/// The goldens that a phase committed, and the ones of `MICRO_CONF_AGCB`.
fn compiled(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let Ok(entries) = fs::read_dir(dir) else {
        return BTreeMap::new();
    };
    entries
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "agcb"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            )
        })
        .collect()
}

#[test]
fn every_golden_has_the_status_of_its_row() {
    let (profile, rows) = (profile(), manifest());
    let committed = compiled(&folder());
    for (name, bytes) in &committed {
        let row = rows
            .get(name)
            .unwrap_or_else(|| panic!("{name} is not in the manifest"));
        let found = classify(bytes, &profile);
        if row.0 == "refused" {
            assert_eq!(found.0, row.0, "{name}");
        } else {
            assert_eq!(&found, row, "{name}");
        }
    }
    let Some(dir) = std::env::var_os("MICRO_CONF_AGCB") else {
        return;
    };
    let mut found: BTreeMap<String, Row> = compiled(Path::new(&dir))
        .iter()
        .map(|(name, bytes)| (name.clone(), classify(bytes, &profile)))
        .collect();
    let local_golden = "json-parse-equality";
    if !found.is_empty()
        && let Some(bytes) = committed.get(local_golden)
    {
        found
            .entry(local_golden.into())
            .or_insert_with(|| classify(bytes, &profile));
    }
    if std::env::var("MICRO_BLESS").is_ok_and(|v| v == "1") {
        assert!(
            std::env::var_os("CI").is_none(),
            "MICRO_BLESS is refused in CI"
        );
        assert!(!found.is_empty(), "no golden found: the manifest stays");
        let mut text = format!("# pin {AGENTICA_VERSION} goldens {}\n", found.len());
        for (name, (status, reason)) in &found {
            text.push_str(&format!("{name}\t{status}\t{reason}\n"));
        }
        fs::write(folder().join("MANIFEST"), text).unwrap();
    } else {
        assert_eq!(found, rows, "the manifest is the classification of the pin");
    }
}

/// `fixtures/conformance/SKIP`: `name<TAB>pending: phase N<TAB>reason` for the
/// `core` goldens that are not committed yet, and `name<TAB>covered<TAB>covered
/// by a, b: why` for those that other committed goldens cover.
fn skip() -> BTreeMap<String, Row> {
    let text = fs::read_to_string(folder().join("SKIP")).unwrap();
    text.lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            assert_eq!(f.len(), 3, "name, phase and reason: {line:?}");
            (f[0].to_string(), (f[1].to_string(), f[2].to_string()))
        })
        .collect()
}

/// A SKIP reason is `builtin <pair of PROFILE>`, `opcode <name of the table>`,
/// `runs now; ...` (it passes, its golden comes with the phase) or `known gap:
/// ...`.
fn reason_is_checkable(reason: &str) -> bool {
    if let Some(pair) = reason.strip_prefix("builtin ") {
        return profile().contains(pair);
    }
    if let Some(name) = reason.strip_prefix("opcode ") {
        return (0..=u16::MAX)
            .map_while(|word| Some(Op::from_u16(word)))
            .flatten()
            .any(|op| format!("{op:?}") == name);
    }
    ["runs now; ", "known gap: "]
        .iter()
        .any(|p| reason.strip_prefix(p).is_some_and(|rest| !rest.is_empty()))
}

/// A `covered` reason, `covered by a, b: why`: every cover is a committed
/// `core` golden that exits 0 (one of `clean`), so it cannot point at one that
/// is gone, skipped itself, or that proves an error path.
fn covers(
    reason: &str,
    rows: &BTreeMap<String, Row>,
    clean: &BTreeSet<String>,
) -> Result<(), String> {
    let (names, _why) = reason
        .strip_prefix("covered by ")
        .and_then(|rest| rest.split_once(": "))
        .filter(|(names, why)| !names.is_empty() && !why.is_empty())
        .ok_or_else(|| format!("not `covered by a, b: why`: {reason}"))?;
    let core = |cover: &str| matches!(rows.get(cover), Some((status, _)) if status == "core");
    match names
        .split(", ")
        .find(|cover| !core(cover) || !clean.contains(*cover))
    {
        Some(cover) => Err(format!(
            "{cover} is not a committed core golden that exits 0"
        )),
        None => Ok(()),
    }
}

/// The first thing wrong with the table of goldens, given the manifest, the
/// skip list, the committed names, those of them whose golden exits 0 with no
/// diagnostic, and the file names of the folder.
fn table_problem(
    rows: &BTreeMap<String, Row>,
    skip: &BTreeMap<String, Row>,
    committed: &BTreeSet<String>,
    clean: &BTreeSet<String>,
    files: &BTreeSet<String>,
) -> Result<(), String> {
    for (name, (phase, reason)) in skip {
        if !matches!(rows.get(name), Some((status, _)) if status == "core") {
            return Err(format!("{name} is skipped but is not a core row"));
        }
        if committed.contains(name) {
            return Err(format!("{name} is skipped and committed"));
        }
        if phase == "covered" {
            covers(reason, rows, clean).map_err(|e| format!("{name}: {e}"))?;
            continue;
        }
        let number = phase.strip_prefix("pending: phase ").unwrap_or_default();
        if !matches!(number, "3" | "4" | "5" | "6" | "7" | "8") {
            return Err(format!("{name}: {phase}"));
        }
        if !reason_is_checkable(reason) {
            return Err(format!("{name}: {reason}"));
        }
    }
    for (name, (status, _)) in rows {
        if status == "core" && committed.contains(name) == skip.contains_key(name) {
            return Err(format!("{name} is a core golden: commit it, or skip it"));
        }
    }
    for name in committed {
        for extension in ["agc", "expected"] {
            if !files.contains(&format!("{name}.{extension}")) {
                return Err(format!("{name}.{extension} is missing"));
            }
        }
    }
    for file in files {
        let stem = file.rsplit_once('.').map_or("", |(stem, _)| stem);
        if !committed.contains(stem) {
            return Err(format!("{file} has no .agcb"));
        }
    }
    Ok(())
}

#[test]
fn every_core_golden_is_committed_or_waits_for_a_phase() {
    let (rows, skip) = (manifest(), skip());
    let committed: BTreeSet<String> = compiled(&folder()).into_keys().collect();
    let files: BTreeSet<String> = fs::read_dir(folder())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|f| f.contains('.'))
        .collect();
    let clean: BTreeSet<String> = committed
        .iter()
        .filter(|name| {
            let text = fs::read_to_string(folder().join(format!("{name}.expected"))).unwrap();
            let golden = micro_testkit::golden::parse(&text).unwrap();
            golden.exit == 0 && golden.code.is_none()
        })
        .cloned()
        .collect();
    table_problem(&rows, &skip, &committed, &clean, &files).unwrap();
    let text = fs::read_to_string(folder().join("SKIP")).unwrap();
    let names: Vec<&str> = text.lines().filter_map(|l| l.split('\t').next()).collect();
    assert!(names.windows(2).all(|w| w[0] < w[1]), "names are sorted");

    let owned =
        |names: &[&str]| -> BTreeSet<String> { names.iter().map(|n| n.to_string()).collect() };
    let row = |status: &str, reason: &str| (status.to_string(), reason.to_string());
    let rows = BTreeMap::from([
        ("a".to_string(), row("core", "-")),
        ("b".to_string(), row("core", "-")),
        ("c".to_string(), row("outside", "builtin X/1")),
    ]);
    let waits = |phase: &str, reason: &str| BTreeMap::from([("b".to_string(), row(phase, reason))]);
    let ok_skip = waits("pending: phase 3", "runs now; later");
    let (a, files) = (owned(&["a"]), owned(&["a.agc", "a.expected", "a.agcb"]));
    assert_eq!(table_problem(&rows, &ok_skip, &a, &a, &files), Ok(()));
    fn bad(
        rows: &BTreeMap<String, Row>,
        skip: &BTreeMap<String, Row>,
        committed: &BTreeSet<String>,
        files: &BTreeSet<String>,
    ) -> String {
        table_problem(rows, skip, committed, committed, files).unwrap_err()
    }
    assert!(bad(&rows, &BTreeMap::new(), &a, &files).contains("b is a core golden"));
    assert!(bad(&rows, &ok_skip, &owned(&["a", "b"]), &files).contains("skipped and committed"));
    assert!(bad(&rows, &waits("pending: phase 2", "runs now; x"), &a, &files).contains("phase 2"));
    assert!(
        bad(&rows, &waits("pending: phase 3", "opcode Nope"), &a, &files).contains("opcode Nope")
    );
    assert!(
        bad(&rows, &ok_skip, &a, &owned(&["a.agc", "a.agcb"])).contains("a.expected is missing")
    );
    assert!(
        bad(
            &rows,
            &ok_skip,
            &a,
            &owned(&["a.agc", "a.expected", "z.agc"])
        )
        .contains("z.agc has no")
    );
    // A sidecar of a golden that is not committed (here, one that is skipped).
    let orphan = owned(&["a.agc", "a.expected", "a.agcb", "b.args"]);
    assert!(bad(&rows, &ok_skip, &a, &orphan).contains("b.args has no .agcb"));
    let not_core = BTreeMap::from([("c".to_string(), row("pending: phase 3", "runs now; x"))]);
    assert!(bad(&rows, &not_core, &a, &files).contains("not a core row"));
}

#[test]
fn a_covered_golden_names_committed_covers() {
    let owned =
        |names: &[&str]| -> BTreeSet<String> { names.iter().map(|n| n.to_string()).collect() };
    let row = |status: &str, reason: &str| (status.to_string(), reason.to_string());
    let rows = BTreeMap::from([
        ("a".to_string(), row("core", "-")),
        ("b".to_string(), row("core", "-")),
        ("c".to_string(), row("core", "-")),
    ]);
    let (a, files) = (owned(&["a"]), owned(&["a.agc", "a.expected", "a.agcb"]));
    let skip = |rows: &[(&str, &str)]| -> BTreeMap<String, Row> {
        rows.iter()
            .map(|(name, reason)| (name.to_string(), row("covered", reason)))
            .collect()
    };
    let check = |s: &BTreeMap<String, Row>| table_problem(&rows, s, &a, &a, &files);
    let good = skip(&[
        ("b", "covered by a: same lines"),
        ("c", "covered by a, a: x"),
    ]);
    assert_eq!(check(&good), Ok(()));
    let unknown = skip(&[("b", "covered by a, z: x"), ("c", "covered by a: x")]);
    assert!(
        check(&unknown)
            .unwrap_err()
            .contains("z is not a committed core golden")
    );
    let skipped = skip(&[("b", "covered by c: x"), ("c", "covered by a: x")]);
    assert!(
        check(&skipped)
            .unwrap_err()
            .contains("c is not a committed core golden")
    );
    // A committed golden that ends in an error (`e`), and one that is not
    // `core` (`o`), cannot cover.
    let mut more = rows.clone();
    more.insert("e".to_string(), row("core", "-"));
    more.insert("o".to_string(), row("refused", "LOAD-UNSUPPORTED-LAZY"));
    let (committed, clean) = (owned(&["a", "e", "o"]), owned(&["a", "o"]));
    let files = owned(&[
        "a.agc",
        "a.expected",
        "a.agcb",
        "e.agc",
        "e.expected",
        "e.agcb",
        "o.agc",
        "o.expected",
        "o.agcb",
    ]);
    for cover in ["e", "o"] {
        let s = skip(&[
            ("b", &format!("covered by a, {cover}: x")),
            ("c", "covered by a: x"),
        ]);
        let problem = table_problem(&more, &s, &committed, &clean, &files).unwrap_err();
        assert!(
            problem.contains(&format!("{cover} is not a committed core golden")),
            "{problem}"
        );
    }
    for reason in ["covered by a", "covered by : x", "covered by a: ", "a: x"] {
        let bad = skip(&[("b", reason), ("c", "covered by a: x")]);
        assert!(
            check(&bad).unwrap_err().contains("not `covered by"),
            "{reason}"
        );
    }
}

#[test]
fn the_upstream_turn_is_this_vms_turn() {
    assert_eq!(
        micro_testkit::golden::UPSTREAM_TURN_STEPS,
        u64::from(micro_vm::TURN_STEPS)
    );
}
