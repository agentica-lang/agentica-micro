#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_format::{Head, LoadError};

const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;

/// A valid file whose constants are `n` Voids: one byte each in the file, many
/// more in memory.
fn file_of_voids(n: usize) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(FORMAT_VERSION.to_le_bytes());
    bytes.extend(u32::try_from(AGENTICA_VERSION.len()).unwrap().to_le_bytes());
    bytes.extend(AGENTICA_VERSION.as_bytes());
    bytes.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // one source: "" and ""
    bytes.extend([1, 0, 0, 0]); // one span
    bytes.extend([0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    bytes.extend(u32::try_from(n).unwrap().to_le_bytes());
    bytes.resize(bytes.len() + n, 0); // kind 0, Void
    bytes
}

#[test]
fn a_file_over_256_mib_is_refused_before_it_is_read() {
    // Zeroed pages that nothing touches.
    let over = vec![0u8; MAX_FILE_BYTES + 1];
    assert_eq!(
        Head::parse(&over).err().map(|e| e.code().as_str()),
        Some("LOAD-FILE-TOO-LARGE")
    );
    // At the limit the size is accepted; the zeros fail later, as a bad magic.
    assert_eq!(
        Head::parse(&over[..MAX_FILE_BYTES]).err(),
        Some(LoadError::BadMagic)
    );
}

#[test]
fn memory_is_charged_against_four_times_the_file_plus_one_mib() {
    let fits = file_of_voids(10_000);
    assert_eq!(Head::parse(&fits).unwrap().constants.len(), 10_000);

    // The count passes (one byte per constant is in the file); the table does not fit.
    let too_big = file_of_voids(100_000);
    assert_eq!(
        Head::parse(&too_big).err().map(|e| e.code().as_str()),
        Some("LOAD-TOO-MUCH-MEMORY")
    );
}
