#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
//! Shared by the test files of this crate.
#![allow(dead_code)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};

pub type Macros = Vec<(&'static str, Vec<u8>)>;

fn hex(text: &str) -> Vec<u8> {
    micro_testkit::hex::parse(text, &[]).unwrap()
}

/// The macros of the `.hex` rows. `sources-one` is one source (name "m", text
/// "ab\n": line 1 has 2 characters, line 2 none), `span-one` one span (source
/// 0, 1:1 to 1:1). The `no-*` macros are empty sections and `main` is one
/// function (`RETURN R0`) with its entry. The `from-*` macros are the sections
/// from one on to the end of the mandatory ones, so a row writes only the
/// sections it is about. `ins-tables` is the tables that the instruction rows
/// refer to: one Int constant, the struct S(x, y), no types, the enum E(A, B(1))
/// and one update of S; `ins-builtins` is `puts/1` and `__fail_arg/1`.
pub fn macros() -> Macros {
    let len = u32::try_from(AGENTICA_VERSION.len()).unwrap().to_le_bytes();
    let agentica = [&len[..], AGENTICA_VERSION.as_bytes()].concat();
    let format = FORMAT_VERSION.to_le_bytes().to_vec();
    let header = [&MAGIC[..], &format, &agentica].concat();
    let sources_one = hex("01000000 01000000 6d 03000000 61 62 0a");
    let span_one = hex("01000000 00000000 01000000 01000000 01000000 01000000");
    let no_constants = hex("00000000");
    let no_builtins = hex("00000000");
    let main = hex(
        "01000000 01000000 66 00000000 00000000 01000000 00000000 00000000
         01000000 1300000000000000 00000000
         00000000",
    );
    let from_builtins = [&no_builtins[..], &main].concat();
    let from_globals = [&hex("00000000")[..], &from_builtins].concat();
    let from_updates = [&hex("00000000")[..], &from_globals].concat();
    let from_enums = [&hex("00000000")[..], &from_updates].concat();
    let from_types = [&hex("00000000 00000000")[..], &from_enums].concat();
    let after_constants = [&hex("00000000")[..], &from_types].concat();
    let ins_tables = hex("01000000 04 0100000000000000
         01000000 01000000 53 02000000 01000000 78 01000000 79
         00000000 00000000
         01000000 01000000 45 02000000 01000000 41 00000000 01000000 42 01000000
         01000000 00000000 01000000 00000000");
    let ins_builtins = hex("02000000 04000000 70757473 01000000
         0a000000 5f5f6661696c5f617267 01000000");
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
        ("main", main),
        ("ins-tables", ins_tables),
        ("ins-builtins", ins_builtins),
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
/// enums), then empty sections and `main`.
pub fn file(constants: &[u8], structs: &[u8], types: &[u8], enums: &[u8]) -> Vec<u8> {
    let empty = [0u8; 4];
    file_with(&[constants, structs, types, enums, &empty, &empty, &empty])
}

/// A valid file that is the macros `through-spans`, then the seven sections
/// given: constants, structs, types (with their records), enums, updates,
/// globals and builtins, then `main`.
pub fn file_with(sections: &[&[u8]; 7]) -> Vec<u8> {
    file_full(sections, &macro_bytes("main"))
}

/// The same with the bytes after the builtins given: the functions, the entry
/// and the optional last sections.
pub fn file_full(sections: &[&[u8]; 7], tail: &[u8]) -> Vec<u8> {
    let mut bytes = macro_bytes("through-spans");
    for section in sections {
        bytes.extend_from_slice(section);
    }
    bytes.extend_from_slice(tail);
    bytes
}

/// A valid file like `file`, with the bytes after the builtins given.
pub fn file_ending(
    constants: &[u8],
    structs: &[u8],
    types: &[u8],
    enums: &[u8],
    tail: &[u8],
) -> Vec<u8> {
    let empty = [0u8; 4];
    file_full(
        &[constants, structs, types, enums, &empty, &empty, &empty],
        tail,
    )
}

/// The Functions section and the entry (the first function): each function
/// is named `f`, has one register and the given number of instructions: `STEP 1`
/// and a last `RETURN R0`.
pub fn functions_and_entry(instructions: &[usize]) -> Vec<u8> {
    let mut bytes = u32_le(instructions.len());
    for &n in instructions {
        bytes.extend([&u32_le(1)[..], b"f"].concat());
        bytes.extend([0; 8]);
        bytes.extend(u32_le(1));
        bytes.extend([0; 8]);
        bytes.extend(u32_le(n));
        bytes.extend([2, 0, 1, 0, 0, 0, 0, 0].repeat(n.saturating_sub(1)));
        bytes.extend([19, 0, 0, 0, 0, 0, 0, 0]);
        bytes.extend(u32_le(0).repeat(n));
    }
    bytes.extend(u32_le(0));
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
