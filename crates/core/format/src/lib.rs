//! The `.agcb` file: bytes in, a checked program out. Pure: no I/O, no clock.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod builtins;
mod constants;
mod cost;
mod enums;
mod error;
mod functions;
mod header;
mod instructions;
mod json;
mod limits;
mod opcode;
mod program;
mod reader;
mod sources;
mod spans;
mod structs;
mod types;
mod updates;
pub mod version;

pub use builtins::Builtin;
pub use constants::Constant;
pub use enums::{Enum, Variant};
pub use error::{
    BuiltinFault, DefaultFault, EmptySection, EntryFault, FunctionFault, IndexKind,
    InstructionFault, Limit, LoadError, Needs, RecordKind, Table, UpdateFault,
};
pub use functions::Function;
pub use header::Header;
pub use opcode::{Instr, Op, Word};
pub use program::Program;
pub use reader::MAX_FILE_BYTES;
pub use sources::Source;
pub use spans::SpanRecord;
pub use structs::Struct;
pub use types::Type;
pub use updates::Update;
