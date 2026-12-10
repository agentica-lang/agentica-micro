use micro_format::Header;
use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION};
use micro_testkit::agcb::Writer;
use micro_testkit::{check_cases, hex_cases};

fn render(bytes: &[u8]) -> String {
    match Header::parse(bytes) {
        Ok(h) => format!(
            "ok format={} agentica={}",
            h.format_version, h.agentica_version
        ),
        Err(e) => format!("err {}", e.code()),
    }
}

#[test]
fn header_fixtures() {
    check_cases(&hex_cases("format/header"), |case| render(&case.bytes));
}

#[test]
fn header_written_by_the_testkit_reads_back() {
    let bytes = Writer::new()
        .header(FORMAT_VERSION, AGENTICA_VERSION)
        .finish();
    let header = Header::parse(&bytes).unwrap();
    assert_eq!(header.format_version, FORMAT_VERSION);
    assert_eq!(header.agentica_version, AGENTICA_VERSION);
}
