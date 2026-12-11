//! `agentica-micro-wasi run [--max-steps N] [--max-heap SIZE] [--json] -- prog.agcb ARGS`.
//!
//! WASI preview 1 adapter (`wasm32-wasip1`): loads and runs `.agcb` bytecode
//! with the same CLI forms and exit codes as the native adapter.

mod poll;

use std::io::{self, Read};
use std::process::ExitCode;

use micro_hosted::heap;
use micro_hosted::{StdClock, StdConsole, cli, run_with};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: heap::Counting = heap::Counting;

struct WasiHost {
    clock: StdClock,
    console: StdConsole,
}

impl Clock for WasiHost {
    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }

    fn wall_ms(&self) -> Option<i64> {
        self.clock.wall_ms()
    }
}

impl Memory for WasiHost {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl Console for WasiHost {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stdout(bytes)
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stderr(bytes)
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        heap::host_io(|| {
            poll::read_stdin_with(poll::poll_stdin_now, |b| io::stdin().lock().read(b), buf)
        })
    }
}

fn main() -> ExitCode {
    cli::run_cli(|options, bytes| {
        let host = WasiHost {
            clock: StdClock::new(),
            console: StdConsole::new(),
        };
        run_with(
            options,
            bytes,
            host,
            |host, wait| poll::wait_step(host, wait, |_, plan| poll::wait_until(plan)),
            |host| host.console.flush(),
        )
    })
}
