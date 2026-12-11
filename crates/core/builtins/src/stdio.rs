use alloc::string::String;

use micro_ports::{Console, Host, READER_GONE, WriteError};
use micro_value::Value;

use crate::{Builtin, Env, Outcome, WRONG};

#[derive(Clone, Copy)]
enum Stream {
    Out,
    Err,
}

/// A failed write ends the run: quietly with 141 when the reader is gone,
/// `RUNTIME-INTERNAL` otherwise.
fn stopped(error: WriteError) -> Outcome {
    match error {
        WriteError::Gone => Outcome::Exit(READER_GONE),
        WriteError::Failed => WRONG,
    }
}

fn emit(host: &mut impl Console, stream: Stream, bytes: &[u8]) -> Result<(), Outcome> {
    if bytes.is_empty() {
        return Ok(());
    }
    match stream {
        Stream::Out => host.write_stdout(bytes),
        Stream::Err => host.write_stderr(bytes),
    }
    .map_err(stopped)
}

/// The text form of `value`, then a newline when asked. A String goes out as
/// it is, with no copy. A Void has no text.
fn write(
    host: &mut impl Console,
    stream: Stream,
    value: &Value,
    newline: bool,
) -> Result<(), Outcome> {
    if let Some(text) = value.as_str() {
        emit(host, stream, text.as_bytes())?;
        return if newline {
            emit(host, stream, b"\n")
        } else {
            Ok(())
        };
    }
    let mut line = String::new();
    value.write_text(&mut line).map_err(|_| WRONG)?;
    if newline {
        line.push('\n');
    }
    emit(host, stream, line.as_bytes())
}

pub(crate) fn call<H: Host>(
    entry: Builtin,
    args: &[Value],
    host: &mut H,
    env: &Env<'_>,
) -> Outcome {
    match entry {
        Builtin::Flush => Outcome::Done(Value::void()),
        Builtin::ProgramName => Outcome::Done(Value::string(env.program_name)),
        Builtin::Puts | Builtin::Print | Builtin::Warn | Builtin::Inspect | Builtin::Exit => {
            match args.first() {
                Some(arg) => unary(entry, arg, host),
                None => WRONG,
            }
        }
        Builtin::Args
        | Builtin::EnumName
        | Builtin::EnumParse
        | Builtin::FailArg
        | Builtin::Int(_)
        | Builtin::Float(_)
        | Builtin::Str(_)
        | Builtin::Format(_)
        | Builtin::Input(_)
        | Builtin::List(_)
        | Builtin::Coll(_)
        | Builtin::Range(_)
        | Builtin::Native(_)
        | Builtin::Result(_)
        | Builtin::ValueEqual => WRONG,
    }
}

fn unary(entry: Builtin, arg: &Value, host: &mut impl Console) -> Outcome {
    let printed = |result: Result<(), Outcome>| match result {
        Ok(()) => Outcome::Done(Value::void()),
        Err(outcome) => outcome,
    };
    match entry {
        Builtin::Puts => printed(write(host, Stream::Out, arg, true)),
        Builtin::Print => printed(write(host, Stream::Out, arg, false)),
        Builtin::Warn => printed(write(host, Stream::Err, arg, true)),
        Builtin::Inspect => {
            let mut line = String::new();
            if arg.write_debug(&mut line).is_err() {
                return WRONG;
            }
            line.push('\n');
            match emit(host, Stream::Out, line.as_bytes()) {
                Ok(()) => Outcome::Done(arg.clone()),
                Err(outcome) => outcome,
            }
        }
        Builtin::Exit => match arg.as_int() {
            Some(n) => Outcome::Exit(n),
            None => WRONG,
        },
        Builtin::Flush
        | Builtin::ProgramName
        | Builtin::Args
        | Builtin::EnumName
        | Builtin::EnumParse
        | Builtin::FailArg
        | Builtin::ValueEqual
        | Builtin::Int(_)
        | Builtin::Float(_)
        | Builtin::Str(_)
        | Builtin::Format(_)
        | Builtin::Input(_)
        | Builtin::List(_)
        | Builtin::Range(_)
        | Builtin::Coll(_)
        | Builtin::Native(_)
        | Builtin::Result(_) => WRONG,
    }
}
