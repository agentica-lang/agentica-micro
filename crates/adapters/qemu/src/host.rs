use alloc::vec::Vec;
use cortex_m_semihosting::hio::{self, HostStream};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};

use crate::heap;

/// Returns the semihosting `SYS_CLOCK` value in centiseconds (10 ms ticks).
pub fn clock_cs() -> u32 {
    // SAFETY: semihosting `SYS_CLOCK` (0x10) takes a null parameter block.
    let raw = unsafe { cortex_m_semihosting::syscall!(CLOCK) };
    if raw == usize::MAX { 0 } else { raw as u32 }
}

pub struct QemuHost {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    output: Option<HostStream>,
    errors: Option<HostStream>,
    base_cs: u32,
    virtual_ns: u64,
}

impl QemuHost {
    pub fn new() -> Self {
        Self {
            stdout: Vec::new(),
            stderr: Vec::new(),
            output: None,
            errors: None,
            base_cs: clock_cs(),
            virtual_ns: 0,
        }
    }

    pub fn advance_to(&mut self, until_ns: u64) {
        let now = self.now_ns();
        if until_ns > now {
            self.virtual_ns = self.virtual_ns.saturating_add(until_ns - now);
        }
    }
}

impl Clock for QemuHost {
    fn now_ns(&self) -> u64 {
        let elapsed_cs = clock_cs().saturating_sub(self.base_cs) as u64;
        elapsed_cs
            .saturating_mul(10_000_000)
            .saturating_add(self.virtual_ns)
    }
}

impl Memory for QemuHost {
    fn available(&self) -> usize {
        heap::available()
    }
}

fn write(
    capture: &mut Vec<u8>,
    stream: &mut Option<HostStream>,
    open: fn() -> Result<HostStream, ()>,
    bytes: &[u8],
) -> Result<(), WriteError> {
    if cfg!(user_program) {
        let stream = match stream {
            Some(stream) => stream,
            None => stream.insert(open().map_err(|_| WriteError::Failed)?),
        };
        return stream.write_all(bytes).map_err(|_| WriteError::Failed);
    }
    heap::host_io(|| {
        capture
            .try_reserve(bytes.len())
            .map_err(|_| WriteError::Failed)?;
        capture.extend_from_slice(bytes);
        Ok(())
    })
}

impl Console for QemuHost {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        write(&mut self.stdout, &mut self.output, hio::hstdout, bytes)
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        write(&mut self.stderr, &mut self.errors, hio::hstderr, bytes)
    }

    fn read_stdin(&mut self, _buf: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}
