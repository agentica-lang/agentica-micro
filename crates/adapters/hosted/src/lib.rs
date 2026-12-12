//! Shared hosted adapter helpers for `std` targets (`native` and `wasi`).

pub mod cli;
pub mod heap;

use std::io::{self, BufWriter, ErrorKind, IsTerminal, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use micro_ports::{Clock, Console, Host, Memory, READER_GONE, StdinRead, WriteError};
use micro_vm::{Code, Diagnostic, Exit, Span, TURN_STEPS, Vm, Wait, run_to_end};

use cli::Options;

pub struct StdClock {
    start: Instant,
}

impl StdClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for StdClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for StdClock {
    fn now_ns(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn wall_ms(&self) -> Option<i64> {
        let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        i64::try_from(elapsed.as_millis()).ok()
    }
}

pub fn classify(error: &io::Error) -> WriteError {
    if error.kind() == ErrorKind::BrokenPipe {
        WriteError::Gone
    } else {
        WriteError::Failed
    }
}

/// Buffered standard output (flushed immediately when connected to a terminal)
/// and unbuffered standard error.
pub struct StdConsole {
    stdout: BufWriter<io::Stdout>,
    tty: bool,
}

impl StdConsole {
    pub fn new() -> Self {
        Self {
            stdout: BufWriter::new(io::stdout()),
            tty: io::stdout().is_terminal(),
        }
    }

    pub fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        heap::host_io(|| {
            self.stdout.write_all(bytes).map_err(|e| classify(&e))?;
            if self.tty {
                self.stdout.flush().map_err(|e| classify(&e))?;
            }
            Ok(())
        })
    }

    pub fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        heap::host_io(|| io::stderr().write_all(bytes).map_err(|e| classify(&e)))
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.stdout.flush()
    }
}

impl Default for StdConsole {
    fn default() -> Self {
        Self::new()
    }
}

pub trait StdinReader {
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead;
}

/// Hosted `Host` implementation sharing `StdClock`, `heap::available`, and
/// `StdConsole` across `std` adapters (`native` and `wasi`).
pub struct HostedHost<R> {
    clock: StdClock,
    console: StdConsole,
    pub reader: R,
}

impl<R> HostedHost<R> {
    pub fn new(reader: R) -> Self {
        Self {
            clock: StdClock::new(),
            console: StdConsole::new(),
            reader,
        }
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.console.flush()
    }
}

impl<R> Clock for HostedHost<R> {
    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }

    fn wall_ms(&self) -> Option<i64> {
        self.clock.wall_ms()
    }
}

impl<R> Memory for HostedHost<R> {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl<R: StdinReader> Console for HostedHost<R> {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stdout(bytes)
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stderr(bytes)
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        heap::host_io(|| self.reader.read_stdin(buf))
    }
}

/// The exit status once the run is over, and the diagnostic to print. As in
/// `vm/launch.c`: a reader that left turns a plain end or an
/// exit of 0 into 141 (the raw code decides, so `System.exit(256)` stays 0);
/// another write failure at the end is `RUNTIME-INTERNAL`.
pub fn settle(exit: Exit, flushed: io::Result<()>) -> (i32, Option<Diagnostic>) {
    let internal = || Diagnostic::new(Code::RuntimeInternal).at(Span(0));
    match (exit, flushed) {
        (Exit::Failed(d), _) => (exit.process_code(), Some(d)),
        (Exit::Code(_), Ok(())) => (exit.process_code(), None),
        (Exit::Code(raw), Err(e)) if e.kind() == ErrorKind::BrokenPipe => (
            Exit::Code(if raw == 0 { READER_GONE } else { raw }).process_code(),
            None,
        ),
        (Exit::Code(_), Err(_)) => (1, Some(internal())),
    }
}

pub fn report_exit(
    vm: &Vm<'_>,
    exit: Exit,
    flushed: io::Result<()>,
    json: bool,
    mut stderr: impl Write,
) -> i32 {
    let (code, diagnostic) = settle(exit, flushed);
    if let Some(summary) = vm.task_summary() {
        let _ = stderr.write_all(summary.as_bytes());
    }
    if let Some(d) = diagnostic {
        let line = if json {
            vm.diagnostic_json(&d)
        } else {
            vm.diagnostic_text(&d)
        };
        let _ = stderr.write_all(line.as_bytes());
    }
    code
}

pub fn run_with<H: Host>(
    options: Options,
    bytes: &[u8],
    mut host: H,
    wait: impl FnMut(&mut H, Wait),
    flush: impl FnOnce(&mut H) -> io::Result<()>,
) -> Result<i32, String> {
    let mut vm = Vm::load(bytes).map_err(|e| format!("invalid bytecode: {e}"))?;
    vm.set_json_diagnostics(options.json);
    vm.defer_task_summary();
    let program_name = options.file.to_string_lossy();
    if let Err(d) = vm
        .set_program_name(&program_name)
        .and_then(|()| vm.set_args(&options.args))
    {
        return Ok(report_exit(
            &vm,
            Exit::Failed(d),
            Ok(()),
            options.json,
            io::stderr(),
        ));
    }
    drop(program_name);
    drop(options.file);
    drop(options.args);
    let heap_limit = heap::RunLimit::new(options.max_heap);
    if let Some(limit) = options.max_steps {
        vm.set_max_steps(limit);
    }
    let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, wait)
        .unwrap_or_else(|_| Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
    drop(heap_limit);
    Ok(report_exit(
        &vm,
        exit,
        flush(&mut host),
        options.json,
        io::stderr(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use micro_testkit::Counting;

    #[global_allocator]
    static COUNTING: Counting = Counting;

    #[test]
    fn heap_limit_reports_with_no_allocator_headroom() {
        let bytes = include_bytes!("../../../../fixtures/conformance/system-exit.agcb");
        let vm = Vm::load(bytes).unwrap();
        let d = Diagnostic::new(Code::RuntimeHeapLimit).at(Span(0));
        for (json, expected) in [
            (
                false,
                "agentica: RUNTIME-HEAP-LIMIT: the program needs more memory than --max-heap allows\n",
            ),
            (
                true,
                "{\"code\":\"RUNTIME-HEAP-LIMIT\",\"message\":\"the program needs more memory than --max-heap allows\"}\n",
            ),
        ] {
            let mut buffer = [0; 128];
            let attempts = Counting::attempts();
            let code = Counting::with_limit(0, || {
                report_exit(&vm, Exit::Failed(d), Ok(()), json, &mut buffer[..])
            });
            assert_eq!(Counting::attempts(), attempts);
            assert_eq!(code, 70);
            assert_eq!(&buffer[..expected.len()], expected.as_bytes());
            assert_eq!(buffer[expected.len()], 0);
        }
    }
}
