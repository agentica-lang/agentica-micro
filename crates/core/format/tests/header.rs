use micro_format::Header;
use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_testkit::agcb::Writer;
use micro_testkit::{check_cases, hex_cases};

fn macros() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("magic", MAGIC.to_vec()),
        ("format", FORMAT_VERSION.to_le_bytes().to_vec()),
        ("agentica", Writer::new().str(AGENTICA_VERSION).finish()),
        (
            "header",
            Writer::new()
                .header(FORMAT_VERSION, AGENTICA_VERSION)
                .finish(),
        ),
    ]
}

fn render(bytes: &[u8]) -> String {
    match Header::parse(bytes) {
        Ok((_, rest)) => format!("ok rest={}", rest.len()),
        Err(e) => format!("err {}", e.code()),
    }
}

#[test]
fn header_fixtures() {
    check_cases(&hex_cases("format/header", &macros()), |case| {
        render(&case.bytes)
    });
}

#[test]
fn header_written_by_the_testkit_reads_back() {
    let bytes = Writer::new()
        .header(FORMAT_VERSION, AGENTICA_VERSION)
        .raw(b"xy")
        .finish();
    let (header, rest) = Header::parse(&bytes).unwrap();
    assert_eq!(header.format_version, FORMAT_VERSION);
    assert_eq!(header.agentica_version, AGENTICA_VERSION);
    assert_eq!(rest, b"xy");
}
