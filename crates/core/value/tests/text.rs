#![allow(clippy::unwrap_used)]
//! The text and debug forms (`docs/vm/02-reference-behavior.md` 2.2 to 2.4).
//! The Float rows are in `fixtures/value/float-text.tsv`: the text is what the
//! C VM of the pin prints for the bits.

use std::fs;
use std::path::Path;

use micro_value::Value;

fn text(v: &Value) -> String {
    let mut out = String::new();
    v.write_text(&mut out).unwrap();
    out
}

fn debug(v: &Value) -> String {
    let mut out = String::new();
    v.write_debug(&mut out).unwrap();
    out
}

#[test]
fn a_float_has_the_text_of_the_c_vm() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/value/float-text.tsv");
    let rows: Vec<(u64, String)> = fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let (bits, text) = l.split_once('\t').unwrap();
            (u64::from_str_radix(bits, 16).unwrap(), text.to_string())
        })
        .collect();
    assert!(rows.len() > 150, "the table has its rows");
    for (bits, expected) in rows {
        let v = Value::float(f64::from_bits(bits));
        assert_eq!(text(&v), expected, "{bits:016x}");
        assert_eq!(debug(&v), expected, "{bits:016x}");
    }
}

#[test]
fn scalars_print_in_text_and_debug_form() {
    let rows = [
        (Value::int(0), "0"),
        (Value::int(-42), "-42"),
        (Value::int(i64::MIN), "-9223372036854775808"),
        (Value::int(i64::MAX), "9223372036854775807"),
        (Value::bool(true), "true"),
        (Value::bool(false), "false"),
        (Value::nil(), "nil"),
    ];
    for (v, expected) in rows {
        assert_eq!(text(&v), expected);
        assert_eq!(debug(&v), expected);
    }
}

#[test]
fn a_string_is_raw_in_text_form_and_quoted_in_debug_form() {
    let rows = [
        ("hi", "\"hi\""),
        ("", "\"\""),
        ("a\"b\\c", "\"a\\\"b\\\\c\""),
        ("\x07\x08\t\n\x0b\x0c\r\x1b", "\"\\a\\b\\t\\n\\v\\f\\r\\e\""),
        ("\x00\x1f\x7f", "\"\\u0000\\u001F\\u007F\""),
        ("caf\u{e9} \u{1f600}", "\"caf\u{e9} \u{1f600}\""),
    ];
    for (s, quoted) in rows {
        let v = Value::string(s);
        assert_eq!(text(&v), s);
        assert_eq!(debug(&v), quoted);
        assert_eq!(v.as_str(), Some(s));
    }
}

#[test]
fn a_void_has_no_text_and_a_value_reads_back_by_its_kind() {
    let mut out = String::new();
    assert!(Value::void().write_text(&mut out).is_err());
    assert!(Value::void().write_debug(&mut out).is_err());
    assert!(Value::void().is_void() && Value::nil().is_nil());
    assert_eq!(Value::int(7).as_int(), Some(7));
    assert_eq!(Value::int(7).as_float(), None);
    assert_eq!(Value::float(1.5).as_float(), Some(1.5));
    assert_eq!(Value::bool(true).as_bool(), Some(true));
    assert_eq!(Value::nil().as_str(), None);
}
