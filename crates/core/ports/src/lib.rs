//! What the host gives the VM. Traits only: no logic, no I/O.
#![no_std]
#![forbid(unsafe_code)]

/// A monotonic clock, in nanoseconds from an origin the host picks.
pub trait Clock {
    fn now_ns(&self) -> u64;
}

pub enum StdinRead {
    Bytes(usize),
    /// No data now; more may come. The VM waits instead of blocking.
    Pending,
    Eof,
}

pub trait Console {
    fn write_stdout(&mut self, bytes: &[u8]);
    fn write_stderr(&mut self, bytes: &[u8]);
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead;
}

pub trait Host: Clock + Console {}

impl<T: Clock + Console> Host for T {}
