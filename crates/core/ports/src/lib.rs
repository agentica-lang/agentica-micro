//! What the host gives the VM. Ports only: no logic, no I/O.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
use alloc::{borrow::Cow, string::String, vec::Vec};
use core::num::NonZeroUsize;

/// A coarse monotonic sample with the same origin as [`Clock::now_ns`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoarseClock {
    /// Elapsed milliseconds at the last tick.
    pub now_ms: u64,
    /// Clock resolution rounded up to whole milliseconds.
    pub tick_ms: u64,
}

/// A monotonic clock, in nanoseconds from an origin the host picks, and an
/// optional UTC wall clock in milliseconds since the Unix epoch.
pub trait Clock {
    fn now_ns(&self) -> u64;

    /// Sample the coarse clock for long channel waits. `None` selects the
    /// exact clock, as on WASI, QEMU and non-Linux hosts.
    fn coarse(&self) -> Option<CoarseClock> {
        None
    }

    /// Wall clock in UTC milliseconds since the Unix epoch, or `None` when
    /// unavailable.
    fn wall_ms(&self) -> Option<i64> {
        None
    }
}

/// The exit code of a run whose reader is gone (`AGC_EXIT_READER_GONE`).
pub const READER_GONE: i64 = 141;

/// Why a write failed. A full buffer is not an error: the adapter waits for
/// room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// The reader is gone (a closed pipe, `EPIPE`): the run ends quietly with
    /// exit code 141, as the C VM does.
    Gone,
    /// Any other failure (no console, a full disk): `RUNTIME-INTERNAL`.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdinRead {
    /// At least one byte was copied into the buffer.
    Bytes(NonZeroUsize),
    /// No data now; more may come. The VM waits instead of blocking.
    Pending,
    Eof,
    /// The read failed: `RUNTIME-INTERNAL`.
    Failed,
}

pub trait Console {
    /// A zero-length slice is never sent.
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    fn flush_stdout(&mut self) -> Result<(), WriteError> {
        Ok(())
    }
    fn write_notice(&mut self, bytes: &[u8]) {
        let _ = self.write_stderr(bytes);
    }
    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    fn write_stderr_line(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        if !bytes.is_empty() {
            self.write_stderr(bytes)?;
        }
        self.write_stderr(b"\n")
    }

    /// Never blocks. `buf` is not empty.
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead;
}

/// Bytes left in the host's heap, or `usize::MAX` when unknown or unlimited.
pub trait Memory {
    fn available(&self) -> usize;
}

pub trait Host: Clock + Console + Memory {}

