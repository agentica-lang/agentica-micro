//! `agentica-micro-wasi run [--max-steps N] [--max-heap SIZE] [--json] -- prog.agcb ARGS`.
//!
//! WASI preview 1 adapter (`wasm32-wasip1`): loads and runs `.agcb` bytecode
//! with the same CLI forms and exit codes as the native adapter.

mod poll;

use std::process::ExitCode;

use micro_hosted::{HostedHost, StdinReader, cli, run_with};
use micro_ports::StdinRead;

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: micro_hosted::heap::Counting = micro_hosted::heap::Counting;

struct WasiStdin;

impl StdinReader for WasiStdin {
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        poll::read_stdin_now(buf)
    }
}

fn main() -> ExitCode {
    cli::run_cli(|options, bytes| {
        let host = HostedHost::new(WasiStdin);
        let wait = |host: &mut HostedHost<WasiStdin>, wait| {
            poll::wait_step(host, wait, |_, plan| poll::wait_until(plan))
        };
        run_with(options, &bytes, host, None, wait, || None)
    })
}
