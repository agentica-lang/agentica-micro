//! The interpreter and the cooperative scheduler.
#![no_std]
#![forbid(unsafe_code)]

mod run;

pub use micro_diag::{Code, Diagnostic, Span};
pub use micro_format::LoadError;
pub use run::{Exit, Run, Status, Stuck, Wait, run_to_end};

use micro_format::Head;

pub struct Vm {}

impl Vm {
    /// The one way in for an adapter: bytes of an `.agcb`, never `format`.
    pub fn load(bytes: &[u8]) -> Result<Self, LoadError> {
        let _head = Head::parse(bytes)?;
        Ok(Self {})
    }
}
