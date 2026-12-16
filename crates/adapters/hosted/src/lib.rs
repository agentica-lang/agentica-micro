//! Shared hosted adapter helpers for `std` targets (`native` and `wasi`).

pub mod cli;
pub mod heap;
#[cfg(target_os = "linux")]
mod linux_clock;
mod output;

use std::io::{self, ErrorKind};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use micro_ports::{
    Clock, CoarseClock, Console, HostCall, HostFunction, HostRegistry, HostReturn, HostType,
    HostValue, Memory, StdinRead, WriteError,
};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm, Wait, run_to_end};

use cli::Options;
pub use output::StdConsole;
use output::{OutputFailures, report_exit};

pub struct StdClock {
    start: Instant,
    #[cfg(target_os = "linux")]
    coarse: Option<(u64, u64)>,
}

impl StdClock {
    pub fn new() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            coarse: linux_clock::tick_ms().zip(linux_clock::exact_ns()),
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
        let elapsed = || u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        #[cfg(target_os = "linux")]
        if let Some((_, origin)) = self.coarse {
            return linux_clock::exact_ns().unwrap_or_else(|| origin.saturating_add(elapsed()));
        }
        elapsed()
    }

    #[cfg(target_os = "linux")]
    fn coarse(&self) -> Option<CoarseClock> {
        linux_clock::sample(self.coarse?.0)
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

    fn coarse(&self) -> Option<CoarseClock> {
        self.clock.coarse()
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

    fn flush_stdout(&mut self) -> Result<(), WriteError> {
        self.console.flush_stdout()
    }

    fn write_notice(&mut self, bytes: &[u8]) {
        self.console.write_notice(bytes);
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

struct HostedRun<'a, 'b>(&'a mut Vm<'b>);

impl<R: StdinReader> Run<HostedHost<R>> for HostedRun<'_, '_> {
    fn run(&mut self, host: &mut HostedHost<R>, budget: u32) -> Status {
        let status = self.0.run(host, budget);
        if !matches!(status, Status::Finished(_)) {
            host.console.end_turn();
        }
        status
    }
}

pub fn run_with<R: StdinReader>(
    options: Options,
    bytes: &[u8],
    mut host: HostedHost<R>,
    wait: impl FnMut(&mut HostedHost<R>, Wait),
) -> Result<i32, String> {
    // The badge `Screen` module has no screen to play on here:
    // its calls fail, and a program that handles the error (the
    // hub does) runs on without the GIF.
    static ONE_CLIP: [HostType; 1] = [HostType::Resource("Screen.Clip")];
    let no_screen = |_args: Vec<HostValue>| Err("no screen here");
    // `close` is declared infallible, and leaving draw mode
    // (`mode("text")`) always succeeds: there is no mode to leave.
    let no_op = |_args: Vec<HostValue>| Ok(HostCall::Done(HostValue::Void));
    let mode = |args: Vec<HostValue>| match args.first() {
        Some(HostValue::String(name)) if name == "text" => Ok(HostCall::Done(HostValue::Void)),
        _ => Err("no screen here"),
    };
    // `key` has no error channel: with no keyboard it simply
    // never reports a key down.
    let no_key = |_args: Vec<HostValue>| Ok(HostCall::Done(HostValue::Int(-1)));
    let screen_functions = [
        HostFunction {
            key: "Screen.open",
            params: &[],
            returns: HostReturn::Result(HostType::Resource("Screen.Clip")),
            call: &no_screen,
        },
        HostFunction {
            key: "Screen.next",
            params: &ONE_CLIP,
            returns: HostReturn::Result(HostType::Int),
            call: &no_screen,
        },
        HostFunction {
            key: "Screen.close",
            params: &ONE_CLIP,
            returns: HostReturn::Value(HostType::Void),
            call: &no_op,
        },
        HostFunction {
            key: "Screen.mode",
            params: &[HostType::String],
            returns: HostReturn::Result(HostType::Void),
            call: &mode,
        },
        HostFunction {
            key: "Screen.line",
            params: &[HostType::Int; 6],
            returns: HostReturn::Result(HostType::Void),
            call: &no_screen,
        },
        HostFunction {
            key: "Screen.rect",
            params: &[HostType::Int; 5],
            returns: HostReturn::Result(HostType::Void),
            call: &no_screen,
        },
        HostFunction {
            key: "Screen.text",
            params: &[
                HostType::Int,
                HostType::Int,
                HostType::Int,
                HostType::String,
            ],
            returns: HostReturn::Result(HostType::Void),
            call: &no_screen,
        },
        HostFunction {
            key: "Screen.present",
            params: &[],
            returns: HostReturn::Result(HostType::Void),
            call: &no_screen,
        },
        HostFunction {
            key: "Screen.key",
            params: &[],
            returns: HostReturn::Value(HostType::Int),
            call: &no_key,
        },
    ];
    let mut vm = Vm::load_with_registry(bytes, HostRegistry::new(&screen_functions))
        .map_err(|e| format!("invalid bytecode: {e}"))?;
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
    let exit = run_to_end(&mut HostedRun(&mut vm), &mut host, TURN_STEPS, wait)
        .unwrap_or_else(|_| Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
    drop(heap_limit);
    if let Some(summary) = vm.task_summary() {
        host.console.write_notice(summary.as_bytes());
    }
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
