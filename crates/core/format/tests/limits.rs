#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod common;

use common::{file_with_constants, repeated_constants};
use micro_format::{LoadError, MAX_FILE_BYTES, Program};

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
// (cost.rs). Here the file is 97 bytes plus the entries, and the C loader
// allocates 157 bytes plus 16 per constant, so 12 n + 157 <= 1 MiB + 388 holds
// up to n = 87,400. The same on every target: no size_of.
const LAST_THAT_FITS: usize = 87_400;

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

#[test]
fn structs_are_charged_40_bytes_and_16_for_each_name() {
    // An empty struct is 8 bytes in the file; for the C loader it is 40 for the
    // table entry and 16 for the empty name: 24 n + 157 <= 1 MiB + 388.
    let program = |n: usize| {
        let structs = [&common::u32_le(n)[..], &vec![0; n * 8]].concat();
        common::file(&[0; 4], &structs, &[0; 8], &[0; 4])
    };
    assert_eq!(
        Program::parse(&program(43_700)).unwrap().structs.len(),
        43_700
    );
    assert_eq!(code_of(&program(43_701)), Some("LOAD-TOO-MUCH-MEMORY"));
}
