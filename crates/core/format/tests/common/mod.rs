//! Shared by the test files of this crate.
#![allow(dead_code)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};

pub type Macros = Vec<(&'static str, Vec<u8>)>;

fn hex(text: &str) -> Vec<u8> {
    micro_testkit::hex::parse(text, &[]).unwrap()
}

/// The macros of the `.hex` rows. The three after `header` are the smallest
/// valid sections: one source (name "m", text "ab\n": line 1 has 2 characters,
/// line 2 none), one span (source 0, 1:1 to 1:1) and no constants.
pub fn macros() -> Macros {
    let len = u32::try_from(AGENTICA_VERSION.len()).unwrap().to_le_bytes();
    let agentica = [&len[..], AGENTICA_VERSION.as_bytes()].concat();
    let format = FORMAT_VERSION.to_le_bytes().to_vec();
    let header = [&MAGIC[..], &format, &agentica].concat();
    let sources_one = hex("01000000 01000000 6d 03000000 61 62 0a");
    let span_one = hex("01000000 00000000 01000000 01000000 01000000 01000000");
    let no_constants = hex("00000000");
    let tail = [&sources_one[..], &span_one, &no_constants].concat();
    vec![
        ("magic", MAGIC.to_vec()),
        ("format", format),
        ("agentica", agentica),
        ("header", header),
        ("sources-one", sources_one),
        ("span-one", span_one),
        ("no-constants", no_constants),
        ("tail", tail),
    ]
}

fn macro_bytes(name: &str) -> Vec<u8> {
    let macros = macros();
    let (_, bytes) = macros.iter().find(|(n, _)| *n == name).unwrap();
    bytes.clone()
}

/// A valid file: the header, one source, one span, then `constants` (the whole
/// table: its count and entries).
pub fn file_with_constants(constants: &[u8]) -> Vec<u8> {
    [
        macro_bytes("header"),
        macro_bytes("sources-one"),
        macro_bytes("span-one"),
        constants.to_vec(),
    ]
    .concat()
}

/// A constants table of `n` entries that are each `entry` (kind byte and
/// payload).
pub fn repeated_constants(n: usize, entry: &[u8]) -> Vec<u8> {
    let count = u32::try_from(n).unwrap().to_le_bytes();
    [&count[..], &entry.repeat(n)].concat()
}
