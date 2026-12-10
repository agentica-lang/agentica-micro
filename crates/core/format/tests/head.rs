#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_format::{Constant, Head, LoadError};
use micro_testkit::{Case, check_cases, hex_cases};

fn macros() -> Vec<(&'static str, Vec<u8>)> {
    let len = u32::try_from(AGENTICA_VERSION.len()).unwrap().to_le_bytes();
    let header = [
        &MAGIC[..],
        &FORMAT_VERSION.to_le_bytes(),
        &len,
        AGENTICA_VERSION.as_bytes(),
    ]
    .concat();
    let hex = |text: &str| micro_testkit::hex::parse(text, &[]).unwrap();
    vec![
        ("header", header),
        // One source: name "m", text "ab\n" (line 1 has 2 characters, line 2 none).
        ("sources-one", hex("01000000 01000000 6d 03000000 61 62 0a")),
        // One span: source 0, from 1:1 to 1:1.
        (
            "span-one",
            hex("01000000 00000000 01000000 01000000 01000000 01000000"),
        ),
        ("no-constants", hex("00000000")),
    ]
}

fn run(case: &Case, show: impl Fn(&Head) -> String) -> String {
    match Head::parse(&case.bytes) {
        Ok(head) => format!("ok {} rest={}", show(&head), head.rest.len()),
        Err(e) => format!("err {}", e.code()),
    }
}

#[test]
fn sources_rows() {
    check_cases(&hex_cases("format/sources", &macros()), |case| {
        run(case, |head| {
            let list: Vec<_> = head.sources.iter().map(|s| (s.name, s.text)).collect();
            format!("sources={list:?}")
        })
    });
}

#[test]
fn spans_rows() {
    check_cases(&hex_cases("format/spans", &macros()), |case| {
        run(case, |head| {
            let list: Vec<_> = head
                .spans
                .iter()
                .map(|s| {
                    (
                        s.source,
                        s.start_line,
                        s.start_column,
                        s.end_line,
                        s.end_column,
                    )
                })
                .collect();
            format!("spans={list:?}")
        })
    });
}

#[test]
fn constants_rows() {
    check_cases(&hex_cases("format/constants", &macros()), |case| {
        run(case, |head| format!("constants={:?}", head.constants))
    });
}

/// Every complete valid file of the rows above, to cut and to damage.
fn valid_files() -> Vec<Case> {
    let macros = macros();
    let files: Vec<Case> = ["sources", "spans", "constants"]
        .into_iter()
        .flat_map(|dir| hex_cases(&format!("format/{dir}"), &macros))
        .filter(|c| c.expect.starts_with("ok ") && c.expect.ends_with("rest=0"))
        .collect();
    assert!(files.len() > 20, "the rows have valid files to sweep");
    files
}

fn code_of(bytes: &[u8]) -> Option<&'static str> {
    Head::parse(bytes).err().map(|e| e.code().as_str())
}

#[test]
fn a_file_cut_at_any_byte_is_refused() {
    for case in valid_files() {
        for cut in 0..case.bytes.len() {
            let code = code_of(&case.bytes[..cut]);
            assert!(
                code.is_some_and(|c| c.starts_with("LOAD-")),
                "{} cut at {cut}: {code:?}",
                case.name
            );
        }
    }
}

#[test]
fn a_damaged_byte_gives_ok_or_a_load_code_and_never_a_panic() {
    for case in valid_files() {
        for at in 0..case.bytes.len() {
            for mask in [0x01, 0x80, 0xff] {
                let mut bytes = case.bytes.clone();
                bytes[at] ^= mask;
                if let Some(code) = code_of(&bytes) {
                    assert!(code.starts_with("LOAD-"), "{} byte {at}: {code}", case.name);
                }
            }
        }
    }
}

#[test]
fn a_float_constant_keeps_its_exact_bits() {
    let case = hex_cases("format/constants", &macros())
        .into_iter()
        .find(|c| c.name == "ok-float-nan")
        .unwrap();
    let head = Head::parse(&case.bytes).unwrap();
    assert!(matches!(&head.constants[..], [Constant::Float(f)] if f.to_bits() == 0x7ff8 << 48));
}

#[test]
fn the_error_carries_the_table_that_failed() {
    let case = hex_cases("format/spans", &macros())
        .into_iter()
        .find(|c| c.name == "count-max")
        .unwrap();
    assert_eq!(
        Head::parse(&case.bytes).err(),
        Some(LoadError::CountExceedsFile { table: "span" })
    );
}
