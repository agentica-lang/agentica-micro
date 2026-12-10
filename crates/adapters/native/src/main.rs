//! `agentica-micro run [--max-steps N] [--json] -- prog.agcb ARGS`.
//!
//! Phase 1: the file is loaded and checked, and the run is not there yet, so a
//! file that loads exits 0 with no output. A refusal exits 2, as `agentica run`
//! does. `--max-steps` is checked here and used by the run phase, and so are
//! the program arguments.

use std::fs;
use std::process::ExitCode;

use micro_vm::Vm;

const USAGE: &str = "usage: agentica-micro run [--max-steps N] [--json] -- FILE.agcb [ARGS]";

struct Options {
    json: bool,
    file: String,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut args = args.iter();
    if args.next().map(String::as_str) != Some("run") {
        return Err(USAGE.to_string());
    }
    let (mut json, mut max_steps) = (false, false);
    let mut file = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                file = args.next();
                break;
            }
            "--json" if !json => json = true,
            "--max-steps" if !max_steps => {
                let value = args.next().ok_or("--max-steps needs a value")?;
                value
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("--max-steps needs a positive integer")?;
                max_steps = true;
            }
            "--json" | "--max-steps" => return Err(format!("{arg} is repeated")),
            other if other.starts_with('-') => return Err(format!("unknown option {other}")),
            _ => {
                file = Some(arg);
                break;
            }
        }
    }
    let file = file.ok_or(USAGE)?.clone();
    Ok(Options { json, file })
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn run(args: &[String]) -> Result<(), String> {
    let options = parse(args).map_err(|e| format!("agentica-micro run: {e}"))?;
    let bytes = fs::read(&options.file)
        .map_err(|e| format!("agentica-micro run: cannot read {}: {e}", options.file))?;
    Vm::load(&bytes).map(drop).map_err(|e| {
        if options.json {
            format!(
                "{{\"code\":{},\"message\":{}}}",
                quote(e.code().as_str()),
                quote(&e.to_string())
            )
        } else {
            format!("agentica-micro run: invalid bytecode: {}: {e}", e.code())
        }
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
