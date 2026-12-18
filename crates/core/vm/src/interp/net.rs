use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use micro_builtins::{Outcome, Tcp, Tls as TlsOp};
use micro_diag::Code;
use micro_ports::{Endpoint, Host, Net, NetError, NetErrorKind, Tls, TlsClientOptions};
use micro_value::{Map, ResourceKey, ResourceReleases, TaskKey, Value};

use super::object::Sink;
use super::task::{Scheduler, timer_deadline, timer_now_ms};
use super::{Fault, Flow, INTERNAL, Turn, Vm, WRONG_TAG};

const HEAP: Code = Code::RuntimeHeapLimit;
const NO_HOST: &str = "network: host not found";
pub(super) const READ_FAILED: &str = "could not read from the stream";
const WRITE_FAILED: &str = "could not write to the stream";
pub(super) const SOCKET: &str = "TCP.Socket";
const LISTENER: &str = "TCP.Listener";
pub(super) const TLS_CONTEXT: &str = "TLS.Context";
/// The longest line, and the most bytes of one call.
const LIMIT: usize = 1_048_576;
/// What the write buffer holds before a write waits, unless the program says.
const OUT_LIMIT: usize = 65_536;
const READ_AHEAD: usize = 4096;
const READ_MOST: usize = 65_536;

pub(super) const SOCKET_CLOSED: Step = Step::Fail("net.closed", "network: socket is closed");
const LISTENER_CLOSED: Step = Step::Fail("net.closed", "network: listener is closed");
const TIMED_OUT: Step = Step::Fail("net.timeout", "network: operation timed out");

/// What a task waits for on a socket. The first task of `Read` and of `Write`
/// does its operation and the others wait for their turn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Read,
    Write,
}

/// A wait for the write buffer, which has no turns. Its end is kept here, as
/// the buffer and the socket may change before the task runs.
enum Flush {
    Waits,
    Out,
    Failed(NetError),
}

/// A parked call, which runs again when its task wakes.
pub(super) struct NetWait {
    socket: u64,
    side: Side,
    deadline_ms: Option<u64>,
    /// Whether its operation is under way, or it waits for its turn.
    has_turn: bool,
    expired: bool,
    pub(super) probing: bool,
    /// The text or the bytes of a send, and how many of them are out.
    sending: Option<(Value, usize)>,
    flush: Option<Flush>,
    #[cfg(feature = "http")]
    pub(super) head_scan: micro_builtins::http::ResponseScan,
}

pub(super) enum End {
    Eof,
    Failed(NetError),
}

#[derive(Default)]
pub(super) struct Input {
    data: Vec<u8>,
    start: usize,
    /// The bytes after `start` that hold no line feed.
    scanned: usize,
    pub(super) end: Option<End>,
}

impl Input {
    pub(super) fn pending(&self) -> &[u8] {
        self.data.get(self.start..).unwrap_or_default()
    }

    /// Reads once. `false` when nothing has come.
    pub(super) fn fill(
        &mut self,
        port: &dyn Net,
        id: u64,
        want: Option<usize>,
    ) -> Result<bool, Code> {
        let room = want
            .map_or(0, |n| n.saturating_sub(self.pending().len()))
            .clamp(READ_AHEAD, READ_MOST);
        self.fill_room(port, id, room)
    }

    pub(super) fn fill_room(&mut self, port: &dyn Net, id: u64, room: usize) -> Result<bool, Code> {
        self.data.drain(..self.start);
        self.start = 0;
        let have = self.data.len();

        self.data.try_reserve(room).map_err(|_| HEAP)?;
        self.data.resize(have.saturating_add(room), 0);
        let got = port.read(id, self.data.get_mut(have..).unwrap_or_default());
        let count = got.as_ref().map_or(0, |n| n.unwrap_or(0)).min(room);
        self.data.truncate(have.saturating_add(count));
        if self.data.is_empty() {
            self.data = Vec::new();
        }
        match got {
            Ok(None) => return Ok(false),
            Ok(Some(0)) => self.end = Some(End::Eof),
            Ok(Some(_)) => {}
            Err(error) => self.end = Some(End::Failed(error)),
        }
        Ok(true)
    }

    fn line_feed(&mut self) -> Option<usize> {
        let window = self.pending().len().min(LIMIT.saturating_add(1));
        let at = self
            .pending()
            .get(self.scanned..window)?
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|at| self.scanned.saturating_add(at));
        self.scanned = at.unwrap_or(window);
        at
    }

    fn ready(&mut self, want: Option<usize>) -> bool {
        self.end.is_some()
            || match want {
                Some(_) => !self.pending().is_empty(),
                None => self.line_feed().is_some() || self.pending().len() > LIMIT,
            }
    }

    pub(super) fn consume(&mut self, count: usize) {
        self.start = self.start.saturating_add(count);
        self.scanned = 0;
        if self.pending().is_empty() {
            self.data = Vec::new();
            self.start = 0;
        }
    }

    fn take_bytes(&mut self, count: usize) -> Result<Step, Code> {
        let pending = self.pending();
        let count = pending.len().min(count);
        if count == 0
            && let Some(End::Failed(error)) = &self.end
        {
            return Ok(Step::System(READ_FAILED, copy(error)?, None));
        }
        let value = Value::try_bytes(pending.get(..count).unwrap_or_default());
        self.consume(count);
        Ok(Step::Ok(value.map_err(|_| HEAP)?))
    }

    fn take_line(&mut self) -> Result<Step, Code> {
        let feed = self.line_feed();
        let pending = self.pending();
        let (line, used) = match feed {
            Some(at) => {
                let line = pending.get(..at).unwrap_or_default();
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                (line, at.saturating_add(1))
            }
            None if pending.len() > LIMIT => return Ok(Step::TooLong),
            None => match &self.end {
                Some(End::Failed(error)) => {
                    return Ok(Step::System(READ_FAILED, copy(error)?, None));
                }
                _ if pending.is_empty() => {
                    return Ok(Step::Fail("net.eof", "network: end of input"));
                }
                _ => (pending, pending.len()),
            },
        };
        let text = micro_builtins::from_utf8(line);
        self.consume(used);
        Ok(Step::Text(text))
    }
}

