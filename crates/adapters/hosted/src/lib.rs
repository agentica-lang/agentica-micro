//! Shared hosted adapter helpers for `std` targets (`native` and `wasi`).

pub mod cli;
pub mod heap;

use std::io::{self, BufWriter, ErrorKind, IsTerminal, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use micro_ports::{Clock, Console, Memory, READER_GONE, StdinRead, WriteError};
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

#[derive(Clone, Copy, Default)]
struct StreamState {
    failure: Option<WriteError>,
    returned: bool,
}

impl StreamState {
    fn check(&mut self) -> Result<(), WriteError> {
        if let Some(failure) = self.failure {
            self.returned = true;
            return Err(failure);
        }
        Ok(())
    }

    fn record(&mut self, write: impl FnOnce() -> io::Result<()>) {
        if self.failure.is_none() {
            self.failure = write().err().as_ref().map(classify);
        }
    }
}

/// Buffered standard output (flushed immediately when connected to a terminal)
/// and unbuffered standard error.
pub struct StdConsole {
    stdout: BufWriter<io::Stdout>,
    tty: bool,
    stdout_state: StreamState,
    stderr_state: StreamState,
}

impl StdConsole {
    pub fn new() -> Self {
        Self {
            stdout: BufWriter::new(io::stdout()),
            tty: io::stdout().is_terminal(),
            stdout_state: StreamState::default(),
            stderr_state: StreamState::default(),
        }
    }

    pub fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.stdout_state.check()?;
        heap::host_io(|| {
            self.stdout_state.record(|| {
                self.stdout.write_all(bytes)?;
                if self.tty {
                    self.stdout.flush()?;
                }
                Ok(())
            });
        });
        self.stdout_state.check()
    }

    fn write_stderr(&mut self, bytes: &[u8], newline: bool) -> Result<(), WriteError> {
        self.stderr_state.check()?;
        heap::host_io(|| {
            self.stdout_state.record(|| self.stdout.flush());
            self.stderr_state.record(|| {
                let mut stderr = io::stderr().lock();
                stderr.write_all(bytes)?;
                if newline {
                    stderr.write_all(b"\n")?;
                }
                Ok(())
            });
        });
        Ok(())
    }

    fn finish(&mut self) -> OutputFailures {
        self.stdout_state.record(|| self.stdout.flush());
        OutputFailures {
            stdout: self.stdout_state,
            stderr: self.stderr_state,
        }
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
        self.console.write_stderr(bytes, false)
    }

    fn write_stderr_line(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stderr(bytes, true)
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        heap::host_io(|| self.reader.read_stdin(buf))
    }
}

#[derive(Default)]
struct OutputFailures {
    stdout: StreamState,
    stderr: StreamState,
}

impl OutputFailures {
    fn settle(&self, exit: Exit) -> (i32, Option<Diagnostic>) {
        if let Exit::Failed(d) = exit {
            return (exit.process_code(), Some(d));
        }
        let failures = [self.stdout.failure, self.stderr.failure];
        if failures.contains(&Some(WriteError::Failed)) {
            return (1, Some(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
        }
        if exit == Exit::Code(0) && failures.contains(&Some(WriteError::Gone)) {
            return (Exit::Code(READER_GONE).process_code(), None);
        }
        (exit.process_code(), None)
    }
}

fn report_exit(
    vm: &Vm<'_>,
    exit: Exit,
    mut failures: OutputFailures,
    json: bool,
    mut stderr: impl Write,
) -> i32 {
    if let Some(summary) = vm.task_summary() {
        failures
            .stderr
            .record(|| stderr.write_all(summary.as_bytes()));
    }
    let stderr_available = failures.stderr.failure.is_none();
    let (code, diagnostic) = failures.settle(exit);
    if stderr_available && let Some(d) = diagnostic {
        let stdout_failed = failures.stdout.failure == Some(WriteError::Failed);
        let line = if matches!(exit, Exit::Code(_))
            || (stdout_failed && failures.stdout.returned && d.code == Code::RuntimeInternal)
        {
            vm.output_failure_diagnostic(stdout_failed, json).into()
        } else if json {
            vm.diagnostic_json(&d)
        } else {
            vm.diagnostic_text(&d)
        };
        let _ = stderr.write_all(line.as_bytes());
    }
    code
}

pub fn run_with<R: StdinReader>(
    options: Options,
    bytes: &[u8],
    mut host: HostedHost<R>,
    wait: impl FnMut(&mut HostedHost<R>, Wait),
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
            OutputFailures::default(),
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
        host.console.finish(),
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
                report_exit(
                    &vm,
                    Exit::Failed(d),
                    OutputFailures::default(),
                    json,
                    &mut buffer[..],
                )
            });
            assert_eq!(Counting::attempts(), attempts);
            assert_eq!(code, 70);
            assert_eq!(&buffer[..expected.len()], expected.as_bytes());
            assert_eq!(buffer[expected.len()], 0);
        }
    }
}
