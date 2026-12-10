#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod common;

use common::{
    file, file_ending, file_with, file_with_constants, functions_and_entry, repeated_constants,
    u32_le,
};
use micro_format::{DefaultFault, LoadError, MAX_FILE_BYTES, Program};

fn code_of(bytes: &[u8]) -> Option<&'static str> {
    Program::parse(bytes).err().map(|e| e.code().as_str())
}

#[test]
fn a_file_over_256_mib_is_refused_before_it_is_read() {
    // Zeroed pages that nothing touches.
    let over = vec![0u8; MAX_FILE_BYTES + 1];
    assert_eq!(code_of(&over), Some("LOAD-FILE-TOO-LARGE"));
    // At the limit the size is accepted; the zeros fail later, as a bad magic.
    assert_eq!(
        Program::parse(&over[..MAX_FILE_BYTES]).err(),
        Some(LoadError::BadMagic)
    );
}

// The budget is 4 times the file plus 1 MiB, charged as the C loader charges
// (cost.rs). Here the file is 146 bytes plus the entries, and the C loader
// allocates 234 bytes plus 16 per constant, so 12 n + 234 <= 1 MiB + 584 holds
// up to n = 87,410. The same on every target: no size_of.
const LAST_THAT_FITS: usize = 87_410;

#[test]
fn void_constants_are_charged_16_bytes_each_at_the_boundary() {
    let table = |n| file_with_constants(&repeated_constants(n, &[0]));
    assert_eq!(
        Program::parse(&table(LAST_THAT_FITS))
            .unwrap()
            .constants
            .len(),
        LAST_THAT_FITS
    );
    assert_eq!(
        code_of(&table(LAST_THAT_FITS + 1)),
        Some("LOAD-TOO-MUCH-MEMORY")
    );
}

#[test]
fn string_payloads_are_charged_although_they_are_borrowed() {
    // An empty String is 5 bytes in the file and 32 for the C loader (16 for
    // the value, 16 for the string header): the same boundary as above.
    let table = |n| file_with_constants(&repeated_constants(n, &[6, 0, 0, 0, 0]));
    assert_eq!(
        Program::parse(&table(LAST_THAT_FITS))
            .unwrap()
            .constants
            .len(),
        LAST_THAT_FITS
    );
    assert_eq!(
        code_of(&table(LAST_THAT_FITS + 1)),
        Some("LOAD-TOO-MUCH-MEMORY")
    );
}

/// The bytes of a constants table that leaves `slack` bytes of the budget over
/// when the rest of the file has been charged, found with `Void` constants
/// (12 bytes of budget each: 16 charged, 4 gained) and `Bytes` of one byte
/// (1 each: 25 charged, 24 gained).
fn constants_leaving(slack: i64, build: &dyn Fn(&[u8]) -> Vec<u8>, charge: usize) -> Vec<u8> {
    // Header 29, one source 108, one span 20, and `main`: its table entry 48,
    // its name 17 and its instruction 8 + 4.
    const FIXED: i64 = 29 + 108 + 20 + 48 + 17 + 8 + 4;
    let empty_table = u32_le(0);
    let len = i64::try_from(build(&empty_table).len()).unwrap();
    let before = 4 * len + 1_048_576 - FIXED - i64::try_from(charge).unwrap();
    let spend = before - slack;
    assert!(spend >= 0, "the section is too big for this test");
    let (voids, bytes) = (spend / 12, spend % 12);
    let entries = [
        vec![0; usize::try_from(voids).unwrap()],
        [7, 1, 0, 0, 0, 0].repeat(usize::try_from(bytes).unwrap()),
    ]
    .concat();
    let count = usize::try_from(voids + bytes).unwrap();
    [&u32_le(count)[..], &entries].concat()
}