pub(super) struct Socket {
    id: u64,
    /// The task whose end closes the socket.
    owner: TaskKey,
    peer: Option<(Value, u16)>,
    pub(super) input: Input,
    /// The rest of a cancelled send, which keeps the turn to write.
    rest: Option<(Value, usize)>,
    /// What `TCP.write` left, sent up to `out_sent`. Nothing while there is a
    /// `rest`, as writes wait for their turn.
    out: Vec<u8>,
    out_sent: usize,
    out_limit: usize,
    out_error: Option<NetError>,
    queues: [Vec<TaskKey>; 2],
    /// The tasks that wait until the write buffer holds at most so many bytes.
    flushers: Vec<(TaskKey, usize)>,
    /// Closed for the program, and open until its last flusher ends.
    closing: bool,
    half_close_pending: bool,
}

impl Socket {
    fn queue(&mut self, side: Side) -> &mut Vec<TaskKey> {
        let [read, write] = &mut self.queues;
        match side {
            Side::Read => read,
            Side::Write => write,
        }
    }

    /// Whether it is the turn of `task`, which joins the queue if needed.
    #[allow(clippy::disallowed_methods, reason = "one reserved slot")]
    pub(super) fn enter(&mut self, side: Side, task: TaskKey) -> Result<bool, Code> {
        let queue = self.queue(side);
        if !queue.contains(&task) {
            queue.try_reserve(1).map_err(|_| HEAP)?;
            queue.push(task);
        }
        Ok(self.queue(side).first() == Some(&task) && (side == Side::Read || self.rest.is_none()))
    }

    fn leave(
        &mut self,
        scheduler: &mut Scheduler,
        task: TaskKey,
        parked: Option<&NetWait>,
    ) -> Result<(), Code> {
        let flushes = parked.is_some_and(|wait| wait.flush.is_some());
        if !flushes {
            self.flushers.retain(|(other, _)| *other != task);
        }
        for side in [Side::Read, Side::Write] {
            if !flushes && parked.is_some_and(|wait| wait.side == side) {
                continue;
            }
            let queue = self.queue(side);
            if let Some(at) = queue.iter().position(|other| *other == task) {
                queue.remove(at);
                if let Some(next) = queue.first().filter(|_| at == 0) {
                    scheduler.wake(*next)?;
                }
            }
        }
        Ok(())
    }

    fn unsent(&self) -> usize {
        self.out.len().saturating_sub(self.out_sent)
    }

    #[allow(clippy::disallowed_methods, reason = "room reserved before the copy")]
    fn buffer(&mut self, bytes: &[u8]) -> Result<(), Code> {
        if self.out_sent > self.out.len() / 2 {
            self.out.drain(..self.out_sent);
            self.out_sent = 0;
        }
        self.out.try_reserve(bytes.len()).map_err(|_| HEAP)?;
        self.out.extend_from_slice(bytes);
        Ok(())
    }

    /// Goes on with the rest of a cancelled send, whose errors have no reader,
    /// and with the write buffer, whose first error stays for the next call.
    fn pump(&mut self, port: &dyn Net) {
        if let Some((value, sent)) = &mut self.rest {
            let bytes = content(value).unwrap_or_default();
            if matches!(push(port, self.id, bytes, sent), Ok(false)) {
                return;
            }
            self.rest = None;
        }
        if !self.out.is_empty() {
            match push(port, self.id, &self.out, &mut self.out_sent) {
                Ok(false) => return,
                Ok(true) => {}
                Err(error) => self.out_error = Some(error),
            }
            self.out = Vec::new();
            self.out_sent = 0;
        }
        self.finish_half_close(port);
    }

    #[cfg(feature = "http")]
    pub(super) fn request_half_close(&mut self, port: &dyn Net) {
        self.half_close_pending = true;
        self.finish_half_close(port);
    }

    fn finish_half_close(&mut self, port: &dyn Net) {
        if self.half_close_pending
            && self.rest.is_none()
            && self.out.is_empty()
            && self.queues[1].is_empty()
        {
            self.half_close_pending = false;
            port.close_write(self.id);
        }
    }

    fn end(&mut self, port: &dyn Net, linger: bool) {
        let mut unsent = core::mem::take(&mut self.out);
        if linger {
            unsent.drain(..self.out_sent.min(unsent.len()));
        } else {
            unsent = Vec::new();
        }
        port.close(self.id, unsent);
    }

    /// `pump`, and the end of each wait that has what it waits for.
    fn pump_out(&mut self, port: &dyn Net, scheduler: &mut Scheduler) -> Result<(), Code> {
        self.pump(port);
        let unsent = self.unsent();
        while let Some(at) = self
            .flushers
            .iter()
            .position(|(_, target)| unsent <= *target)
        {
            let (task, _) = self.flushers.remove(at);
            let end = match &self.out_error {
                Some(error) => Flush::Failed(copy(error)?),
                None => Flush::Out,
            };
            if let Some(wait) = &mut scheduler.task(task)?.net {
                wait.flush = Some(end);
            }
            scheduler.wake(task)?;
        }
        Ok(())
    }

    /// The end of a write or a flush when the buffer has room, or a wait.
    #[allow(clippy::disallowed_methods, reason = "one reserved slot")]
    fn flush(&mut self, task: TaskKey, deadline: Option<u64>, target: usize) -> Result<Step, Code> {
        if let Some(error) = &self.out_error {
            return Ok(Step::System(WRITE_FAILED, copy(error)?, None));
        }
        if self.unsent() <= target {
            return Ok(Step::Ok(Value::void()));
        }
        self.flushers.try_reserve(1).map_err(|_| HEAP)?;
        self.flushers.push((task, target));
        let mut wait = NetWait::new(self.id, Side::Write, deadline, true);
        wait.flush = Some(Flush::Waits);
        Ok(Step::Park(wait))
    }
}

pub(super) struct TlsContext {
    id: u64,
    ca_file: String,
    cert_file: String,
    key_file: String,
    pub(super) alpn: Vec<String>,
}

