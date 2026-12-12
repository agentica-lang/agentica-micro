//! The one place that says which files this VM reads (AGENTS.md, "Versions").

pub const MAGIC: [u8; 4] = *b"AGCB";

/// `AGC_FORMAT_VERSION` of the pinned release (`vm/value.h` upstream).
pub const FORMAT_VERSION: u32 = 6;

/// The `VERSION` of the pinned release. A file from another release is refused.
pub const AGENTICA_VERSION: &str = "0.44.0-beta.1";
