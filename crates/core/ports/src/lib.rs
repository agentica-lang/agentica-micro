//! What the host gives the VM. Traits only: no logic, no I/O.
#![no_std]
#![forbid(unsafe_code)]

use core::num::NonZeroUsize;

/// A coarse monotonic sample with the same origin as [`Clock::now_ns`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoarseClock {
    /// Elapsed milliseconds at the last tick.
    pub now_ms: u64,
    /// Clock resolution rounded up to whole milliseconds.
    pub tick_ms: u64,
}

/// A monotonic clock, in nanoseconds from an origin the host picks, and an
/// optional UTC wall clock in milliseconds since the Unix epoch.
pub trait Clock {
    fn now_ns(&self) -> u64;

    /// Sample the coarse clock for long channel waits. `None` selects the
    /// exact clock, as on WASI, QEMU and non-Linux hosts.
    fn coarse(&self) -> Option<CoarseClock> {
        None
    }

    /// Wall clock in UTC milliseconds since the Unix epoch, or `None` when
    /// unavailable.
    fn wall_ms(&self) -> Option<i64> {
        None
    }
}

/// The exit code of a run whose reader is gone (`AGC_EXIT_READER_GONE`).
pub const READER_GONE: i64 = 141;

/// Why a write failed. A full buffer is not an error: the adapter waits for
/// room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// The reader is gone (a closed pipe, `EPIPE`): the run ends quietly with
    /// exit code 141, as the C VM does.
    Gone,
    /// Any other failure (no console, a full disk): `RUNTIME-INTERNAL`.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdinRead {
    /// At least one byte was copied into the buffer.
    Bytes(NonZeroUsize),
    /// No data now; more may come. The VM waits instead of blocking.
    Pending,
    Eof,
    /// The read failed: `RUNTIME-INTERNAL`.
    Failed,
}

pub trait Console {
    /// A zero-length slice is never sent.
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    fn flush_stdout(&mut self) -> Result<(), WriteError> {
        Ok(())
    }
    fn write_notice(&mut self, bytes: &[u8]) {
        let _ = self.write_stderr(bytes);
    }
    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    fn write_stderr_line(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        if !bytes.is_empty() {
            self.write_stderr(bytes)?;
        }
        self.write_stderr(b"\n")
    }

    /// Never blocks. `buf` is not empty.
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead;
}

/// Bytes left in the host's heap, or `usize::MAX` when unknown or unlimited.
pub trait Memory {
    fn available(&self) -> usize;
}

pub trait Host: Clock + Console + Memory {}

impl<T: Clock + Console + Memory> Host for T {}