impl<T: Clock + Console + Memory> Host for T {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostType {
    List(&'static HostType),
    Map(&'static HostType, &'static HostType),
    Optional(&'static HostType),
    Result(&'static HostType),
    Struct(&'static str, &'static [HostType]),
    Enum(&'static str, &'static [(&'static str, &'static [HostType])]),
    /// An opaque host resource type. The name is the adapter's; qualify
    /// it ("Board.Counter") when two modules declare the same short name.
    /// A return type holds it bare or under Optional and Result only.
    Resource(&'static str),
    /// A value of the type that the program's own declaration names, in the
    /// flat form of [`HostValue::Message`]. Not inside another type (it fails
    /// at load), but a Result that is returned can hold it.
    Message,
    Int,
    Int8,
    Int16,
    Int32,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    Float,
    Float32,
    Bool,
    String,
    Bytes,
    Void,
}

#[derive(Debug, PartialEq)]
pub enum HostValue {
    Compound(HostTree),
    Int(i64),
    Int8(i8),
    Int16(i16),
    Int32(i32),
    UInt8(u8),
    UInt16(u16),
    UInt32(u32),
    UInt64(u64),
    Float(f64),
    Float32(f32),
    Bool(bool),
    String(String),
    Bytes(Vec<u8>),
    Void,
    /// A host resource. The callback mints the id; the VM echoes it back
    /// on later calls and in release notices. Returning a live id again
    /// shares its handle: one release comes after the last copy drops.
    /// Reuse an id only after its release is drained.
    Resource(u64),
    /// A copy of a value with no pointer into its VM, for another VM that
    /// runs the same program. The host moves the bytes and never reads them.
    Message(Vec<u8>),
    /// In the place of a message over `HostRegistry::max_message`. Only the
    /// VM makes it, for a callback to refuse.
    MessageTooBig,
}

/// How one host call ends. `Pending` parks the calling task until the
/// adapter completes the ticket with `Vm::complete_host`; the registry's
/// `on_cancel` hook hears if it is abandoned. Never reuse a ticket id
/// (take it from a counter): a completed call can still be cancelled,
/// with the outcome its task never read (`HostCancel`).
#[derive(Debug, PartialEq)]
pub enum HostCall {
    Done(HostValue),
    Pending(u64),
}

/// One resource whose last program copy is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostRelease {
    /// The declared resource type name.
    pub name: &'static str,
    /// The host id from `HostValue::Resource`.
    pub id: u64,
}

/// A host call the VM abandoned: its task was cancelled or the run ended.
/// Several cancels (one `Task.cancel` of a task tree, or the end of the
/// run) may come in any order: put data back by ticket or stream order.
/// `outcome` is what `Vm::complete_host` gave the ticket when the task
/// never read it, so the host gets back data such as bytes it took from a
/// device. A resource id in it is only a report: the VM still owns the
/// id, the program may still use it, and its one `HostRelease` may come
/// before or after this cancel. Never free, reuse or keep it because of
/// the cancel.
#[derive(Debug, PartialEq)]
pub struct HostCancel {
    pub ticket: u64,
    pub outcome: Option<Result<HostValue, &'static str>>,
}

#[derive(Clone, Copy)]
pub enum HostReturn {
    Value(HostType),
    Result(HostType),
}

#[derive(Clone, Copy)]
pub struct HostFunction<'a> {
    pub key: &'a str,
    pub params: &'a [HostType],
    pub returns: HostReturn,
    pub call: &'a dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>,
}

type MessageLimit<'a> = &'a dyn Fn(&[HostValue]) -> usize;

/// What a board gives `Vm::load_with_registry`: its functions, and the
/// hook that hears about every abandoned parked call.
pub struct HostRegistry<'a> {
    functions: &'a [HostFunction<'a>],
    on_cancel: Option<&'a dyn Fn(HostCancel)>,
    max_message: Option<MessageLimit<'a>>,
}

impl<'a> HostRegistry<'a> {
    pub fn new(functions: &'a [HostFunction<'a>]) -> Self {
        Self {
            functions,
            on_cancel: None,
            max_message: None,
        }
    }

    /// The hook the VM calls inside `Vm::run`, at once, when the task of
    /// an open host call is cancelled or the run ends, before any later
    /// instruction. A function that returns `HostCall::Pending` needs it:
    /// without it the call fails with `RUNTIME-HOST`. The refusal comes
    /// after the board callback ran, so install the hook before
    /// registering any function that can park. The hook must not
    /// panic (the unwind leaves `Vm::run` and that cancel is lost), must
    /// not allocate without bound (it shares the heap: reserve ahead),
    /// and cannot touch the VM (`run` holds it). The release of a
    /// resource in a reported outcome always comes after the hook. A VM
    /// dropped before `Finished` reports nothing.
    pub fn on_cancel(self, hook: &'a dyn Fn(HostCancel)) -> Self {
        Self {
            on_cancel: Some(hook),
            ..self
        }
    }

    /// The most bytes of a message that the program gives to a function, by
    /// the arguments before it. The VM stops there: a small value that shares
    /// its parts can be huge once it is flat. Without it the heap limit is the
    /// only bound. The hook must not allocate and cannot touch the VM.
    pub fn max_message(self, hook: MessageLimit<'a>) -> Self {
        Self {
            max_message: Some(hook),
            ..self
        }
    }

