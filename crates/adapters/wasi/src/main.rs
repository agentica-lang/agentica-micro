//! `agentica-micro-wasi run [--max-steps N] [--max-heap SIZE] [--json] -- prog.agcb ARGS`.
//!
//! WASI preview 1 adapter (`wasm32-wasip1`): loads and runs `.agcb` bytecode
//! with the same CLI forms and exit codes as the native adapter.

mod heap;
mod poll;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufWriter, ErrorKind, IsTerminal, Read, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use micro_ports::{Clock, Console, Memory, READER_GONE, StdinRead, WriteError};
use micro_vm::{Code, Diagnostic, Exit, Span, TURN_STEPS, Vm, run_to_end};

const USAGE: &str =
    "usage: agentica-micro run [--max-steps N] [--max-heap SIZE] [--json] -- FILE.agcb [ARGS]";

const BAD_HEAP: &str =
    "--max-heap needs a size in bytes, such as 268435456 or 256M (K, M or G), up to 1024G";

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

#[derive(Debug, PartialEq, Eq)]
enum ParseError {
    Native(String),
    Heap(String),
}

impl From<&str> for ParseError {
    fn from(message: &str) -> Self {
        Self::Native(message.to_string())
    }
}

#[derive(Debug, PartialEq, Eq)]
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

fn decode(arg: &OsStr) -> String {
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

struct WasiHost {
    start: Instant,
    stdout: BufWriter<io::Stdout>,
    tty: bool,
}

impl Clock for WasiHost {
    fn now_ns(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn wall_ms(&self) -> Option<i64> {
        let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        i64::try_from(elapsed.as_millis()).ok()
    }
}

impl Memory for WasiHost {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl Console for WasiHost {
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
        heap::host_io(|| {
            poll::read_stdin_with(poll::poll_stdin_now, |b| io::stdin().lock().read(b), buf)
        })
    }
}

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
    let mut host = WasiHost {
        start: Instant::now(),
        stdout: BufWriter::new(io::stdout()),
        tty: io::stdout().is_terminal(),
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
        poll::wait_until(poll::plan_wait(host.now_ns(), wait));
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

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parse_accepts_valid_cli_forms() {
        assert_eq!(
            parse(&os_args(&["run", "--", "prog.agcb"])),
            Ok(Options {
                file: PathBuf::from("prog.agcb"),
                args: vec![],
                json: false,
                max_steps: None,
                max_heap: None,
            })
        );
        assert_eq!(
            parse(&os_args(&[
                "run",
                "--max-steps",
                "100",
                "--max-heap",
                "256M",
                "--json",
                "--",
                "prog.agcb",
                "a",
                "--json"
            ])),
            Ok(Options {
                file: PathBuf::from("prog.agcb"),
                args: vec!["a".into(), "--json".into()],
                json: true,
                max_steps: Some(100),
                max_heap: NonZeroUsize::new(256 << 20),
            })
        );
        assert_eq!(
            parse(&os_args(&["run", "prog.agcb", "arg1"])),
            Ok(Options {
                file: PathBuf::from("prog.agcb"),
                args: vec!["arg1".into()],
                json: false,
                max_steps: None,
                max_heap: None,
            })
        );
    }

    #[test]
    fn parse_rejects_invalid_cli_forms() {
        assert!(matches!(parse(&os_args(&[])), Err(ParseError::Native(_))));
        assert!(matches!(
            parse(&os_args(&["run"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["check", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--fast", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--json", "--json", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--max-steps", "0", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--max-heap", "0", "--", "a.agcb"])),
            Err(ParseError::Heap(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--max-heap=1M", "--", "a.agcb"])),
            Err(ParseError::Heap(_))
        ));
        assert!(matches!(
            parse(&os_args(&[
                "run",
                "--max-heap",
                "1M",
                "--max-heap",
                "2M",
                "--",
                "a.agcb"
            ])),
            Err(ParseError::Heap(_))
        ));
    }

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
