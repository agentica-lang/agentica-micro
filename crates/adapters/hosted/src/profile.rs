//! When a run is profiled and where the report goes (feature `profile`), from
//! the environment variables of the C VM.

use std::env;
use std::fs::OpenOptions;
use std::io::{self, Write};

use micro_ports::Clock;
use micro_vm::{Diagnostic, Vm};

const SAMPLE_STEPS: u64 = 1000;
const SAMPLE_MOST: u64 = 1_000_000_000;

fn is_folded() -> bool {
    env::var("AGENTICA_PROFILE_FORMAT").is_ok_and(|v| v == "folded")
}

fn warn_of_unknown_format() {
    let format = env::var("AGENTICA_PROFILE_FORMAT").unwrap_or_default();
    if !matches!(format.as_str(), "" | "report" | "folded") {
        eprintln!("agentica-micro: unknown profile format {format}: writing the report");
    }
}

fn sample_steps() -> u64 {
    let text = env::var("AGENTICA_PROFILE_SAMPLE").unwrap_or_default();
    if text.is_empty() {
        return SAMPLE_STEPS;
    }
    text.parse()
        .ok()
        .filter(|n| (1..=SAMPLE_MOST).contains(n))
        .unwrap_or_else(|| {
            eprintln!(
                "agentica-micro: AGENTICA_PROFILE_SAMPLE needs 1 to {SAMPLE_MOST} steps, not {text}"
            );
            SAMPLE_STEPS
        })
}

pub fn start(vm: &mut Vm<'_>, clock: &impl Clock) -> Result<(), Diagnostic> {
    let wanted =
        env::var("AGENTICA_VM_TRACE").is_ok_and(|v| v.split(',').any(|word| word == "profile"));
    if !wanted {
        return Ok(());
    }
    warn_of_unknown_format();
    vm.start_profile(clock, if is_folded() { sample_steps() } else { 0 })
}

/// To stderr, or after what the file of `AGENTICA_VM_TRACE_FILE` holds.
pub fn write(vm: &Vm<'_>, clock: &impl Clock) {
    let mut text = String::new();
    let _ = if is_folded() {
        vm.write_folded(&mut text)
    } else {
        vm.write_profile(clock, &mut text)
    };
    if text.is_empty() {
        return;
    }
    let written = match env::var_os("AGENTICA_VM_TRACE_FILE").filter(|path| !path.is_empty()) {
        None => io::stderr().write_all(text.as_bytes()),
        Some(path) => OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(text.as_bytes())),
    };
    if let Err(e) = written {
        eprintln!("agentica-micro: cannot write the profile: {e}");
    }
}
