//! The `.agcb` file: bytes in, a checked program out. Pure: no I/O, no clock.
#![no_std]
#![forbid(unsafe_code)]

mod error;
mod header;
mod reader;
pub mod version;

pub use error::LoadError;
pub use header::Header;
