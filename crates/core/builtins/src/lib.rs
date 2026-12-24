//! The library of the VM: the link table from a `(key, arity)` pair of the file
//! to an entry, and the entries. A pair that is not in the table is refused by
//! the caller (`RUNTIME-UNSUPPORTED-BUILTIN`). An entry never calls the
//! interpreter.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod bytes;
mod case_ignorable;
#[cfg(feature = "http")]
mod codec;
mod convert;
mod cost;
mod float;
mod format;
#[cfg(feature = "http")]
pub mod http;
mod input;
mod int;
mod json;
mod list;
mod map;
mod native;
mod outside;
mod range;
mod result;
mod sort;
mod stdio;
mod string;
mod tcp;
mod time;
mod uint64;

use micro_diag::Code;
use micro_ports::Host;
use micro_value::{TextCursor, Value};

pub use bytes::{Byt, from_utf8};
#[cfg(feature = "http")]
pub use codec::Codec;
pub use float::Float;
pub use format::Fmt;
#[cfg(feature = "http")]
pub use http::Http;
pub use input::{Input, Stdin};
pub use int::Int;
pub use json::Json;
pub use list::Lst;
pub use map::Coll;
pub use native::{Machine, Nat, Next};
pub use range::Rng;
pub use result::{ErrorKit, Res};
pub use string::Str;
pub use tcp::{Tcp, Tls};
pub use time::Time;
pub use uint64::UInt64;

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
    ValueEqual,
    Task(Task),
    Channel(Channel),
    /// `TCP.*`: the interpreter holds the sockets.
    Tcp(Tcp),
    /// `TLS.*`: client TLS over `TCP` sockets.
    Tls(Tls),
    /// `HttpWire.*`: HTTP/1.1 client wire builtins.
    #[cfg(feature = "http")]
    Http(Http),
    /// `Bytes.decode` and `String.encode`.
    #[cfg(feature = "http")]
    Codec(Codec),
    /// `System.args`: the program's arguments are the interpreter's state, so
    /// it answers this entry itself.
    Args,
    /// `Enum.name`, `Enum.parse` and `__fail_arg` read the program's tables
    /// and the stack, so the interpreter answers them itself.
    EnumName,
    EnumParse,
    FailArg,
    JsonParse,
    JsonEncode,
    Json(Json),
    JsonNode,
    Int(Int),
    Float(Float),
    Str(Str),
    Bytes(Byt),
    Format(Fmt),
    Input(Input),
    List(Lst),
    Coll(Coll),
    Range(Rng),
    Native(Nat),
    Result(Res),
    Time(Time),
    UInt64(UInt64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Spawn,
    Await,
    AwaitResult,
    Cancel,
    Current,
    Id,
    Alive,
    PendingCount,
    Sleep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    New0,
    New1,
    Send,
    Recv,
    Close1,
    Close2,
    Closed,
    Empty,
}

/// What an entry gets from the run besides its arguments.
pub struct Env<'a> {
    pub program_name: &'a str,
    /// The bytes of standard input that were read and not used.
    pub stdin: &'a mut Stdin,
    /// Where the last String index was found, for `at` and `slice`.
    pub cursor: &'a mut TextCursor,
}

