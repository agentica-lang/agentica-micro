//! Shared by the test files of this crate.
#![allow(dead_code)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};

pub type Macros = Vec<(&'static str, Vec<u8>)>;

fn hex(text: &str) -> Vec<u8> {
    micro_testkit::hex::parse(text, &[]).unwrap()
}

/// The macros of the `.hex` rows. `sources-one` is one source (name "m", text
/// "ab\n": line 1 has 2 characters, line 2 none), `span-one` one span (source
/// 0, 1:1 to 1:1). The `no-*` macros are empty sections. The `from-*` macros
/// are the sections from one on to the last one read, so a row writes only the
/// sections it is about.
pub fn macros() -> Macros {
    let len = u32::try_from(AGENTICA_VERSION.len()).unwrap().to_le_bytes();
    let agentica = [&len[..], AGENTICA_VERSION.as_bytes()].concat();
    let format = FORMAT_VERSION.to_le_bytes().to_vec();
    let header = [&MAGIC[..], &format, &agentica].concat();
    let sources_one = hex("01000000 01000000 6d 03000000 61 62 0a");
    let span_one = hex("01000000 00000000 01000000 01000000 01000000 01000000");
    let no_constants = hex("00000000");
    let no_builtins = hex("00000000");
    let from_builtins = no_builtins.clone();
    let from_globals = [&hex("00000000")[..], &from_builtins].concat();
    let from_updates = [&hex("00000000")[..], &from_globals].concat();
    let from_enums = [&hex("00000000")[..], &from_updates].concat();
    let from_types = [&hex("00000000 00000000")[..], &from_enums].concat();
    let after_constants = [&hex("00000000")[..], &from_types].concat();
    let through_spans = [&header[..], &sources_one, &span_one].concat();
    let through_constants = [&through_spans[..], &no_constants].concat();
    let tail = [&sources_one[..], &span_one, &no_constants, &after_constants].concat();
    vec![
        ("magic", MAGIC.to_vec()),
        ("format", format),
        ("agentica", agentica),
        ("header", header),
        ("sources-one", sources_one),
        ("span-one", span_one),
        ("no-constants", no_constants),
        ("no-structs", hex("00000000")),
        ("no-types", hex("00000000 00000000")),
        ("no-enums", hex("00000000")),
        ("no-updates", hex("00000000")),
        ("no-globals", hex("00000000")),
        ("no-builtins", no_builtins),
        ("through-spans", through_spans),
        ("through-constants", through_constants),
        ("after-constants", after_constants),
        ("from-types", from_types),
        ("from-enums", from_enums),
        ("from-updates", from_updates),
        ("from-globals", from_globals),
        ("from-builtins", from_builtins),
        ("tail", tail),
    ]
}

fn macro_bytes(name: &str) -> Vec<u8> {
    let macros = macros();
    let (_, bytes) = macros.iter().find(|(n, _)| *n == name).unwrap();
    bytes.clone()
}

/// A valid file that is the macros `through-spans`, then the sections given
/// (the whole constants table, the structs, the types with their records, the
/// enums), then empty sections.
pub fn file(constants: &[u8], structs: &[u8], types: &[u8], enums: &[u8]) -> Vec<u8> {
    let empty = [0u8; 4];
    file_with(&[constants, structs, types, enums, &empty, &empty, &empty])
}

/// A valid file that is the macros `through-spans`, then the seven sections
/// given: constants, structs, types (with their records), enums, updates,
/// globals and builtins.
pub fn file_with(sections: &[&[u8]; 7]) -> Vec<u8> {
    let mut bytes = macro_bytes("through-spans");
    for section in sections {
        bytes.extend_from_slice(section);
    }
    bytes
}

/// A valid file with the given constants table and nothing else new.
pub fn file_with_constants(constants: &[u8]) -> Vec<u8> {
    [
        macro_bytes("through-spans"),
        constants.to_vec(),
        macro_bytes("after-constants"),
    ]
    .concat()
}

/// A constants table of `n` entries that are each `entry` (kind byte and
/// payload).
pub fn repeated_constants(n: usize, entry: &[u8]) -> Vec<u8> {
    let count = u32::try_from(n).unwrap().to_le_bytes();
    [&count[..], &entry.repeat(n)].concat()
}

pub fn u32_le(n: usize) -> Vec<u8> {
    u32::try_from(n).unwrap().to_le_bytes().to_vec()
}