/// A table of `charge` bytes, as the C loader charges it, must load with
/// nothing to spare and fail with one byte less.
fn assert_charged(name: &str, charge: usize, build: &dyn Fn(&[u8]) -> Vec<u8>) {
    let exact = build(&constants_leaving(0, build, charge));
    assert!(
        Program::parse(&exact).is_ok(),
        "{name}: {charge} should fit"
    );
    let over = build(&constants_leaving(-1, build, charge));
    assert_eq!(
        code_of(&over),
        Some("LOAD-TOO-MUCH-MEMORY"),
        "{name}: one byte less"
    );
}

// The charge of each case is written from the C sizes (struct 40, enum 40,
// variant 24, type 8 and its depth 2, update 16, global 16, pointer 8, index
// 4, string header 16, shared nullary variant 8), not from cost.rs.

/// A name, the charge of its table and a builder of a file around a constants table.
type Case<'a> = (&'a str, usize, Box<dyn Fn(&[u8]) -> Vec<u8> + 'a>);

fn enum_entry(variants: &[(&str, u32)]) -> Vec<u8> {
    let list: Vec<u8> = variants
        .iter()
        .flat_map(|(name, arity)| {
            [
                &u32_le(name.len())[..],
                name.as_bytes(),
                &u32_le(*arity as usize),
            ]
            .concat()
        })
        .collect();
    [&u32_le(0)[..], &u32_le(variants.len()), &list].concat()
}