/// What an entry returns.
#[derive(Debug)]
pub enum Outcome {
    Done(Value),
    ErrorResult(&'static str, Value),
    /// An error Result whose Error carries the given details (a Map).
    ErrorResultWithDetails(&'static str, Value, Value),
    /// An Optional of the program: `some` of the value, or `none`. The VM makes
    /// it, because it holds the variants of the file's `Optional`.
    Optional(Option<Value>),
    /// The program ends with this raw exit code (`System.exit`); the adapter
    /// maps 1 to 255 to itself and anything else to 0 at the very end.
    Exit(i64),
    /// A failure at the program span: a wrong argument kind that no checker
    /// made, or a console that cannot be written.
    Fail(Code),
    /// A failure at the span of the call plus this many: an argument error is
    /// reported at the argument.
    FailAt(Code, u32),
    FailAtWithMessage(Code, u32, &'static str),
    FailAtWithText(Code, u32, alloc::string::String),
    /// The host has no input yet: the VM parks the task and runs the same call
    /// again when it has some. The call changed nothing but the input buffer.
    Wait,
    /// The entry calls a function value for each item: the interpreter keeps
    /// the machine in a native frame and asks it for each call.
    Start(Machine),
}

/// A wrong argument kind, which no checker lets through: `RUNTIME-INTERNAL`
/// at span 0.
const WRONG: Outcome = Outcome::Fail(Code::RuntimeInternal);

/// A result that the heap cannot hold: `RUNTIME-HEAP-LIMIT` at the call.
const HEAP: Outcome = Outcome::FailAt(Code::RuntimeHeapLimit, 0);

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
        ("Value.equal" | "Optional.equal", 2) => Builtin::ValueEqual,
        ("System.args", 0) => Builtin::Args,
        ("Enum.name", 1) => Builtin::EnumName,
        ("Enum.parse", 3) => Builtin::EnumParse,
        ("__fail_arg", 3) => Builtin::FailArg,
        ("JSON.parse", 1) => Builtin::JsonParse,
        ("JSON.encode", 1) => Builtin::JsonEncode,
        ("JSON.node", 1) => Builtin::JsonNode,
        ("Task.spawn", 1 | 2) => Builtin::Task(Task::Spawn),
        ("Task.await", 1 | 2) => Builtin::Task(Task::Await),
        ("Task.await_result", 1 | 2) => Builtin::Task(Task::AwaitResult),
        ("Task.cancel", 1) => Builtin::Task(Task::Cancel),
        ("Task.current", 0) => Builtin::Task(Task::Current),
        ("Task.id", 1) => Builtin::Task(Task::Id),
        ("Task.alive?", 1) => Builtin::Task(Task::Alive),
        ("Task.pending_count", 0) => Builtin::Task(Task::PendingCount),
        ("Task.sleep", 1) => Builtin::Task(Task::Sleep),
        ("Channel.new", 0) => Builtin::Channel(Channel::New0),
        ("Channel.new", 1) => Builtin::Channel(Channel::New1),
        ("Channel.send", 3) => Builtin::Channel(Channel::Send),
        ("Channel.recv", 2) => Builtin::Channel(Channel::Recv),
        ("Channel.close", 1) => Builtin::Channel(Channel::Close1),
        ("Channel.close", 2) => Builtin::Channel(Channel::Close2),
        ("Channel.closed?", 1) => Builtin::Channel(Channel::Closed),
        ("Channel.empty?", 1) => Builtin::Channel(Channel::Empty),
        _ => {
            let base = int::link(key, arity)
                .map(Builtin::Int)
                .or_else(|| json::link(key, arity).map(Builtin::Json))
                .or_else(|| float::link(key, arity).map(Builtin::Float))
                .or_else(|| string::link(key, arity).map(Builtin::Str))
                .or_else(|| bytes::link(key, arity).map(Builtin::Bytes))
                .or_else(|| format::link(key, arity).map(Builtin::Format))
                .or_else(|| input::link(key, arity).map(Builtin::Input))
                .or_else(|| list::link(key, arity).map(Builtin::List))
                .or_else(|| map::link(key, arity).map(Builtin::Coll))
                .or_else(|| range::link(key, arity).map(Builtin::Range))
                .or_else(|| result::link(key, arity).map(Builtin::Result))
                .or_else(|| native::link(key, arity).map(Builtin::Native))
                .or_else(|| time::link(key, arity).map(Builtin::Time))
                .or_else(|| tcp::link(key, arity).map(Builtin::Tcp))
                .or_else(|| tcp::link_tls(key, arity).map(Builtin::Tls))
                .or_else(|| uint64::link(key, arity).map(Builtin::UInt64));
            #[cfg(feature = "http")]
            {
                return base
                    .or_else(|| http::link(key, arity).map(Builtin::Http))
                    .or_else(|| codec::link(key, arity).map(Builtin::Codec));
            }
            #[cfg(not(feature = "http"))]
            {
                return base;
            }
        }
    })
}

impl Builtin {
    /// Runs the entry on its arguments, `args.len()` being its arity.
    pub fn call<H: Host>(self, args: &[Value], host: &mut H, env: &mut Env<'_>) -> Outcome {
        self.call_metered(args, host, env, &mut 0)
    }

