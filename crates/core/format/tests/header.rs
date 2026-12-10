#![allow(clippy::unwrap_used)]

mod common;

use common::macros;
use micro_format::Head;
use micro_testkit::{check_cases, hex_cases};

// The rows are headers, then (when the header is good) the smallest valid
// sections, so `ok` shows that the header was accepted.
#[test]
fn header_fixtures() {
    check_cases(
        &hex_cases("format/header", &macros()),
        |case| match Head::parse(&case.bytes) {
            Ok(head) => format!("ok rest={}", head.rest().len()),
            Err(e) => format!("err {}", e.code()),
        },
    );
}
