use alloc::string::String;

use micro_diag::Code;
use micro_ports::{Console, Host};
use micro_value::Value;

use crate::{Builtin, Env, Outcome};

const WRONG: Outcome = Outcome::Fail(Code::RuntimeInternal);

enum Stream {
    Out,
    Err,
}

/// The text of `value` (a String as it is, else the debug form), then a
/// newline when asked, in one write. A Void has no text.
fn write(host: &mut impl Console, stream: Stream, text: &Value, newline: bool) -> Option<()> {
    let mut line = String::new();
    text.write_text(&mut line).ok()?;
    if newline {
        line.push('\n');
    }
    match stream {
        Stream::Out => host.write_stdout(line.as_bytes()),
        Stream::Err => host.write_stderr(line.as_bytes()),
    }
    .ok()
}

/// `System.exit(n)` exits with `n` for 1 to 255, else 0 (2.5).
fn exit_code(n: i64) -> i32 {
    if (1..=255).contains(&n) {
        i32::try_from(n).unwrap_or_default()
    } else {
        0
    }
}

pub(crate) fn call<H: Host>(
    entry: Builtin,
    args: &[Value],
    host: &mut H,
    env: &Env<'_>,
) -> Outcome {
    let text_out = |host: &mut H, stream, newline| match args.first() {
        Some(v) => match write(host, stream, v, newline) {
            Some(()) => Outcome::Done(Value::void()),
            None => WRONG,
        },
        None => WRONG,
    };
    match entry {
        Builtin::Puts => text_out(host, Stream::Out, true),
        Builtin::Print => text_out(host, Stream::Out, false),
        Builtin::Warn => text_out(host, Stream::Err, true),
        Builtin::Inspect => {
            let Some(v) = args.first() else { return WRONG };
            let mut line = String::new();
            if v.write_debug(&mut line).is_err() {
                return WRONG;
            }
            line.push('\n');
            match host.write_stdout(line.as_bytes()) {
                Ok(()) => Outcome::Done(v.clone()),
                Err(_) => WRONG,
            }
        }
        Builtin::Flush => Outcome::Done(Value::void()),
        Builtin::ProgramName => Outcome::Done(Value::string(env.program_name)),
        Builtin::Exit => match args.first().and_then(Value::as_int) {
            Some(n) => Outcome::Exit(exit_code(n)),
            None => WRONG,
        },
    }
}
