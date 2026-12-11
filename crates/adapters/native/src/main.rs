//! `agentica-micro run [--max-steps N] [--max-heap SIZE] [--json] -- prog.agcb ARGS`.
//!
//! The file is loaded and run. The exit codes are those of `vm/launch.c`: 0
//! for a normal end, 1 for a failure (stdout flushed, then the diagnostic on
//! stderr), 1 to 255 for `System.exit`, 141 for a reader that left, and 2 as
//! `agentica run` does for a file that is refused or a bad command line.
//! `--max-steps` limits the run; the program arguments are for `System.args`.

mod heap;

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, ErrorKind, IsTerminal, Read, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use micro_ports::{Clock, Console, Memory, READER_GONE, StdinRead, WriteError};
use micro_vm::{Code, Diagnostic, Exit, Span, TURN_STEPS, Vm, run_to_end};

const USAGE: &str =
    "usage: agentica-micro run [--max-steps N] [--max-heap SIZE] [--json] -- FILE.agcb [ARGS]";

/// Digits only; zero is refused and a value past `i64::MAX` is as large as it.
fn parse_max_steps(value: &str) -> Result<u64, &'static str> {
    const BAD: &str = "--max-steps needs a positive integer";
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    match value.parse::<u64>() {
        Ok(0) => Err(BAD),
        Ok(n) => Ok(n.min(i64::MAX.unsigned_abs())),
        Err(_) => Ok(i64::MAX.unsigned_abs()),
    }
}

const BAD_HEAP: &str =
    "--max-heap needs a size in bytes, such as 268435456 or 256M (K, M or G), up to 1024G";

fn parse_max_heap(value: &str) -> Option<NonZeroUsize> {
    let (digits, scale) = match value.as_bytes().last()? {
        b'k' | b'K' => (&value[..value.len() - 1], 1 << 10),
        b'm' | b'M' => (&value[..value.len() - 1], 1 << 20),
        b'g' | b'G' => (&value[..value.len() - 1], 1 << 30),
        _ => (value, 1),
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let bytes = digits.parse::<u64>().ok()?.checked_mul(scale)?;
    if !(1..=1 << 40).contains(&bytes) {
        return None;
    }
    NonZeroUsize::new(usize::try_from(bytes).ok()?)
}

enum ParseError {
    Native(String),
    Heap(String),
}

impl From<&str> for ParseError {
    fn from(message: &str) -> Self {
        Self::Native(message.to_string())
    }
}

struct Options {
    file: PathBuf,
    args: Vec<String>,
    json: bool,
    max_steps: Option<u64>,
    max_heap: Option<NonZeroUsize>,
}

fn parse(args: &[OsString]) -> Result<Options, ParseError> {
    let mut args = args.iter();
    if args.next().and_then(|a| a.to_str()) != Some("run") {
        return Err(USAGE.into());
    }
    let (mut json, mut max_steps, mut max_heap) = (false, None, None);
    let mut file = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--") => {
                file = args.next();
                break;
            }
            Some("--json") if !json => json = true,
            Some("--max-steps") if max_steps.is_none() => {
                let value = args.next().and_then(|v| v.to_str());
                max_steps = Some(parse_max_steps(
                    value.ok_or("--max-steps needs a positive integer")?,
                )?);
            }
            Some("--max-heap") => {
                if max_heap.is_some() {
                    return Err(ParseError::Heap(
                        "the --max-heap option can only be specified once".into(),
                    ));
                }
                let bytes = args
                    .next()
                    .and_then(|v| v.to_str())
                    .and_then(parse_max_heap)
                    .ok_or_else(|| ParseError::Heap(BAD_HEAP.into()))?;
                max_heap = Some(bytes);
            }
            Some(option @ ("--json" | "--max-steps")) => {
                return Err(ParseError::Native(format!("{option} is repeated")));
            }
            Some(option) if option.starts_with("--max-heap=") => {
                return Err(ParseError::Heap(format!("unknown option {option}")));
            }
            Some(option) if option.starts_with('-') => {
                return Err(ParseError::Native(format!("unknown option {option}")));
            }
            _ => {
                file = Some(arg);
                break;
            }
        }
    }
    let file = file.map(PathBuf::from).ok_or(USAGE)?;
    let args = args.map(|a| decode(a)).collect();
    Ok(Options {
        file,
        args,
        json,
        max_steps,
        max_heap,
    })
}

