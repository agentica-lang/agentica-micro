//! Shared hosted adapter helpers for `std` targets (`native` and `wasi`).

pub mod asset;
pub mod cli;
pub mod heap;
#[cfg(target_os = "linux")]
mod linux_clock;
mod output;
pub mod phone;
#[cfg(feature = "profile")]
mod profile;
pub mod random;
pub mod sound;
pub mod store;
#[cfg(not(target_family = "wasm"))]
pub mod threads;

use std::io::{self, ErrorKind};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use micro_ports::{
    Clock, CoarseClock, Console, HostCall, HostCancel, HostRegistry, HostValue, Memory, Net,
    StdinRead, WriteError,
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

    /// Its output goes out in whole lines, as other VMs write to the same place,
    /// and what has no end of a line with `flush_stdout`. A line longer than 64 KiB
    /// goes out in parts, so it may mix with that of another VM.
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    pub fn by_lines(mut self) -> Self {
        self.console.lines();
        self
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
    host: HostedHost<R>,
    net: Option<&dyn Net>,
    wait: impl FnMut(&mut HostedHost<R>, Wait),
    settle: impl FnOnce() -> Option<String>,
) -> Result<i32, String> {
    with_screen(|screen| {
        random::with_functions(|random| {
            let functions: Vec<_> = screen.iter().chain(random.iter()).copied().collect();
            run_registered(
                options,
                bytes,
                host,
                net,
                HostRegistry::new(&functions),
                settle,
                |vm, host, max_heap| {
                    let _limit = heap::RunLimit::new(max_heap);
                    run_to_end(&mut HostedRun(vm), host, TURN_STEPS, wait)
                        .unwrap_or_else(|_| stuck())
                },
            )
        })
    })
}

/// One registry out of two. Both cancel hooks hear of each ticket, the first one
/// with no outcome. Only one hook can say how large a message may be: that of the
/// first, or else of the second.
pub fn with_merged<R>(
    first: HostRegistry<'_>,
    second: HostRegistry<'_>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    let functions = [first.functions(), second.functions()].concat();
    let (first_cancel, second_cancel) = (first.cancel_hook(), second.cancel_hook());
    let cancel = |cancel: HostCancel| {
        if let Some(hook) = first_cancel {
            hook(HostCancel {
                ticket: cancel.ticket,
                outcome: None,
            });
        }
        if let Some(hook) = second_cancel {
            hook(cancel);
        }
    };
    let merged = HostRegistry::new(&functions).on_cancel(&cancel);
    body(match first.message_hook().or(second.message_hook()) {
        Some(hook) => merged.max_message(hook),
        None => merged,
    })
}

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub fn run_threaded<R: StdinReader, P: Send + Sync + 'static>(
    links: &micro_link::Links<threads::Threads<P>>,
    options: Options,
    bytes: &[u8],
    host: HostedHost<R>,
    net: &dyn Net,
    wait: impl FnMut(&mut HostedHost<R>, Wait),
    settle: impl FnOnce() -> Option<String>,
) -> Result<i32, String> {
    with_screen(|screen| {
        random::with_functions(|random| {
            links.with_registry(|link| {
                let functions: Vec<_> = screen
                    .iter()
                    .chain(random.iter())
                    .chain(link.functions())
                    .copied()
                    .collect();
                run_registered(
                    options,
                    bytes,
                    host,
                    Some(net),
                    link.with_functions(&functions),
                    settle,
                    |vm, host, max_heap| {
                        let limit = heap::RunLimit::thread(max_heap);
                        if !vm.uses_host("Link.") {
                            return run_to_end(&mut HostedRun(vm), host, TURN_STEPS, wait)
                                .unwrap_or_else(|_| stuck());
                        }
                        host.console.lines();
                        let result = micro_link::drive(
                            links,
                            vm,
                            host,
                            || links.machine().stopped(),
                            |vm, host| HostedRun(vm).run(host, TURN_STEPS),
                            |_| {},
                            wait,
                        );
                        drop(limit);
                        links.finish(vm, &result);
                        links.machine().join_children();
                        result.unwrap_or_else(|halt| match halt {
                            micro_link::Halt::Stopped => Exit::Code(0),
                            micro_link::Halt::Stuck => stuck(),
                        })
                    },
                )
            })
        })
    })
}

fn stuck() -> Exit {
    Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0)))
}

fn with_screen<T>(run: impl FnOnce(&[micro_ports::HostFunction<'_>]) -> T) -> T {
    // The badge `Screen` module has no screen to play on here:
    // its calls fail, and a program that handles the error (the
    // hub does) runs on without the GIF.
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
    let screen_functions = micro_board::screen::functions(
        &no_screen, &no_screen, &no_op, &mode, &no_screen, &no_screen, &no_screen, &no_screen,
        &no_key,
    );
    run(&screen_functions)
}

fn run_registered<R: StdinReader>(
    options: Options,
    bytes: &[u8],
    mut host: HostedHost<R>,
    net: Option<&dyn Net>,
    registry: HostRegistry<'_>,
    settle: impl FnOnce() -> Option<String>,
    drive: impl FnOnce(&mut Vm<'_>, &mut HostedHost<R>, Option<std::num::NonZeroUsize>) -> Exit,
) -> Result<i32, String> {
    let mut vm = Vm::load_with_registry(bytes, registry).map_err(|e| {
        if cfg!(target_os = "wasi")
            && matches!(&e, micro_vm::LoadError::UnknownBuiltin { key, .. } if key.starts_with("Link."))
        {
            format!("Link requires VM threads, which WASI does not support ({e})")
        } else {
            format!("invalid bytecode: {e}")
        }
    })?;
    if let Some(net) = net {
        vm.set_net(net);
    }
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
    if let Some(limit) = options.max_steps {
        vm.set_max_steps(limit);
    }
    #[cfg(feature = "profile")]
    if let Err(d) = profile::start(&mut vm, &host) {
        return Err(format!("no memory for the profile: {}", d.code));
    }
    let exit = drive(&mut vm, &mut host, options.max_heap);
    if let Some(notice) = settle() {
        host.console.write_notice(notice.as_bytes());
    }
    if let Some(summary) = vm.task_summary() {
        host.console.write_notice(summary.as_bytes());
    }
    let code = report_exit(&vm, exit, host.console.finish(), options.json, io::stderr());
    #[cfg(feature = "profile")]
    profile::write(&vm, &host);
    Ok(code)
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
