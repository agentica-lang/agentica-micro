//! What the host gives the VM. Traits only: no logic, no I/O.
#![no_std]
#![forbid(unsafe_code)]

use core::num::NonZeroUsize;

/// A monotonic clock, in nanoseconds from an origin the host picks.
pub trait Clock {
    fn now_ns(&self) -> u64;
}

/// The reader or writer is gone (a closed pipe, a full buffer, no console).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdinRead {
    /// At least one byte was copied into the buffer.
    Bytes(NonZeroUsize),
    /// No data now; more may come. The VM waits instead of blocking.
    Pending,
    Eof,
}

pub trait Console {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    /// Never blocks. `buf` is not empty.
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead;
}

pub trait Host: Clock + Console {}

impl<T: Clock + Console> Host for T {}