    /// The short way for the small entries that need only their arguments:
    /// `window` is the arguments, and its first register gets the result.
    /// Gives the turn units, or `None` with the window as it was: for the
    /// other entries, and when there is no value to give. Then `call_metered`
    /// runs the call and says why. None of them is `cost::sized`.
    pub fn call_in_place(self, window: &mut [Value]) -> Option<usize> {
        let mut units = 0;
        let outcome = match self {
            Builtin::Int(entry) => int::call(entry, window),
            Builtin::Float(entry) => float::call(entry, window),
            Builtin::UInt64(entry) => uint64::call(entry, window),
            Builtin::List(entry @ (Lst::Size | Lst::At | Lst::Append | Lst::Set)) => {
                list::call(entry, window)
            }
            Builtin::Coll(entry @ (Coll::Size | Coll::HasKey | Coll::Get | Coll::Put)) => {
                map::call(entry, window, &mut units)
            }
            _ => return None,
        };
        let Outcome::Done(value) = outcome else {
            return None;
        };
        window.first_mut()?.store(value);
        Some(units)
    }

    pub fn call_metered<H: Host>(
        self,
        args: &[Value],
        host: &mut H,
        env: &mut Env<'_>,
        units: &mut usize,
    ) -> Outcome {
        let outcome = self.dispatch(args, host, env, units);
        let work = cost::list_work(self, args);
        *units = units.saturating_add(work);
        if cost::sized(self) {
            for arg in args {
                *units = units.saturating_add(cost::units(arg));
            }
            *units = units.saturating_add(cost::outcome_units(&outcome));
        }
        if let (Builtin::JsonEncode, Outcome::Done(value)) = (self, &outcome) {
            *units = units.saturating_add(value.byte_units());
        }
        outcome
    }

    fn dispatch<H: Host>(
        self,
        args: &[Value],
        host: &mut H,
        env: &mut Env<'_>,
        units: &mut usize,
    ) -> Outcome {
        match self {
            Builtin::Int(entry) => int::call(entry, args),
            Builtin::Float(entry) => float::call(entry, args),
            Builtin::Str(entry) => string::call(entry, args, env.cursor),
            Builtin::Bytes(entry) => bytes::call(entry, args, units),
            Builtin::Format(entry) => format::call(entry, args),
            Builtin::Input(entry) => input::call(entry, host, env.stdin),
            Builtin::List(entry) => list::call(entry, args),
            Builtin::Coll(entry) => map::call(entry, args, units),
            Builtin::Range(entry) => range::call(entry, args),
            Builtin::Native(entry) => native::call(entry, args),
            Builtin::Time(entry) => time::call(entry, host, args),
            Builtin::UInt64(entry) => uint64::call(entry, args),
            #[cfg(feature = "http")]
            Builtin::Codec(entry) => codec::call(entry, args),
            Builtin::Result(_)
            | Builtin::Task(_)
            | Builtin::Channel(_)
            | Builtin::Tcp(_)
            | Builtin::Tls(_) => WRONG,
            #[cfg(feature = "http")]
            Builtin::Http(_) => WRONG,
            Builtin::JsonParse => json::parse(args),
            Builtin::JsonEncode => json::encode(args, units),
            Builtin::Json(entry) => json::call_metered(entry, args, units),
            Builtin::JsonNode => WRONG,
            Builtin::ValueEqual => match args {
                [a, b] => a
                    .deep_equal_metered(b, units)
                    .map_or(WRONG, |same| Outcome::Done(Value::bool(same))),
                _ => WRONG,
            },
            Builtin::Puts
            | Builtin::Print
            | Builtin::Warn
            | Builtin::Inspect
            | Builtin::Flush
            | Builtin::Args
            | Builtin::EnumName
            | Builtin::EnumParse
            | Builtin::FailArg
            | Builtin::ProgramName
            | Builtin::Exit => stdio::call(self, args, host, env, units),
        }
    }
}

pub fn outside_profile(key: &str, arity: u32) -> bool {
    outside::OUTSIDE.binary_search(&(key, arity)).is_ok()
}