impl TlsContext {
    fn options(&self) -> TlsClientOptions<'_> {
        TlsClientOptions {
            ca_file: &self.ca_file,
            cert_file: &self.cert_file,
            key_file: &self.key_file,
            alpn: &self.alpn,
        }
    }
}

#[derive(Default)]
pub(super) struct Network<'a> {
    port: Option<&'a dyn Net>,
    /// In the order of their ids.
    sockets: Vec<Socket>,
    last_id: u64,
    contexts: Vec<TlsContext>,
    context_releases: Option<ResourceReleases>,
    last_context_id: u64,
}

impl<'a> Network<'a> {
    pub(super) fn present(&self) -> bool {
        self.port.is_some()
    }

    pub(super) fn tls_present(&self) -> bool {
        self.port.is_some_and(|port| port.tls().is_some())
    }

    fn reap_contexts(&mut self) {
        let Some(releases) = &self.context_releases else {
            return;
        };
        while let Some(key) = releases.pop() {
            if let Ok(at) = self
                .contexts
                .binary_search_by_key(&key.generation, |c| c.id)
            {
                self.contexts.remove(at);
            }
        }
    }

    pub(super) fn find_context(&self, id: u64) -> Option<&TlsContext> {
        let at = self.contexts.binary_search_by_key(&id, |c| c.id).ok()?;
        self.contexts.get(at)
    }

    /// The socket of a handle.
    pub(super) fn find(&mut self, id: u64) -> Option<&mut Socket> {
        self.find_any(id).filter(|socket| !socket.closing)
    }

    fn find_any(&mut self, id: u64) -> Option<&mut Socket> {
        let at = self.sockets.binary_search_by_key(&id, |s| s.id).ok()?;
        self.sockets.get_mut(at)
    }

    /// Whether the time of `wait` is up. A task that gets its turn after its
    /// deadline does not start; the close of a socket in time goes first.
    fn is_late(&mut self, wait: &NetWait, now_ms: u64) -> bool {
        wait.expired
            || (!wait.has_turn || wait.probing)
                && wait.deadline_ms.is_some_and(|deadline| deadline <= now_ms)
                && self.find(wait.socket).is_some()
    }

    /// The id for the next socket, with room for it in the table.
    fn next_id(&mut self) -> Result<u64, Code> {
        self.sockets.try_reserve(1).map_err(|_| HEAP)?;
        self.last_id.checked_add(1).ok_or(INTERNAL)
    }

    #[allow(clippy::disallowed_methods, reason = "next_id reserved the slot")]
    fn insert(&mut self, id: u64, owner: TaskKey) {
        self.last_id = id;
        self.sockets.push(Socket {
            id,
            owner,
            peer: None,
            input: Input::default(),
            rest: None,
            out: Vec::new(),
            out_sent: 0,
            out_limit: OUT_LIMIT,
            out_error: None,
            queues: Default::default(),
            flushers: Vec::new(),
            closing: false,
            half_close_pending: false,
        });
    }

    /// With `linger` the write buffer goes out after the close, and the tasks
    /// that wait for it go on.
    fn close(&mut self, scheduler: &mut Scheduler, id: u64, linger: bool) -> Result<(), Code> {
        let Ok(at) = self.sockets.binary_search_by_key(&id, |s| s.id) else {
            return Ok(());
        };
        let socket = self.sockets.get_mut(at).ok_or(INTERNAL)?;
        if linger && !socket.flushers.is_empty() {
            socket.closing = true;
            for task in socket.queues.iter().flatten() {
                scheduler.wake(*task)?;
            }
            return Ok(());
        }
        let mut socket = self.sockets.remove(at);
        if let Some(port) = self.port {
            socket.end(port, linger);
        }
        let flushers = socket.flushers.iter().map(|(task, _)| task);
        for task in socket.queues.iter().flatten().chain(flushers) {
            scheduler.wake(*task)?;
        }
        Ok(())
    }

    pub(super) fn close_owned(
        &mut self,
        scheduler: &mut Scheduler,
        owner: TaskKey,
    ) -> Result<(), Code> {
        while let Some(id) = self
            .sockets
            .iter()
            .rfind(|s| s.owner == owner && !s.closing)
            .map(|s| s.id)
        {
            self.close(scheduler, id, true)?;
        }
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        while let Some((port, mut socket)) = self.port.zip(self.sockets.pop()) {
            socket.end(port, true);
        }
        self.contexts.clear();
    }

    /// Wakes the tasks of every socket with news.
    pub(super) fn poll(&mut self, scheduler: &mut Scheduler) -> Result<(), Code> {
        self.reap_contexts();
        let Some(port) = self.port.filter(|_| !self.sockets.is_empty()) else {
            return Ok(());
        };
        while let Some(id) = port.ready() {
            let Some(socket) = self.find_any(id) else {
                continue;
            };
            socket.pump_out(port, scheduler)?;
            let [read, write] = &socket.queues;
            for task in read.first().into_iter().chain(write.first()) {
                scheduler.wake(*task)?;
            }
            self.end_closing(scheduler, id)?;
        }
        Ok(())
    }

    /// Whether a socket can have news that the run waits for.
    pub(super) fn waiting(&self) -> bool {
        self.sockets.iter().any(|s| {
            s.rest.is_some() || !s.out.is_empty() || s.queues.iter().any(|q| !q.is_empty())
        })
    }

    /// Takes a cancelled task off its socket. The rest of a send, which may be
    /// half out, goes on without it unless its socket closes with the task.
    pub(super) fn cancel(
        &mut self,
        scheduler: &mut Scheduler,
        task: TaskKey,
        wait: NetWait,
    ) -> Result<(), Code> {
        let port = self.port;
        let Some(socket) = self.find_any(wait.socket) else {
            return Ok(());
        };
        if socket.owner != task && wait.sending.is_some() {
            socket.rest = wait.sending;
            // The task may have taken the news without running since.
            if let Some(port) = port {
                socket.pump(port);
            }
        }
        self.leave(scheduler, wait.socket, task, None)
    }

    /// The last flusher of a closed socket ends it.
    fn end_closing(&mut self, scheduler: &mut Scheduler, id: u64) -> Result<(), Code> {
        let ends = |s: &mut Socket| s.closing && s.flushers.is_empty();
        if self.find_any(id).is_some_and(ends) {
            self.close(scheduler, id, true)?;
        }
        Ok(())
    }