#[test]
fn every_table_is_charged_by_the_c_sizes() {
    let empty = [0u8; 4];
    let no_types = [0u8; 8];
    // Struct S with fields f0 to f4: table 40, name 16 + 1, fields array 5 * 8,
    // field names 5 * (16 + 1).
    let wide = |n: usize| {
        let names: Vec<u8> = (0..n)
            .flat_map(|_| [&u32_le(1)[..], b"f"].concat())
            .collect();
        [&u32_le(1)[..], &u32_le(1), b"S", &u32_le(n), &names].concat()
    };
    let one_field = wide(1);
    let enums = |n: usize| [&u32_le(n)[..], &enum_entry(&[]).repeat(n)].concat();
    let with_variants = |arity: u32, n: usize| {
        let variants: Vec<(&str, u32)> = (0..n).map(|_| ("", arity)).collect();
        [&u32_le(1)[..], &enum_entry(&variants)].concat()
    };
    let types = |n: usize| [&u32_le(n)[..], &vec![0; n], &empty[..]].concat();
    let updates = |n: usize| {
        let one = [&u32_le(0)[..], &u32_le(1), &u32_le(0)].concat();
        [&u32_le(n)[..], &one.repeat(n)].concat()
    };
    let builtins = |n: usize| {
        let one = [&u32_le(0)[..], &u32_le(1)].concat();
        [&u32_le(n)[..], &one.repeat(n)].concat()
    };
    let record = [&u32_le(1)[..], &u32_le(0), &u32_le(0), &u32_le(0)].concat();

    let cases: Vec<Case> = vec![
        // 3 structs of no field and no name: 3 * (40 + 16).
        (
            "struct",
            3 * (40 + 16),
            Box::new(|c| file(c, &[&u32_le(3)[..], &[0; 24]].concat(), &no_types, &empty)),
        ),
        // 5 fields: 40 + 17 + 5 * 8 + 5 * 17.
        (
            "field",
            40 + 17 + 5 * 8 + 5 * 17,
            Box::new(|c| file(c, &wide(5), &no_types, &empty)),
        ),
        // 3 enums with no variant: 3 * (40 + 16).
        (
            "enum",
            3 * (40 + 16),
            Box::new(|c| file(c, &empty, &no_types, &enums(3))),
        ),
        // 5 variants with a payload: 40 + 16 + 5 * (24 + 16).
        (
            "variant",
            40 + 16 + 5 * (24 + 16),
            Box::new(|c| file(c, &empty, &no_types, &with_variants(1, 5))),
        ),
        // 5 variants without: the same and 5 * 8 for the shared value.
        (
            "nullary variant",
            40 + 16 + 5 * (24 + 16 + 8),
            Box::new(|c| file(c, &empty, &no_types, &with_variants(0, 5))),
        ),
        // 4 types: 4 * (8 + 2).
        (
            "type",
            4 * (8 + 2),
            Box::new(|c| file(c, &empty, &types(4), &empty)),
        ),
        // S(f) and 3 updates of its field 0: 40 + 17 + 8 + 17, 3 * (16 + 4).
        (
            "update",
            40 + 17 + 8 + 17 + 3 * (16 + 4),
            Box::new(|c| {
                file_with(&[
                    c,
                    &one_field,
                    &no_types,
                    &empty,
                    &updates(3),
                    &empty,
                    &empty,
                ])
            }),
        ),
        // 7 slots: 7 * 16.
        (
            "global",
            7 * 16,
            Box::new(|c| file_with(&[c, &empty, &no_types, &empty, &empty, &u32_le(7), &empty])),
        ),
        // 3 builtins with an empty key: 3 * (8 + 16).
        (
            "builtin",
            3 * (8 + 16),
            Box::new(|c| file_with(&[c, &empty, &no_types, &empty, &empty, &empty, &builtins(3)])),
        ),
        // S(f) and a record of S with one type: 40 + 17 + 8 + 17, the type 8 + 2,
        // the names array 8, the empty linked name 16, one field type 4.
        (
            "record",
            40 + 17 + 8 + 17 + (8 + 2) + 8 + 16 + 4,
            Box::new(|c| {
                file(
                    c,
                    &one_field,
                    &[&u32_le(1)[..], &[0], &record[..]].concat(),
                    &empty,
                )
            }),
        ),
        // 3 more functions of one instruction: 3 * (48 + 17 + 8 + 4).
        (
            "function",
            3 * (48 + 17 + 8 + 4),
            Box::new(|c| {
                file_ending(
                    c,
                    &empty,
                    &no_types,
                    &empty,
                    &functions_and_entry(&[1, 1, 1, 1]),
                )
            }),
        ),
        // One more function of 5 instructions: 48 + 17 + 5 * (8 + 4).
        (
            "instruction",
            48 + 17 + 5 * (8 + 4),
            Box::new(|c| file_ending(c, &empty, &no_types, &empty, &functions_and_entry(&[1, 5]))),
        ),
        // 3 enums with a record each: 3 * (40 + 16), the names array 3 * 8 and
        // the 3 names of one byte 3 * 17.
        (
            "decodable enum",
            3 * (40 + 16) + 3 * 8 + 3 * 17,
            Box::new(|c| {
                let records: Vec<u8> = b"abc"
                    .iter()
                    .enumerate()
                    .flat_map(|(i, name)| [&u32_le(i)[..], &u32_le(1), &[*name]].concat())
                    .collect();
                let optional = [&u32_le(3)[..], &records].concat();
                file_ending(
                    c,
                    &empty,
                    &no_types,
                    &enums(3),
                    &[&functions_and_entry(&[1])[..], &optional].concat(),
                )
            }),
        ),
        // One variant with 5 payload items: 40 + 16 + 24 + 16; one type 8 + 2;
        // the names array 8, the empty name 16 and 5 type indexes 5 * 4.
        (
            "payload type",
            40 + 16 + 24 + 16 + (8 + 2) + 8 + 16 + 5 * 4,
            Box::new(|c| {
                let optional = [&u32_le(1)[..], &u32_le(0), &u32_le(0), &[0; 20]].concat();
                file_ending(
                    c,
                    &empty,
                    &types(1),
                    &with_variants(5, 1),
                    &[&functions_and_entry(&[1])[..], &optional].concat(),
                )
            }),
        ),
        // S(f) 82 and one type 10; 3 instances of S: 3 * (24 + 17 for a name of
        // one byte + 4 type index), and the names array of the 3 names 3 * 8.
        (
            "struct instance",
            (40 + 17 + 8 + 17) + (8 + 2) + 3 * (24 + 17 + 4) + 3 * 8,
            Box::new(|c| {
                let instances: Vec<u8> = b"abc"
                    .iter()
                    .flat_map(|name| [&u32_le(0)[..], &u32_le(1), &[*name], &u32_le(0)].concat())
                    .collect();
                let optional = [&u32_le(0)[..], &u32_le(3), &instances].concat();
                file_ending(
                    c,
                    &one_field,
                    &types(1),
                    &empty,
                    &[&functions_and_entry(&[1])[..], &optional].concat(),
                )
            }),
        ),
        // S(f, f) 107 and T(f, f, f) 132, the types Int and List 2 * (8 + 2),
        // their records (names array 2 * 8, names of one byte 2 * 17, 5 type
        // indexes 5 * 4), the names array of the comparison 2 * 8, the array of
        // defaults of the structs 2 * 8 and the 2 and 3 field defaults of S and
        // T 5 * 8.
        (
            "field default",
            (40 + 17 + 16 + 34)
                + (40 + 17 + 24 + 51)
                + 2 * (8 + 2)
                + (2 * 8 + 2 * 17 + 5 * 4)
                + 2 * 8
                + 2 * 8
                + 5 * 8,
            Box::new(|c| {
                let record = |index: usize, name: u8, fields: usize| {
                    [
                        &u32_le(index)[..],
                        &u32_le(1),
                        &[name],
                        &u32_le(1).repeat(fields),
                    ]
                    .concat()
                };
                let types = [
                    &u32_le(2)[..],
                    &[0, 4],
                    &u32_le(0),
                    &u32_le(2),
                    &record(0, b'a', 2),
                    &record(1, b'b', 3),
                ]
                .concat();
                let default =
                    |s: usize| [&u32_le(s)[..], &u32_le(0), &u32_le(2), &u32_le(0)].concat();
                let optional = [
                    &u32_le(0)[..],
                    &u32_le(0),
                    &u32_le(2),
                    &default(0),
                    &default(1),
                ]
                .concat();
                let structs = [&u32_le(2)[..], &wide(2)[4..], &wide(3)[4..]].concat();
                file_ending(
                    c,
                    &structs,
                    &types,
                    &empty,
                    &[&functions_and_entry(&[1])[..], &optional].concat(),
                )
            }),
        ),
    ];
    for (name, charge, build) in &cases {
        assert_charged(name, *charge, build.as_ref());
    }
}

