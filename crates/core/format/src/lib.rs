//! The `.agcb` file: bytes in, a checked program out. Pure: no I/O, no clock.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod constants;
mod cost;
mod error;
mod head;
mod header;
mod reader;
mod sources;
mod spans;
pub mod version;

pub use constants::Constant;
pub use error::LoadError;
pub use head::Head;
pub use header::Header;
pub use reader::MAX_FILE_BYTES;
pub use sources::Source;
pub use spans::SpanRecord;