    /// Uses a combined function table with this registry's hooks.
    pub fn with_functions(self, functions: &'a [HostFunction<'a>]) -> Self {
        Self { functions, ..self }
    }

    pub fn message_hook(&self) -> Option<MessageLimit<'a>> {
        self.max_message
    }

    pub fn functions(&self) -> &'a [HostFunction<'a>] {
        self.functions
    }

    pub fn cancel_hook(&self) -> Option<&'a dyn Fn(HostCancel)> {
        self.on_cancel
    }
}

#[derive(Debug, PartialEq)]
pub enum HostNode {
    Scalar(HostValue),
    List(usize),
    Map(usize),
    Optional(bool),
    Result(bool),
    Struct(&'static str),
    Variant(&'static str, &'static str),
}

#[derive(Default, Debug, PartialEq)]
pub struct HostTree(Vec<HostNode>);

impl HostTree {
    pub fn try_with_capacity(capacity: usize) -> Result<Self, alloc::collections::TryReserveError> {
        let mut nodes = Vec::new();
        nodes.try_reserve_exact(capacity)?;
        Ok(Self(nodes))
    }

    pub fn nodes(&self) -> &[HostNode] {
        &self.0
    }

    pub fn into_nodes(self) -> Vec<HostNode> {
        self.0
    }

    #[allow(clippy::disallowed_methods, reason = "one reserved node")]
    pub fn try_push(&mut self, node: HostNode) -> Result<(), HostNode> {
        if matches!(node, HostNode::Scalar(HostValue::Compound(_)))
            || self.0.try_reserve(1).is_err()
        {
            return Err(node);
        }
        self.0.push(node);
        Ok(())
    }
}

/// Why a network operation failed: what the program sees of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetError {
    pub kind: NetErrorKind,
    /// The system's error number, where there is one.
    pub code: Option<i32>,
    /// The system's words, such as `Connection refused`.
    pub text: Cow<'static, str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetErrorKind {
    HostNotFound,
    Refused,
    TimedOut,
    /// The peer reset or closed the connection.
    Closed,
    /// A TLS setup, certificate, or handshake failure.
    Tls,
    Failed,
}

/// Options for a client `TLS.Context`, checked when it is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsClientOptions<'a> {
    pub ca_file: &'a str,
    pub cert_file: &'a str,
    pub key_file: &'a str,
    pub alpn: &'a [String],
}

/// Client TLS over [`Net`] stream sockets.
pub trait Tls {
    /// Checks `options` for this target when building a `TLS.Context`.
    fn check_client(&self, options: &TlsClientOptions<'_>) -> Result<(), NetError>;

    /// Starts or polls a TLS client connection for `id`, with the rules of
    /// [`Net::connect`].
    fn connect(
        &self,
        id: u64,
        host: &str,
        port: u16,
        options: &TlsClientOptions<'_>,
    ) -> NetResult<Endpoint>;

    /// The ALPN protocol selected in the handshake of `id`, or empty for none,
    /// a plain socket, or a closed socket.
    fn alpn(&self, id: u64) -> String;

    /// Whether the end of input on `id` was clean (`close_notify` for TLS,
    /// or plain TCP).
    fn clean_eof(&self, _id: u64) -> bool {
        true
    }
}

/// The peer of a connection, or the local end of a listener.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The IP address as text, empty when unknown: no scope id after an IPv6
    /// one, and an IPv4 one mapped to IPv6 as `a.b.c.d`.
    pub address: String,
    pub port: u16,
}

/// `None` is an operation that is still under way.
pub type NetResult<T> = Result<Option<T>, NetError>;