#[test]
fn a_default_that_does_not_fit_is_refused_before_its_array_is_charged() {
    // S(f) 82, the type Int 10, its record (names array 8, empty name 16, one
    // type index 4) and the names array of the comparison 8, the array of
    // defaults of the structs 8: then the 8 bytes of the field defaults of S
    // are charged, after the default is checked: an empty List is no Int.
    let build = |c: &[u8]| {
        let types = [&u32_le(1)[..], &[0], &u32_le(1), &[0; 12]].concat();
        let default = [&u32_le(0)[..], &u32_le(0), &u32_le(2), &u32_le(0)].concat();
        let optional = [&u32_le(0)[..], &u32_le(0), &u32_le(1), &default].concat();
        let structs = [
            &u32_le(1)[..],
            &u32_le(1),
            b"S",
            &u32_le(1),
            &u32_le(1),
            b"f",
        ]
        .concat();
        file_ending(
            c,
            &structs,
            &types,
            &[0; 4],
            &[&functions_and_entry(&[1])[..], &optional].concat(),
        )
    };
    let charged_before = (40 + 17 + 8 + 17) + (8 + 2) + (8 + 16 + 4) + 8 + 8;
    let bytes = build(&constants_leaving(0, &build, charged_before));
    assert_eq!(
        Program::parse(&bytes).err(),
        Some(LoadError::FieldDefault {
            what: DefaultFault::Type
        })
    );
}
