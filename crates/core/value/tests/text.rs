#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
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
        let v = Value::try_string(s).unwrap();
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

fn hex_text(hex: &str) -> String {
    let bytes: Vec<u8> = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

fn fnv(data: &[u8]) -> String {
    let hash = data.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3)
    });
    format!("{hash:016x}")
}

/// The quoted form against `fixtures/builtins/text.tsv` (written by
/// `text_peer.py` from Python's `unicodedata`): the rows that name a text, and
/// a digest of the form of every assigned code point of each plane, after a
/// newline (which resets the joiner rule) and after an `a` (which sets it).
#[test]
fn the_quoted_form_agrees_with_the_python_peer() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/builtins/text.tsv");
    let file = fs::read_to_string(path).unwrap();
    let mut lines = file.lines();
    let assigned: Vec<(u32, u32)> = lines
        .next()
        .unwrap()
        .strip_prefix("# assigned ")
        .unwrap()
        .split(' ')
        .map(|r| {
            let (low, high) = r.split_once('-').unwrap();
            (
                u32::from_str_radix(low, 16).unwrap(),
                u32::from_str_radix(high, 16).unwrap(),
            )
        })
        .collect();
    let (mut bulk, mut named) = (0, 0);
    for line in lines.filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            op @ ("inspect" | "inspect-after-a") => {
                let separator = if op == "inspect" { '\n' } else { 'a' };
                let plane: u32 = f[1].parse().unwrap();
                let mut all = String::new();
                for cp in assigned
                    .iter()
                    .flat_map(|&(low, high)| low..=high)
                    .filter(|cp| cp >> 16 == plane)
                {
                    all.push(char::from_u32(cp).unwrap());
                    all.push(separator);
                }
                let quoted = debug(&Value::try_string(&all).unwrap());
                assert_eq!(fnv(quoted.as_bytes()), f[2], "{op} of plane {plane}");
                bulk += 1;
            }
            "row-inspect" => {
                let s = hex_text(f[1]);
                assert_eq!(
                    debug(&Value::try_string(s.as_str()).unwrap()),
                    hex_text(f[2]),
                    "{s:?}"
                );
                named += 1;
            }
            _ => {}
        }
    }
    assert_eq!((bulk, named), (14, 13));
}
