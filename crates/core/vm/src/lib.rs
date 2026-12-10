//! The interpreter and the cooperative scheduler.
#![no_std]
#![forbid(unsafe_code)]

mod run;

pub use micro_diag::{Code, Diagnostic, Span};
pub use micro_format::LoadError;
pub use run::{Exit, Run, Status, Stuck, Wait, run_to_end};

use micro_format::Header;

pub struct Vm {}

impl Vm {
    /// The one way in for an adapter: bytes of an `.agcb`, never `format`.
    pub fn load(bytes: &[u8]) -> Result<Self, LoadError> {
        let (_header, _sections) = Header::parse(bytes)?;
        Ok(Self {})
    }
}