/// Stream sockets, where the host has a network (`Vm::set_net`). The VM picks
/// an id for each socket and listener, never twice the same, and keeps the
/// timeouts and the owners.
///
/// No call blocks: one that cannot end now answers `None`, `ready` names its
/// socket when there is news, and the VM makes the same call again. News of a
/// socket repeats its read and its write, so a call may come again too early
/// and answers `None` again.
///
/// Only the thread that runs the VM calls these methods. Other threads of an
/// adapter may do the work; they never call the VM. They store a result first,
/// then let `ready` name the socket, then end the adapter's wait. News that
/// comes before a wait starts must end it at once, so the wait checks for it
/// under its lock: the VM may ask to wait without a look at `ready`. News ends
/// a wait only when `Wait::net` is true, as the VM may not take it otherwise.
///
/// The adapter bounds what it holds: it reads a fixed amount ahead and stops
/// until the VM takes it, accepts a fixed number of connections ahead, and has
/// one write under way for each socket. Only a closed socket holds more: all the
/// `unsent` of its `close`, until it is out or dropped. An idle socket should
/// hold little, as these bytes may count for the memory limit.
///
/// When the adapter is dropped it closes what is still open, as a run that stops
/// early leaves that to it. This does not cut short a closed socket that still
/// sends, which keeps its time as long as the process lives.
pub trait Net {
    /// The first call for `id` starts to connect it.
    fn connect(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint>;

    /// The first call for `id` starts to listen; port 0 picks a free one.
    fn listen(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint>;

    /// Takes the next connection of `listener`, which becomes socket `id`. The
    /// id counts only with an answer `Some`: after `None` keep nothing under
    /// it, as the next call may bring another id and this one may go to another
    /// socket. An error closes the listener, so a failure that passes (a
    /// connection that is gone, no free descriptors) is tried again instead.
    fn accept(&self, listener: u64, id: u64) -> NetResult<Endpoint>;

    /// Copies what has come; 0 is the end of the input. `buf` is not empty.
    fn read(&self, id: u64, buf: &mut [u8]) -> NetResult<usize>;

    /// Checks for idle input. A completed check reports true only if there are
    /// no bytes, EOF or error. If a normal read is under way, reports what is
    /// known without waiting on it. The next read still gets anything found.
    fn probe(&self, _id: u64) -> NetResult<bool> {
        Ok(Some(false))
    }

    /// How many of `bytes` went out, at least one. An adapter may copy a part
    /// of them, answer `None` while it sends that one copy, also when asked
    /// again, and then its length: each call starts with the same bytes.
    fn write(&self, id: u64, bytes: &[u8]) -> NetResult<usize>;

    /// Ends a socket or a listener: once for each id of a `connect` or a
    /// `listen`, also a failed one, and of an `accept` that gave `Some`. What
    /// `write` has counted still goes out. Nobody asks for the result of an
    /// operation under way.
    ///
    /// `unsent` is what the write buffer held. When it is empty, a write under
    /// way is dropped and the socket ends at once. Otherwise the adapter sends
    /// it after the close, for at most 30 seconds, and then drops the rest.
    ///
    /// `unsent` starts with the bytes of the last `write` that has not yet
    /// answered with its length, also when they are already out: the adapter
    /// skips what it took of them, or the peer gets them twice.
    ///
    /// The call itself never waits. An adapter whose process ends with the run
    /// waits for these bytes after it, within the same time, and tells the user
    /// how many were dropped. They count as dropped when the time is up and when
    /// the send fails.
    ///
    /// A listener takes with it the connections that no `accept` took.
    /// Where the platform's close can block, it runs on another thread.
    fn close(&self, id: u64, unsent: Vec<u8>);

    /// The next socket with news since it was last named here. One that is
    /// closed, or has nothing new, does no harm.
    fn ready(&self) -> Option<u64>;

    /// Closes the write half of socket `id` once buffered writes are sent.
    fn close_write(&self, _id: u64) {}

    /// Client TLS support, or `None` when the target has no TLS.
    fn tls(&self) -> Option<&dyn Tls> {
        None
    }
}