/// An argument as a String. Bytes that are not UTF-8 become `?`, one for each
/// bad sequence, as `agc_launch_args` of the C VM does.
#[cfg(unix)]
fn decode(arg: &std::ffi::OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;

    let mut text = String::new();
    for chunk in arg.as_bytes().utf8_chunks() {
        text.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            text.push('?');
        }
    }
    text
}

/// Only Unix is tested: elsewhere a valid argument is kept as it is, and bad
/// text becomes `?` (a real U+FFFD in it is lost too).
#[cfg(not(unix))]
fn decode(arg: &std::ffi::OsStr) -> String {
    arg.to_str().map_or_else(
        || arg.to_string_lossy().replace('\u{fffd}', "?"),
        str::to_string,
    )
}

fn classify(error: &io::Error) -> WriteError {
    if error.kind() == ErrorKind::BrokenPipe {
        WriteError::Gone
    } else {
        WriteError::Failed
    }
}

/// Standard output is buffered as the C VM's is, so a reader that leaves is
/// found when the buffer fills or at the end, not at the first line; a
/// terminal gets every write at once. A closed descriptor 1 (`prog >&-`) is
/// not seen: Rust reopens it on `/dev/null` before `main`.
struct Native {
    start: Instant,
    stdout: BufWriter<io::Stdout>,
    tty: bool,
    input: Option<Input>,
}

/// Standard input, read by a thread that reads one chunk each time the VM
/// asks, so the VM never blocks on it and nothing is taken from a pipe that
/// the program does not ask for. An end of input is a chunk like any other:
/// asked again, the thread reads again, as the C VM does on a terminal.
struct Input {
    want: Option<Sender<()>>,
    chunks: Receiver<Chunk>,
    asked: bool,
    ready: Option<Chunk>,
    held: Vec<u8>,
    used: usize,
}

enum Chunk {
    Data(Vec<u8>),
    Eof,
    Failed,
}

