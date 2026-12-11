use alloc::string::String;
use core::fmt::{self, Write};

use micro_ports::{Console, Host, READER_GONE, WriteError};
use micro_value::{DebugError, Value};

use crate::{Builtin, Env, HEAP, Outcome, WRONG};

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

struct Sink {
    text: String,
    full: bool,
}

impl Write for Sink {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.text.try_reserve(s.len()).is_err() {
            self.full = true;
            return Err(fmt::Error);
        }
        self.text.push_str(s);
        Ok(())
    }
}

fn format_value(value: &Value, debug: bool, newline: bool) -> Result<String, Outcome> {
    let mut sink = Sink {
        text: String::new(),
        full: false,
    };
    let written = if debug {
        value.try_debug(&mut sink)
    } else {
        value.try_text(&mut sink)
    };
    written.map_err(|err| match err {
        DebugError::Heap => HEAP,
        DebugError::Sink if sink.full => HEAP,
        DebugError::Sink => WRONG,
    })?;
    if newline && sink.write_str("\n").is_err() {
        return Err(HEAP);
    }
    Ok(sink.text)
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
    let line = format_value(value, false, newline)?;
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
        Builtin::ProgramName => Value::try_string(env.program_name).map_or(HEAP, Outcome::Done),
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
        | Builtin::JsonParse
        | Builtin::JsonEncode
        | Builtin::Json(_)
        | Builtin::JsonNode
        | Builtin::ValueEqual
        | Builtin::Task(_) => WRONG,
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
            let line = match format_value(arg, true, true) {
                Ok(line) => line,
                Err(outcome) => return outcome,
            };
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
        | Builtin::JsonParse
        | Builtin::JsonEncode
        | Builtin::Json(_)
        | Builtin::JsonNode
        | Builtin::Result(_)
        | Builtin::Task(_) => WRONG,
    }
}
