#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_vm::{Code, Vm};

fn code_of(bytes: &[u8]) -> Option<Code> {
    Vm::load(bytes).err().map(|e| e.code())
}

/// The sections after the constants: empty tables, one function and the entry.
const AFTER_CONSTANTS: [u8; 77] = {
    let mut bytes = [0u8; 77];
    // structs, types and records, enums, updates, globals, builtins: all empty
    // (28 bytes of zeros), then one function named "f" with 1 register and one
    // instruction, RETURN R0 (op 19), and the entry 0.
    bytes[28] = 1; // function count
    bytes[32] = 1; // name length
    bytes[36] = b'f';
    bytes[45] = 1; // registers
    bytes[57] = 1; // instruction count
    bytes[61] = 19; // RETURN
    bytes
};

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
    let float32 = file_with_constants(&[1, 0, 0, 0, 9, 0, 0, 0, 0]);
    assert_eq!(code_of(&float32), Some(Code::LoadUnsupportedFloat32));
    let uint64 = file_with_constants(&[1, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(code_of(&uint64), None);
    assert_eq!(code_of(&file_with_constants(&[0, 0, 0, 0])), None);
}
