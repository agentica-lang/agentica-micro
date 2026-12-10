#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use micro_format::Header;
use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_testkit::{check_cases, hex_cases};

fn macros() -> Vec<(&'static str, Vec<u8>)> {
    let format = FORMAT_VERSION.to_le_bytes().to_vec();
    let len = u32::try_from(AGENTICA_VERSION.len()).unwrap().to_le_bytes();
    let agentica = [&len[..], AGENTICA_VERSION.as_bytes()].concat();
    let header = [&MAGIC[..], &format, &agentica].concat();
    vec![
        ("magic", MAGIC.to_vec()),
        ("format", format),
        ("agentica", agentica),
        ("header", header),
    ]
}

#[test]
fn header_fixtures() {
    check_cases(
        &hex_cases("format/header", &macros()),
        |case| match Header::parse(&case.bytes) {
            Ok((_, rest)) => format!("ok rest={}", rest.len()),
            Err(e) => format!("err {}", e.code()),
        },
    );
}
