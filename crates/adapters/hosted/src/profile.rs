//! When a run is profiled and where the report goes (feature `profile`), from
//! the environment variables of the C VM.

use std::env;
use std::fs::OpenOptions;
use std::io::{self, Write};

use micro_ports::Clock;
use micro_vm::{Diagnostic, Vm};

pub fn start(vm: &mut Vm<'_>, clock: &impl Clock) -> Result<(), Diagnostic> {
    let wanted =
        env::var("AGENTICA_VM_TRACE").is_ok_and(|v| v.split(',').any(|word| word == "profile"));
    if !wanted {
        return Ok(());
    }
    vm.start_profile(clock)
}

/// To stderr, or after what the file of `AGENTICA_VM_TRACE_FILE` holds.
pub fn write(vm: &Vm<'_>, clock: &impl Clock) {
    let mut text = String::new();
    let _ = vm.write_profile(clock, &mut text);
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
