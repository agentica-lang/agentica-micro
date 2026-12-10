//! What the load budget charges. These are the sizes the C loader allocates on
//! a 64-bit host (`vm/loader.c` and `vm/value.h` of the pinned release), fixed
//! here so that a file loads or fails the same on every target, whatever the
//! size of a Rust type. Moving the pin may change them.
//!
//! They are the sizes of C, not of this crate: the host may use more (a
//! `StructRecord` of the typed JSON records is 48 bytes here and 24 in C, a
//! `Function` about 72 and 48). The budget is a bound on what a file may ask
//! for, the same on every target, and every reservation is fallible.

/// `sizeof(agc_string)`: byte count and character count. A string is charged
/// this much plus its bytes.
pub(crate) const STRING_HEADER: usize = 16;

/// `sizeof(agc_bytes)`: the length. Bytes are charged this much plus their
/// bytes, and nothing when empty.
pub(crate) const BYTES_HEADER: usize = 8;

/// `sizeof(agc_source)`.
pub(crate) const SOURCE: usize = 56;

/// Per line of a source: two arrays of `u32`, line starts and line lengths.
pub(crate) const LINE: usize = 8;

/// `sizeof(agc_span)`.
pub(crate) const SPAN: usize = 20;

/// `sizeof(agc_value)`.
pub(crate) const CONSTANT: usize = 16;

/// `sizeof(agc_struct_def)`.
pub(crate) const STRUCT: usize = 40;

/// A pointer: the array of a struct's field names, the array of names that
/// is sorted to find a repeat, the table of builtins.
pub(crate) const POINTER: usize = 8;

/// A `u32` index: field types, payload types, updated fields.
pub(crate) const INDEX: usize = 4;

/// `sizeof(agc_type)`.
pub(crate) const TYPE: usize = 8;

/// The `u16` depth of each type, kept while the types are read.
pub(crate) const TYPE_DEPTH: usize = 2;

/// `sizeof(agc_enum_def)`.
pub(crate) const ENUM: usize = 40;

/// `sizeof(agc_variant_def)`.
pub(crate) const VARIANT: usize = 24;

/// The shared value of a variant without a payload, `sizeof(agc_enum)`.
pub(crate) const NULLARY_VARIANT: usize = 8;

/// `sizeof(agc_update_def)`.
pub(crate) const UPDATE: usize = 16;

/// `sizeof(agc_value)` for each Globals slot.
pub(crate) const GLOBAL: usize = 16;

/// `sizeof(agc_function)`.
pub(crate) const FUNCTION: usize = 48;

/// `sizeof(agc_instr)`.
pub(crate) const INSTRUCTION: usize = 8;

/// The `u32` span index of each instruction.
pub(crate) const INSTRUCTION_SPAN: usize = 4;

/// `sizeof(agc_instance_def)`.
pub(crate) const INSTANCE: usize = 24;

/// `sizeof(agc_field_default)`.
pub(crate) const FIELD_DEFAULT: usize = 8;
