//! What the host gives the VM. Ports only: no logic, no I/O.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
use alloc::{string::String, vec::Vec};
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

pub struct HostFunction<'a> {
    pub key: &'a str,
    pub params: &'a [HostType],
    pub returns: HostReturn,
    pub call: &'a dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>,
}

/// What a board gives `Vm::load_with_registry`: its functions, and the
/// hook that hears about every abandoned parked call.
pub struct HostRegistry<'a> {
    functions: &'a [HostFunction<'a>],
    on_cancel: Option<&'a dyn Fn(HostCancel)>,
}

impl<'a> HostRegistry<'a> {
    pub fn new(functions: &'a [HostFunction<'a>]) -> Self {
        Self {
            functions,
            on_cancel: None,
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
