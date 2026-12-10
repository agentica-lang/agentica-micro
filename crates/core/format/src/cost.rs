//! What the load budget charges. These are the sizes the C loader allocates on
//! a 64-bit host (`vm/loader.c` and `vm/value.h` of the pinned release), fixed
//! here so that a file loads or fails the same on every target, whatever the
//! size of a Rust type. Moving the pin may change them.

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
