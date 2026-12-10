#![allow(clippy::unwrap_used)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_vm::{Code, Vm};

fn code_of(bytes: &[u8]) -> Option<Code> {
    Vm::load(bytes).err().map(|e| e.code())
}

/// The sections after the constants: structs, types and records, enums,
/// updates, globals and builtins, all empty.
const AFTER_CONSTANTS: [u8; 28] = [0; 28];

/// A header, one source, one span, then the given constants table.
fn file_with_constants(constants: &[u8]) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(FORMAT_VERSION.to_le_bytes());
    let version = AGENTICA_VERSION.as_bytes();
    bytes.extend(u32::try_from(version.len()).unwrap().to_le_bytes());
    bytes.extend(version);
    bytes.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend([
        1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0,
    ]);
    bytes.extend(constants);
    bytes.extend(AFTER_CONSTANTS);
    bytes
}

#[test]
fn load_goes_through_the_format_and_reports_its_code() {
    assert_eq!(code_of(b"nope"), Some(Code::LoadBadMagic));
}

#[test]
fn load_refuses_what_a_minimal_vm_does_not_run() {
    let uint64 = file_with_constants(&[1, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(code_of(&uint64), Some(Code::LoadUnsupportedUint64));
    assert_eq!(code_of(&file_with_constants(&[0, 0, 0, 0])), None);
}
