//! The library of the VM: the link table from a `(key, arity)` pair of the file
//! to an entry, and the entries. A pair that is not in the table is refused by
//! the caller (`RUNTIME-UNSUPPORTED-BUILTIN`). An entry never calls the
//! interpreter.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod stdio;

use micro_diag::Code;
use micro_ports::Host;
use micro_value::Value;

/// An entry of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Puts,
    Print,
    Warn,
    Inspect,
    Flush,
    ProgramName,
    Exit,
}

/// What an entry gets from the run besides its arguments.
pub struct Env<'a> {
    pub program_name: &'a str,
}

/// What an entry returns.
#[derive(Debug)]
pub enum Outcome {
    Done(Value),
    /// The program ends with this raw exit code (`System.exit`); the adapter
    /// maps 1 to 255 to itself and anything else to 0 at the very end.
    Exit(i64),
    /// A failure at the program span: a wrong argument kind that no checker
    /// made, or a console that cannot be written.
    Fail(Code),
}

/// The entry for a pair of the file, if this VM has it.
pub fn link(key: &str, arity: u32) -> Option<Builtin> {
    Some(match (key, arity) {
        ("puts", 1) => Builtin::Puts,
        ("IO.print", 1) => Builtin::Print,
        ("IO.warn", 1) => Builtin::Warn,
        ("IO.inspect", 1) => Builtin::Inspect,
        ("IO.flush", 0) => Builtin::Flush,
        ("System.program_name", 0) => Builtin::ProgramName,
        ("System.exit", 1) => Builtin::Exit,
        _ => return None,
    })
}

impl Builtin {
    /// Runs the entry on its arguments, `args.len()` being its arity.
    pub fn call<H: Host>(self, args: &[Value], host: &mut H, env: &Env<'_>) -> Outcome {
        stdio::call(self, args, host, env)
    }
}