    /// Takes `task` off the queues that it does not wait in.
    fn leave(
        &mut self,
        scheduler: &mut Scheduler,
        id: u64,
        task: TaskKey,
        parked: Option<&NetWait>,
    ) -> Result<(), Code> {
        let port = self.port;
        let Some(socket) = self.find_any(id) else {
            return Ok(());
        };
        socket.leave(scheduler, task, parked)?;
        if let Some(port) = port {
            socket.finish_half_close(port);
        }
        self.end_closing(scheduler, id)
    }
}

impl NetWait {
    pub(super) fn new(socket: u64, side: Side, deadline_ms: Option<u64>, has_turn: bool) -> Self {
        Self {
            socket,
            side,
            deadline_ms,
            has_turn,
            expired: false,
            probing: false,
            sending: None,
            flush: None,
            #[cfg(feature = "http")]
            head_scan: Default::default(),
        }
    }

    #[cfg(feature = "http")]
    pub(super) fn expired(&self) -> bool {
        self.expired
    }

    pub(super) fn expire(&mut self) {
        self.expired = true;
    }
}

/// How one run of a call ends.
pub(super) enum Step {
    Done(Value),
    Ok(Value),
    Text(Outcome),
    TooLong,
    Fail(&'static str, &'static str),
    /// A system error under this first line, and the host and port of an open.
    System(&'static str, NetError, Option<(Value, i64)>),
    Park(NetWait),
}

/// The error stays with the socket for the next call, so this is a copy.
#[allow(clippy::disallowed_methods, reason = "room reserved before the copy")]
#[cfg(feature = "http")]
pub(super) fn copy_net_error(error: &NetError) -> Result<NetError, Code> {
    copy(error)
}

/// The error stays with the socket for the next call, so this is a copy.
#[allow(clippy::disallowed_methods, reason = "room reserved before the copy")]
fn copy(error: &NetError) -> Result<NetError, Code> {
    let mut text = String::new();
    text.try_reserve_exact(error.text.len()).map_err(|_| HEAP)?;
    text.push_str(&error.text);
    Ok(NetError {
        text: text.into(),
        ..*error
    })
}

fn content(value: &Value) -> Option<&[u8]> {
    value.as_str().map(str::as_bytes).or(value.as_bytes())
}

/// Sends from `sent` on. `false` when the system takes no more for now.
fn push(port: &dyn Net, id: u64, bytes: &[u8], sent: &mut usize) -> Result<bool, NetError> {
    while let Some(rest) = bytes.get(*sent..).filter(|rest| !rest.is_empty()) {
        match port.write(id, rest)? {
            Some(count) if count > 0 => *sent = sent.saturating_add(count),
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn kind_name(kind: NetErrorKind) -> &'static str {
    match kind {
        NetErrorKind::HostNotFound => "net.host_not_found",
        NetErrorKind::Refused => "net.refused",
        NetErrorKind::TimedOut => "net.timeout",
        NetErrorKind::Closed => "net.closed",
        NetErrorKind::Tls => "net.tls",
        NetErrorKind::Failed => "net.failed",
    }
}

fn text(value: &str) -> Result<Value, Code> {
    Value::try_string(value).map_err(|_| HEAP)
}

/// A handle names its socket by `generation`. The `index` of a listener is
/// its port, which the program may ask after the close.
fn handle(name: &'static str, id: u64, port: u16) -> Result<Value, Code> {
    let key = ResourceKey {
        index: usize::from(port),
        generation: id,
    };
    Value::try_handle(key, name).map_err(|_| HEAP)
}

impl<'a> Vm<'a> {
    /// Gives the program a network. Without one, every `TCP` call fails with
    /// `RUNTIME-UNSUPPORTED-BUILTIN`.
    pub fn set_net(&mut self, port: &'a dyn Net) {
        self.net.port = Some(port);
    }

    pub(super) fn tcp_builtin<H: Host>(
        &mut self,
        host: &H,
        op: Tcp,
        start: usize,
        arity: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        let charge_write = matches!(
            op,
            Tcp::Send | Tcp::SendBytes | Tcp::Write | Tcp::WriteBytes
        );
        self.net_builtin(
            host,
            start,
            arity,
            turn,
            charge_write,
            op == Tcp::Accept,
            |vm, call, wait| vm.tcp_step(op, call, wait),
        )
    }

    pub(super) fn tls_builtin<H: Host>(
        &mut self,
        host: &H,
        op: TlsOp,
        start: usize,
        arity: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        self.net_builtin(host, start, arity, turn, false, false, |vm, call, wait| {
            vm.tls_step(op, call, wait)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn net_builtin<H: Host>(
        &mut self,
        host: &H,
        start: usize,
        arity: usize,
        turn: &mut Turn,
        charge_write: bool,
        is_accept: bool,
        run_step: impl FnOnce(&mut Self, &Call<'_>, Option<NetWait>) -> Result<Step, Fault>,
    ) -> Result<Flow, Fault> {
        let task = self.scheduler.active_key()?;
        let port = self.net.port.ok_or(INTERNAL)?;
        let wait = self.scheduler.task(task)?.net.take();
        let window = self
            .state
            .registers
            .get(start..start.saturating_add(arity))
            .ok_or(INTERNAL)?;
        let args: [Value; 4] =
            core::array::from_fn(|n| window.get(n).cloned().unwrap_or(Value::void()));
        if wait.is_none() && charge_write {
            turn.charge(args[1].byte_units());
        }
        let id = match (&wait, args[0].resource_key()) {
            (Some(wait), _) => Some(wait.socket),
            (None, key) => key.map(|key| key.generation),
        };
        let call = Call {
            task,
            port,
            now_ms: timer_now_ms(host),
            args: &args,
            arity,
        };
        let wait = wait.map(|mut wait| {
            if self.net.is_late(&wait, call.now_ms) {
                wait.expire();
            }
            wait
        });
        let step = match wait {
            Some(wait) if wait.expired && !wait.probing => {
                // The peer may have a part of the operation under way.
                if wait.has_turn && !is_accept {
                    self.net.close(&mut self.scheduler, wait.socket, false)?;
                }
                TIMED_OUT
            }
            Some(NetWait {
                flush: Some(end), ..
            }) => match end {
                Flush::Waits => SOCKET_CLOSED,
                Flush::Out => Step::Ok(Value::void()),
                Flush::Failed(error) => Step::System(WRITE_FAILED, error, None),
            },
            wait => run_step(self, &call, wait)?,
        };
        let parked = match &step {
            Step::Park(wait) => Some(wait),
            _ => None,
        };
        if let Some(id) = parked.map(|wait| wait.socket).or(id) {
            self.net.leave(&mut self.scheduler, id, task, parked)?;
        }
        let value = match step {
            Step::Park(wait) => {
                if let Some(deadline_ms) = wait.deadline_ms {
                    self.scheduler.arm_timer(task, deadline_ms)?;
                }
                self.scheduler.park_net(task, wait)?;
                return Ok(Flow::Park);
            }
            Step::Done(value) => value,
            Step::Ok(value) => {
                turn.charge(value.byte_units());
                Value::try_result(true, value).map_err(|_| HEAP)?
            }
            Step::Text(Outcome::Done(value)) => {
                turn.charge(value.byte_units());
                value
            }
            Step::Text(Outcome::ErrorResultWithDetails(kind, message, details)) => {
                self.net_error(kind, message, None, Some(details))?
            }
            Step::Text(_) => return Err(HEAP.into()),
            Step::TooLong => {
                self.net
                    .close(&mut self.scheduler, id.ok_or(INTERNAL)?, false)?;
                let message = text("network: line exceeds 1048576 bytes")?;
                self.net_error("net.too_large", message, None, None)?
            }
            Step::Fail(kind, message) => self.net_error(kind, text(message)?, None, None)?,
            Step::System(head, error, place) => self.system_error(head, &error, place)?,
        };
        *self.register_mut(0, start)? = value;
        Ok(Flow::Next)
    }

    fn net_error(
        &self,
        kind: &str,
        message: Value,
        code: Option<i32>,
        details: Option<Value>,
    ) -> Result<Value, Fault> {
        let Some(kit) = &self.error_kit else {
            return Value::try_result(false, message).map_err(|_| HEAP.into());
        };
        let code = code
            .map(|code| self.optional(Some(Value::int(code.into()))))
            .transpose()?;
        Ok(kit.system_failure(kind, message, code, details, &self.call_place()?)?)
    }

    fn system_error(
        &self,
        head: &str,
        error: &NetError,
        place: Option<(Value, i64)>,
    ) -> Result<Value, Fault> {
        let mut out = Sink {
            text: String::new(),
            full: false,
        };
        let mut details = None;
        out.write_str(head).map_err(|_| HEAP)?;
        if let Some((host, port)) = place {
            let name = host.as_str().ok_or(INTERNAL)?;
            write!(out, "\n  host: {name}\n  port: {port}").map_err(|_| HEAP)?;
            let map = Map::try_build([(text("host")?, host)].into_iter()).map_err(|_| HEAP)?;
            details = Some(Value::try_map(map).map_err(|_| HEAP)?);
        }
        write!(out, "\n  system error: {}", error.text).map_err(|_| HEAP)?;
        if let Some(code) = error.code {
            write!(out, "; errno={code}").map_err(|_| HEAP)?;
        }
        self.net_error(kind_name(error.kind), text(&out.text)?, error.code, details)
    }

    fn tcp_step(&mut self, op: Tcp, call: &Call<'_>, wait: Option<NetWait>) -> Result<Step, Fault> {
        let args = call.args;
        match op {
            Tcp::Connect | Tcp::Listen => self.open(op == Tcp::Listen, call, wait),
            Tcp::Accept => self.accept(call, wait),
            Tcp::LocalPort => {
                let port = args[0].resource_key().ok_or(WRONG_TAG)?.index;
                Ok(Step::Done(Value::int(
                    i64::try_from(port).map_err(|_| INTERNAL)?,
                )))
            }
            Tcp::RemoteAddress | Tcp::RemotePort => {
                let peer = self.net.find(call.id(SOCKET)?).and_then(|s| s.peer.clone());
                Ok(Step::Done(match (op, peer) {
                    (Tcp::RemoteAddress, Some((address, _))) => address,
                    (Tcp::RemoteAddress, None) => text("")?,
                    (_, peer) => Value::int(peer.map_or(0, |(_, port)| port.into())),
                }))
            }
            Tcp::ReadLine => self.read(call, wait, None, 1),
            Tcp::RecvBytes => match usize::try_from(call.int(1)?) {
                Ok(count @ 1..=LIMIT) => self.read(call, wait, Some(count), 2),
                _ => Ok(Step::Fail(
                    "argument",
                    "network: read size must be 1..1048576",
                )),
            },
            Tcp::SendBytes | Tcp::WriteBytes
                if args[1].as_bytes().ok_or(WRONG_TAG)?.len() > LIMIT =>
            {
                Ok(Step::Fail(
                    "argument",
                    "network: bytes exceed 1048576 per call",
                ))
            }
            Tcp::Send | Tcp::SendBytes => self.write(call, wait, false),
            Tcp::Write | Tcp::WriteBytes => self.write(call, wait, true),
            Tcp::Flush => match call.deadline(1, &wait)? {
                Ok(deadline) => Ok(match self.net.find(call.id(SOCKET)?) {
                    Some(socket) => socket.flush(call.task, deadline, 0)?,
                    None => SOCKET_CLOSED,
                }),
                Err(step) => Ok(step),
            },
            Tcp::WriteLimit => {
                let Ok(limit @ 1024..=16_777_216) = usize::try_from(call.int(1)?) else {
                    let message = "network: write limit must be 1024..16777216 bytes";
                    return Ok(Step::Fail("argument", message));
                };
                let Some(socket) = self.net.find(call.id(SOCKET)?) else {
                    return Ok(SOCKET_CLOSED);
                };
                socket.out_limit = limit;
                Ok(Step::Ok(Value::void()))
            }
            Tcp::Close | Tcp::CloseListener => {
                let name = if op == Tcp::Close { SOCKET } else { LISTENER };
                self.net.close(&mut self.scheduler, call.id(name)?, true)?;
                Ok(Step::Done(Value::void()))
            }
        }
    }

    fn open(
        &mut self,
        listen: bool,
        call: &Call<'_>,
        wait: Option<NetWait>,
    ) -> Result<Step, Fault> {
        let name = call.args[0].as_str().ok_or(WRONG_TAG)?;
        let number = call.int(1)?;
        let deadline = if listen {
            None
        } else {
            match call.deadline(2, &wait)? {
                Ok(deadline) => deadline,
                Err(step) => return Ok(step),
            }
        };
        let port = match u16::try_from(number) {
            Ok(port) if listen || port > 0 => port,
            _ if listen => {
                return Ok(Step::Fail("argument", "network: port must be 0..65535"));
            }
            _ => return Ok(Step::Fail("argument", "network: port must be 1..65535")),
        };
        if name.contains('\0') {
            return Ok(Step::Fail("argument", "network: host cannot contain NUL"));
        }
        if name.is_empty() {
            let error = NetError {
                kind: NetErrorKind::Failed,
                code: Some(22),
                text: "Invalid argument".into(),
            };
            return Ok(Step::System(
                NO_HOST,
                error,
                Some((call.args[0].clone(), number)),
            ));
        }
        let id = match &wait {
            Some(wait) => wait.socket,
            None => {
                let id = self.net.next_id()?;
                self.net.insert(id, call.task);
                id
            }
        };
        let opened = if listen {
            call.port.listen(id, name, port)
        } else {
            call.port.connect(id, name, port)
        };
        self.finish_open(id, listen, deadline, call, number, opened)
    }

    fn finish_open(
        &mut self,
        id: u64,
        listen: bool,
        deadline: Option<u64>,
        call: &Call<'_>,
        number: i64,
        opened: Result<Option<Endpoint>, NetError>,
    ) -> Result<Step, Fault> {
        let socket = self.net.find(id).ok_or(INTERNAL)?;
        match opened {
            Ok(Some(end)) if listen => Ok(Step::Ok(handle(LISTENER, id, end.port)?)),
            Ok(Some(end)) => Ok(Step::Ok(connected(socket, &end)?)),
            Ok(None) => {
                socket.enter(Side::Read, call.task)?;
                Ok(Step::Park(NetWait::new(id, Side::Read, deadline, true)))
            }
            Err(error) => {
                self.net.close(&mut self.scheduler, id, false)?;
                let head = match (error.kind, listen) {
                    (NetErrorKind::HostNotFound, _) => NO_HOST,
                    (NetErrorKind::Tls, _) => "network: TLS connect failed",
                    (_, true) => "network: listen failed",
                    (_, false) => "network: connection failed",
                };
                Ok(Step::System(
                    head,
                    error,
                    Some((call.args[0].clone(), number)),
                ))
            }
        }
    }

    fn tls_step(
        &mut self,
        op: TlsOp,
        call: &Call<'_>,
        wait: Option<NetWait>,
    ) -> Result<Step, Fault> {
        let tls = call.port.tls().ok_or(INTERNAL)?;
        match op {
            TlsOp::ClientContext => self.tls_client_context(tls, call),
            TlsOp::Connect => self.tls_connect(tls, call, wait),
            TlsOp::Alpn => {
                let id = call.id(SOCKET)?;
                let alpn = match self.net.find(id) {
                    Some(_) => tls.alpn(id),
                    None => String::new(),
                };
                Ok(Step::Done(text(&alpn)?))
            }
        }
    }

    #[allow(clippy::disallowed_methods, reason = "room reserved before pushing")]
    fn tls_client_context(&mut self, tls: &dyn Tls, call: &Call<'_>) -> Result<Step, Fault> {
        let (_, fields) = call.args[0].as_struct().ok_or(WRONG_TAG)?;
        let [ca_val, cert_val, key_val, alpn_val] = fields else {
            return Err(WRONG_TAG);
        };
        let ca_file = ca_val.as_str().ok_or(WRONG_TAG)?;
        let cert_file = cert_val.as_str().ok_or(WRONG_TAG)?;
        let key_file = key_val.as_str().ok_or(WRONG_TAG)?;
        let alpn_list = alpn_val.as_list().ok_or(WRONG_TAG)?;

        let mut wire_len = 0usize;
        let mut alpn = Vec::new();
        alpn.try_reserve_exact(alpn_list.len()).map_err(|_| HEAP)?;
        for item in alpn_list.iter() {
            let name = item.as_str().ok_or(WRONG_TAG)?;
            if name.is_empty() || name.len() > 255 {
                return Ok(Step::Fail(
                    "argument",
                    "network: an ALPN protocol name is 1 to 255 bytes",
                ));
            }
            wire_len = wire_len.saturating_add(1).saturating_add(name.len());
            if wire_len > 65_535 {
                return Ok(Step::Fail(
                    "argument",
                    "network: the ALPN protocols take more than 65535 bytes",
                ));
            }
            alpn.push(try_copy_str(name)?);
        }
        if ca_file.contains('\0') || cert_file.contains('\0') || key_file.contains('\0') {
            return Ok(Step::Fail("argument", "network: path cannot contain NUL"));
        }
        if cert_file.is_empty() != key_file.is_empty() {
            return Ok(Step::Fail(
                "argument",
                "network: cert_file and key_file go together",
            ));
        }

        let options = TlsClientOptions {
            ca_file,
            cert_file,
            key_file,
            alpn: &alpn,
        };
        if let Err(error) = tls.check_client(&options) {
            return Ok(Step::System(
                "network: TLS client setup failed",
                error,
                None,
            ));
        }

        self.net.reap_contexts();
        if self.net.context_releases.is_none() {
            self.net.context_releases = Some(ResourceReleases::try_new().map_err(|_| HEAP)?);
        }
        self.net.contexts.try_reserve(1).map_err(|_| HEAP)?;
        let id = self.net.last_context_id.checked_add(1).ok_or(INTERNAL)?;
        let key = ResourceKey {
            index: 0,
            generation: id,
        };
        let releases = self.net.context_releases.as_ref().ok_or(INTERNAL)?;
        let handle = Value::try_resource(key, TLS_CONTEXT, releases).map_err(|_| HEAP)?;
        let context = TlsContext {
            id,
            ca_file: try_copy_str(ca_file)?,
            cert_file: try_copy_str(cert_file)?,
            key_file: try_copy_str(key_file)?,
            alpn,
        };
        self.net.last_context_id = id;
        self.net.contexts.push(context);
        Ok(Step::Ok(handle))
    }

    pub(super) fn tls_connect(
        &mut self,
        tls: &dyn Tls,
        call: &Call<'_>,
        wait: Option<NetWait>,
    ) -> Result<Step, Fault> {
        let name = call.args[0].as_str().ok_or(WRONG_TAG)?;
        let number = call.int(1)?;
        let deadline = match call.deadline(3, &wait)? {
            Ok(deadline) => deadline,
            Err(step) => return Ok(step),
        };
        let Some(port) = u16::try_from(number).ok().filter(|&p| p > 0) else {
            return Ok(Step::Fail("argument", "network: port must be 1..65535"));
        };
        let ctx_arg = &call.args[2];
        let ctx_key = ctx_arg
            .resource_key()
            .filter(|_| ctx_arg.resource_name() == Some(TLS_CONTEXT))
            .ok_or(WRONG_TAG)?;
        if name.contains('\0') {
            return Ok(Step::Fail("argument", "network: host cannot contain NUL"));
        }
        if name.is_empty() {
            let error = NetError {
                kind: NetErrorKind::Failed,
                code: Some(22),
                text: "Invalid argument".into(),
            };
            return Ok(Step::System(
                NO_HOST,
                error,
                Some((call.args[0].clone(), number)),
            ));
        }
        let id = match &wait {
            Some(wait) => wait.socket,
            None => {
                let id = self.net.next_id()?;
                self.net.insert(id, call.task);
                id
            }
        };
        let context = self.net.find_context(ctx_key.generation).ok_or(INTERNAL)?;
        let opened = tls.connect(id, name, port, &context.options());
        self.finish_open(id, false, deadline, call, number, opened)
    }

    fn accept(&mut self, call: &Call<'_>, wait: Option<NetWait>) -> Result<Step, Fault> {
        let id = call.id(LISTENER)?;
        if self.net.find(id).is_none() {
            return Ok(LISTENER_CLOSED);
        }
        let deadline = match call.deadline(1, &wait)? {
            Ok(deadline) => deadline,
            Err(step) => return Ok(step),
        };
        let next = self.net.next_id()?;
        let listener = self.net.find(id).ok_or(INTERNAL)?;
        let has_turn = listener.enter(Side::Read, call.task)?;
        let parked = Ok(Step::Park(NetWait::new(id, Side::Read, deadline, has_turn)));
        if !has_turn {
            return parked;
        }
        match call.port.accept(id, next) {
            Ok(Some(peer)) => {
                self.net.insert(next, call.task);
                let socket = self.net.find(next).ok_or(INTERNAL)?;
                Ok(Step::Ok(connected(socket, &peer)?))
            }
            Ok(None) => parked,
            Err(error) => {
                self.net.close(&mut self.scheduler, id, false)?;
                Ok(Step::System("network: accept failed", error, None))
            }
        }
    }

    /// A line, or with `want` at most that many bytes.
    fn read(
        &mut self,
        call: &Call<'_>,
        wait: Option<NetWait>,
        want: Option<usize>,
        timeout: usize,
    ) -> Result<Step, Fault> {
        let deadline = match call.deadline(timeout, &wait)? {
            Ok(deadline) => deadline,
            Err(step) => return Ok(step),
        };
        let id = call.id(SOCKET)?;
        let Some(socket) = self.net.find(id) else {
            return Ok(SOCKET_CLOSED);
        };
        let has_turn = socket.enter(Side::Read, call.task)?;
        let parked = Ok(Step::Park(NetWait::new(id, Side::Read, deadline, has_turn)));
        if !has_turn {
            return parked;
        }
        while !socket.input.ready(want) {
            if !socket.input.fill(call.port, id, want)? {
                return parked;
            }
        }
        match want {
            Some(count) => Ok(socket.input.take_bytes(count)?),
            None => Ok(socket.input.take_line()?),
        }
    }

    /// `buffered` is `TCP.write`, which waits only over the limit of the write
    /// buffer. A send goes straight out, or behind what the buffer holds.
    fn write(
        &mut self,
        call: &Call<'_>,
        wait: Option<NetWait>,
        buffered: bool,
    ) -> Result<Step, Fault> {
        let deadline = match call.deadline(2, &wait)? {
            Ok(deadline) => deadline,
            Err(step) => return Ok(step),
        };
        let id = call.id(SOCKET)?;
        let Some(socket) = self.net.find(id) else {
            return Ok(SOCKET_CLOSED);
        };
        let has_turn = socket.enter(Side::Write, call.task)?;
        let mut parked = NetWait::new(id, Side::Write, deadline, has_turn);
        if !has_turn {
            return Ok(Step::Park(parked));
        }
        // First what is out by now, so that new bytes do not hold back a flush.
        socket.pump_out(call.port, &mut self.scheduler)?;
        if let Some(error) = &socket.out_error {
            return Ok(Step::System(WRITE_FAILED, copy(error)?, None));
        }
        let bytes = content(&call.args[1]).ok_or(WRONG_TAG)?;
        if buffered || !socket.out.is_empty() {
            socket.buffer(bytes)?;
            socket.pump_out(call.port, &mut self.scheduler)?;
            let limit = if buffered { socket.out_limit } else { 0 };
            if buffered && socket.unsent() <= limit {
                return Ok(Step::Ok(Value::void()));
            }
            return Ok(socket.flush(call.task, deadline, limit / 2)?);
        }
        let mut sent = wait.and_then(|wait| wait.sending).map_or(0, |(_, n)| n);
        match push(call.port, id, bytes, &mut sent) {
            Ok(true) => Ok(Step::Ok(Value::void())),
            Ok(false) => {
                parked.sending = Some((call.args[1].clone(), sent));
                Ok(Step::Park(parked))
            }
            Err(error) => Ok(Step::System(WRITE_FAILED, error, None)),
        }
    }
}

fn connected(socket: &mut Socket, peer: &Endpoint) -> Result<Value, Code> {
    socket.peer = Some((text(&peer.address)?, peer.port));
    handle(SOCKET, socket.id, 0)
}

#[allow(clippy::disallowed_methods, reason = "room reserved before the copy")]
fn try_copy_str(s: &str) -> Result<String, Code> {
    let mut out = String::new();
    out.try_reserve_exact(s.len()).map_err(|_| HEAP)?;
    out.push_str(s);
    Ok(out)
}

pub(super) struct Call<'c> {
    pub(super) task: TaskKey,
    pub(super) port: &'c dyn Net,
    now_ms: u64,
    pub(super) args: &'c [Value; 4],
    arity: usize,
}

impl Call<'_> {
    pub(super) fn int(&self, index: usize) -> Result<i64, Fault> {
        self.args
            .get(index)
            .and_then(Value::as_int)
            .ok_or(WRONG_TAG)
    }

    pub(super) fn id(&self, name: &str) -> Result<u64, Fault> {
        let handle = &self.args[0];
        let key = handle.resource_key().ok_or(WRONG_TAG)?;
        if handle.resource_name() != Some(name) {
            return Err(WRONG_TAG);
        }
        Ok(key.generation)
    }

    /// When the timeout of argument `index` ends, set by the first run of the
    /// call; no limit when the call has no such argument.
    pub(super) fn deadline(
        &self,
        index: usize,
        wait: &Option<NetWait>,
    ) -> Result<Result<Option<u64>, Step>, Fault> {
        if let Some(wait) = wait {
            return Ok(Ok(wait.deadline_ms));
        }
        if index >= self.arity {
            return Ok(Ok(None));
        }
        let timeout = self.int(index)?;
        Ok(if timeout <= 0 {
            Err(Step::Fail(
                "argument",
                "network: timeout must be positive milliseconds",
            ))
        } else {
            Ok(Some(timer_deadline(self.now_ms, timeout.unsigned_abs())))
        })
    }
}

#[cfg(all(test, feature = "http"))]
mod tests {
    use super::*;
    use micro_testkit::FakeNet;

    #[test]
    fn idle_expiry_releases_the_read_queue_without_closing() -> Result<(), Code> {
        for slow_probe in [false, true] {
            let port = FakeNet::with_pending_probe();
            let mut host = micro_testkit::FakeHost::default();
            let mut vm = Vm::load(include_bytes!(
                "../../../../../fixtures/net/http_client.agcb"
            ))
            .map_err(|_| INTERNAL)?;
            vm.set_net(&port);
            assert!(matches!(port.listen(1, "localhost", 8000), Ok(Some(_))));
            assert!(matches!(
                Net::connect(&port, 2, "localhost", 8000),
                Ok(None)
            ));
            assert!(matches!(
                Net::connect(&port, 2, "localhost", 8000),
                Ok(Some(_))
            ));
            let task = vm.scheduler.active_key()?;
            vm.net.insert(2, task);
            vm.grow(2).map_err(|fault| fault.code)?;
            *vm.register_mut(0, 0).map_err(|fault| fault.code)? = handle(SOCKET, 2, 0)?;
            *vm.register_mut(0, 1).map_err(|fault| fault.code)? = Value::int(1);
            let mut turn = Turn {
                budget: 100,
                used: 0,
            };
            if slow_probe {
                let step =
                    vm.http_builtin(&host, micro_builtins::http::Http::Idle, 0, 2, &mut turn);
                assert!(matches!(step, Ok(Flow::Park)));
                assert!(matches!(port.accept(1, 3), Ok(Some(_))));
                assert!(matches!(port.write(3, b"x"), Ok(None)));
            } else {
                assert!(vm.net.find(2).ok_or(INTERNAL)?.enter(Side::Read, task)?);
                vm.scheduler.task(task)?.net = Some(NetWait::new(2, Side::Read, Some(1), false));
            }
            host.wait_for(Some(2_000_000));
            let step = vm.http_builtin(&host, micro_builtins::http::Http::Idle, 0, 2, &mut turn);
            assert!(matches!(step, Ok(Flow::Next)));
            let socket = vm.net.find(2);
            assert!(socket.is_some(), "idle expiry closed the socket");
            assert!(socket.ok_or(INTERNAL)?.queue(Side::Read).is_empty());
            let (ok, value) = vm
                .state
                .registers
                .first()
                .and_then(Value::as_result)
                .ok_or(INTERNAL)?;
            assert_eq!(ok, slow_probe);
            if slow_probe {
                assert_eq!(value.as_bool(), Some(false), "pending input approved reuse");
                let mut byte = [0];
                assert_eq!(port.read(2, &mut byte), Ok(Some(1)));
                assert_eq!(&byte, b"x");
            }
        }
        Ok(())
    }

    #[test]
    fn half_close_waits_for_the_write_acknowledgement() -> Result<(), Code> {
        let port = FakeNet::default();
        assert!(matches!(port.listen(1, "localhost", 8000), Ok(Some(_))));
        assert!(matches!(
            Net::connect(&port, 2, "localhost", 8000),
            Ok(None)
        ));
        assert!(matches!(
            Net::connect(&port, 2, "localhost", 8000),
            Ok(Some(_))
        ));
        assert!(matches!(port.accept(1, 3), Ok(Some(_))));
        let mut net = Network::default();
        net.insert(
            2,
            TaskKey {
                index: 0,
                generation: 0,
            },
        );
        let socket = net.find(2).ok_or(INTERNAL)?;
        socket.buffer(b"last")?;
        socket.pump(&port);
        socket.request_half_close(&port);
        assert!(matches!(port.read(3, &mut [0; 4]), Ok(Some(4))));
        assert!(matches!(port.read(3, &mut [0; 4]), Ok(None)));
        socket.pump(&port);
        assert!(matches!(port.read(3, &mut [0; 4]), Ok(Some(0))));
        Ok(())
    }
}