fn read_chunks(want: &Receiver<()>, send: &Sender<Chunk>) {
    let mut stdin = io::stdin().lock();
    let mut chunk = [0; 64 * 1024];
    while want.recv().is_ok() {
        let reply = loop {
            match stdin.read(&mut chunk) {
                Ok(0) => break Chunk::Eof,
                Ok(n) => break Chunk::Data(chunk[..n].to_vec()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break Chunk::Failed,
            }
        };
        if send.send(reply).is_err() {
            break;
        }
    }
}

impl Input {
    fn start() -> Self {
        let (want, wanted) = mpsc::channel();
        let (send, chunks) = mpsc::channel();
        let spawned = thread::Builder::new().spawn(move || read_chunks(&wanted, &send));
        Self {
            want: spawned.is_ok().then_some(want),
            chunks,
            asked: false,
            ready: spawned.is_err().then_some(Chunk::Failed),
            held: Vec::new(),
            used: 0,
        }
    }

    fn has_held(&self) -> bool {
        self.used < self.held.len()
    }

    fn ask(&mut self) {
        if !self.asked && self.ready.is_none() {
            self.asked = self.want.as_ref().is_some_and(|w| w.send(()).is_ok());
        }
    }

    fn read(&mut self, buf: &mut [u8]) -> StdinRead {
        if !self.has_held() {
            self.ask();
            let chunk = match self.ready.take() {
                Some(chunk) => chunk,
                None => match self.chunks.try_recv() {
                    Ok(chunk) => chunk,
                    Err(TryRecvError::Empty) => return StdinRead::Pending,
                    Err(TryRecvError::Disconnected) => Chunk::Failed,
                },
            };
            self.asked = false;
            match chunk {
                Chunk::Data(data) => {
                    self.held = data;
                    self.used = 0;
                }
                Chunk::Eof => return StdinRead::Eof,
                Chunk::Failed => return StdinRead::Failed,
            }
        }
        let rest = self.held.get(self.used..).unwrap_or_default();
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        self.used += n;
        if !self.has_held() {
            self.held = Vec::new();
            self.used = 0;
        }
        NonZeroUsize::new(n).map_or(StdinRead::Pending, StdinRead::Bytes)
    }

    /// Blocks until the answer to the last ask has come, or `limit` is up.
    fn wait(&mut self, limit: Option<Duration>) {
        if self.has_held() || self.ready.is_some() {
            return;
        }
        self.ask();
        self.ready = match limit {
            None => self.chunks.recv().ok(),
            Some(limit) => self.chunks.recv_timeout(limit).ok(),
        };
    }
}

impl Clock for Native {
    fn now_ns(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn wall_ms(&self) -> Option<i64> {
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        i64::try_from(elapsed.as_millis()).ok()
    }
}

impl Memory for Native {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl Console for Native {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        heap::host_io(|| {
            self.stdout.write_all(bytes).map_err(|e| classify(&e))?;
            if self.tty {
                self.stdout.flush().map_err(|e| classify(&e))?;
            }
            Ok(())
        })
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        heap::host_io(|| io::stderr().write_all(bytes).map_err(|e| classify(&e)))
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        heap::host_io(|| self.input.get_or_insert_with(Input::start).read(buf))
    }
}

/// The exit status once the run is over, and the diagnostic to print. As in
/// `vm/launch.c`: a reader that left turns a plain end or an
/// exit of 0 into 141 (the raw code decides, so `System.exit(256)` stays 0);
/// another write failure at the end is `RUNTIME-INTERNAL`.
fn settle(exit: Exit, flushed: io::Result<()>) -> (i32, Option<Diagnostic>) {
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

fn run(options: Options, bytes: &[u8]) -> Result<i32, String> {
    let mut vm = Vm::load(bytes).map_err(|e| format!("invalid bytecode: {e}"))?;
    let mut host = Native {
        start: Instant::now(),
        stdout: BufWriter::new(io::stdout()),
        tty: io::stdout().is_terminal(),
        input: None,
    };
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
    let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
        let limit = wait
            .until_ns
            .map(|until| Duration::from_nanos(until.saturating_sub(host.now_ns())));
        match (&mut host.input, wait.stdin) {
            (Some(input), true) => heap::host_io(|| input.wait(limit)),
            _ => {
                if let Some(limit) = limit {
                    thread::sleep(limit);
                }
            }
        }
    })
    .unwrap_or_else(|_| Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
    drop(heap_limit);
    Ok(report_exit(
        &vm,
        exit,
        host.stdout.flush(),
        options.json,
        io::stderr(),
    ))
}

fn report_exit(
    vm: &Vm<'_>,
    exit: Exit,
    flushed: io::Result<()>,
    json: bool,
    mut stderr: impl Write,
) -> i32 {
    let (code, diagnostic) = settle(exit, flushed);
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

fn main() -> ExitCode {
    let options = {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        parse(&args)
    };
    let result = options
        .map_err(|error| match error {
            ParseError::Native(message) => format!("agentica-micro run: {message}"),
            ParseError::Heap(message) => format!("agentica run: {message}"),
        })
        .and_then(|options| {
            let bytes = fs::read(&options.file).map_err(|e| {
                format!(
                    "agentica-micro run: cannot read {}: {e}",
                    options.file.display()
                )
            })?;
            run(options, &bytes).map_err(|e| format!("agentica-micro run: {e}"))
        });
    match result {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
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
