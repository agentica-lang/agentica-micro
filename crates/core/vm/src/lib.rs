//! The interpreter and the cooperative scheduler.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod interp;
mod run;

pub use interp::{HEAP_MARGIN, MAX_FRAMES, MAX_REGISTERS, TURN_STEPS, Vm};
pub use micro_diag::{Code, Diagnostic, Span};
pub use micro_format::LoadError;
pub use run::{Exit, Run, Status, Stuck, Wait, run_to_end};
