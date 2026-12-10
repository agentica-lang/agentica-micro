//! `agentica-micro run [--max-steps N] [--json] -- prog.agcb ARGS`.
//!
//! Phase 1: the file is loaded and checked, and the run is not there yet, so a
//! file that loads exits 0 with no output. A refusal exits 2, as `agentica run`
//! does. `--max-steps` is checked here and used by the run phase, and so are
//! the program arguments.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use micro_vm::Vm;

const USAGE: &str = "usage: agentica-micro run [--max-steps N] [--json] -- FILE.agcb [ARGS]";

/// Digits only; zero is refused and a value past `i64::MAX` is as large as it.
fn check_max_steps(value: &str) -> Result<(), &'static str> {
    const BAD: &str = "--max-steps needs a positive integer";
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    match value.parse::<u64>() {
        Ok(0) => Err(BAD),
        _ => Ok(()),
    }
}

/// The file to load; the options are checked and the rest is for the run phase.
fn parse(args: &[OsString]) -> Result<PathBuf, String> {
    let mut args = args.iter();
    if args.next().and_then(|a| a.to_str()) != Some("run") {
        return Err(USAGE.to_string());
    }
    let (mut json, mut max_steps) = (false, false);
    let mut file = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--") => {
                file = args.next();
                break;
            }
            // Accepted and unused until the run phase.
            Some("--json") if !json => json = true,
            Some("--max-steps") if !max_steps => {
                let value = args.next().and_then(|v| v.to_str());
                check_max_steps(value.ok_or("--max-steps needs a positive integer")?)?;
                max_steps = true;
            }
            Some(option @ ("--json" | "--max-steps")) => {
                return Err(format!("{option} is repeated"));
            }
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}"));
            }
            _ => {
                file = Some(arg);
                break;
            }
        }
    }
    file.map(PathBuf::from).ok_or_else(|| USAGE.to_string())
}

fn run(args: &[OsString]) -> Result<(), String> {
    let file = parse(args).map_err(|e| format!("agentica-micro run: {e}"))?;
    let bytes = fs::read(&file)
        .map_err(|e| format!("agentica-micro run: cannot read {}: {e}", file.display()))?;
    Vm::load(&bytes)
        .map(drop)
        .map_err(|e| format!("agentica-micro run: invalid bytecode: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
