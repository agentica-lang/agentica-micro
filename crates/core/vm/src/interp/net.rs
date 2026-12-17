use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use micro_builtins::{Outcome, Tcp};
use micro_diag::Code;
use micro_ports::{Endpoint, Host, Net, NetError, NetErrorKind};
use micro_value::{Map, ResourceKey, TaskKey, Value};

use super::object::Sink;
use super::task::{Scheduler, timer_deadline, timer_now_ms};
use super::{Fault, Flow, INTERNAL, Turn, Vm, WRONG_TAG};

const HEAP: Code = Code::RuntimeHeapLimit;
const NO_HOST: &str = "network: host not found";
const SOCKET: &str = "TCP.Socket";
const LISTENER: &str = "TCP.Listener";
/// The longest line, and the most bytes of one call.
const LIMIT: usize = 1_048_576;
const READ_AHEAD: usize = 4096;
const READ_MOST: usize = 65_536;

const SOCKET_CLOSED: Step = Step::Fail("net.closed", "network: socket is closed");
const LISTENER_CLOSED: Step = Step::Fail("net.closed", "network: listener is closed");
const TIMED_OUT: Step = Step::Fail("net.timeout", "network: operation timed out");

/// What a task waits for on a socket. The first task of `Read` and of `Write`
/// does its operation and the others wait for their turn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Read,
    Write,
}

/// A parked call, which runs again when its task wakes.
pub(super) struct NetWait {
    socket: u64,
    side: Side,
    deadline_ms: Option<u64>,
    /// Whether its operation is under way, or it waits for its turn.
    has_turn: bool,
    expired: bool,
    /// The text or the bytes of a send, and how many of them are out.
    sending: Option<(Value, usize)>,
}

enum End {
    Eof,
    Failed(NetError),
}

#[derive(Default)]
struct Input {
    data: Vec<u8>,
    start: usize,
    /// The bytes after `start` that hold no line feed.
    scanned: usize,
    end: Option<End>,
}

impl Input {
    fn pending(&self) -> &[u8] {
        self.data.get(self.start..).unwrap_or_default()
    }

    /// Reads once. `false` when nothing has come.
    fn fill(&mut self, port: &dyn Net, id: u64, want: Option<usize>) -> Result<bool, Code> {
        self.data.drain(..self.start);
        self.start = 0;
        let have = self.data.len();
        let room = want
            .map_or(0, |n| n.saturating_sub(have))
            .clamp(READ_AHEAD, READ_MOST);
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

    fn consume(&mut self, count: usize) {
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
            return Step::read_failed(error);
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
                Some(End::Failed(error)) => return Step::read_failed(error),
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

struct Socket {
    id: u64,
    /// The task whose end closes the socket.
    owner: TaskKey,
    peer: Option<(Value, u16)>,
    input: Input,
    /// The rest of a cancelled send, which keeps the turn to write.
    rest: Option<(Value, usize)>,
    queues: [Vec<TaskKey>; 2],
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
    fn enter(&mut self, side: Side, task: TaskKey) -> Result<bool, Code> {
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
        keep: Option<Side>,
    ) -> Result<(), Code> {
        for side in [Side::Read, Side::Write] {
            if keep == Some(side) {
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

    /// Goes on with the rest of a cancelled send. Its errors have no reader.
    fn pump(&mut self, port: &dyn Net) {
        if let Some((value, sent)) = &mut self.rest
            && !matches!(push(port, self.id, value, sent), Ok(false))
        {
            self.rest = None;
        }
    }
}

#[derive(Default)]
pub(super) struct Network<'a> {
    port: Option<&'a dyn Net>,
    /// In the order of their ids.
    sockets: Vec<Socket>,
    last_id: u64,
}

impl<'a> Network<'a> {
    pub(super) fn present(&self) -> bool {
        self.port.is_some()
    }

    fn find(&mut self, id: u64) -> Option<&mut Socket> {
        let at = self.sockets.binary_search_by_key(&id, |s| s.id).ok()?;
        self.sockets.get_mut(at)
    }

    /// Whether the time of `wait` is up. A task that gets its turn after its
    /// deadline does not start; the close of a socket in time goes first.
    fn is_late(&mut self, wait: &NetWait, now_ms: u64) -> bool {
        wait.expired
            || !wait.has_turn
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
            queues: Default::default(),
        });
    }

    fn close(&mut self, scheduler: &mut Scheduler, id: u64) -> Result<(), Code> {
        let Ok(at) = self.sockets.binary_search_by_key(&id, |s| s.id) else {
            return Ok(());
        };
        let socket = self.sockets.remove(at);
        if let Some(port) = self.port {
            port.close(id);
        }
        for task in socket.queues.iter().flatten() {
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
            .rfind(|s| s.owner == owner)
            .map(|s| s.id)
        {
            self.close(scheduler, id)?;
        }
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        while let Some((port, socket)) = self.port.zip(self.sockets.pop()) {
            port.close(socket.id);
        }
    }

    /// Wakes the tasks of every socket with news.
    pub(super) fn poll(&mut self, scheduler: &mut Scheduler) -> Result<(), Code> {
        let Some(port) = self.port.filter(|_| !self.sockets.is_empty()) else {
            return Ok(());
        };
        while let Some(id) = port.ready() {
            let Some(socket) = self.find(id) else {
                continue;
            };
            socket.pump(port);
            let [read, write] = &socket.queues;
            for task in read.first().into_iter().chain(write.first()) {
                scheduler.wake(*task)?;
            }
        }
        Ok(())
    }

    /// Whether a socket can have news that the run waits for.
    pub(super) fn waiting(&self) -> bool {
        self.sockets
            .iter()
            .any(|s| s.rest.is_some() || s.queues.iter().any(|q| !q.is_empty()))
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
        let Some(socket) = self.find(wait.socket) else {
            return Ok(());
        };
        if socket.owner != task && wait.sending.is_some() {
            socket.rest = wait.sending;
            // The task may have taken the news without running since.
            if let Some(port) = port {
                socket.pump(port);
            }
        }
        socket.leave(scheduler, task, None)
    }
}

impl NetWait {
    fn new(socket: u64, side: Side, deadline_ms: Option<u64>, has_turn: bool) -> Self {
        Self {
            socket,
            side,
            deadline_ms,
            has_turn,
            expired: false,
            sending: None,
        }
    }

    pub(super) fn expire(&mut self) {
        self.expired = true;
    }
}

/// How one run of a call ends.
enum Step {
    Done(Value),
    Ok(Value),
    Text(Outcome),
    TooLong,
    Fail(&'static str, &'static str),
    /// A system error under this first line, and the host and port of an open.
    System(&'static str, NetError, Option<(Value, i64)>),
    Park(NetWait),
}

impl Step {
    /// The error stays with the socket for the next read, so this is a copy.
    #[allow(clippy::disallowed_methods, reason = "room reserved before the copy")]
    fn read_failed(error: &NetError) -> Result<Self, Code> {
        let mut text = String::new();
        text.try_reserve_exact(error.text.len()).map_err(|_| HEAP)?;
        text.push_str(&error.text);
        let error = NetError {
            text: text.into(),
            ..*error
        };
        Ok(Step::System("could not read from the stream", error, None))
    }
}

fn content(value: &Value) -> Option<&[u8]> {
    value.as_str().map(str::as_bytes).or(value.as_bytes())
}

/// Sends from `sent` on. `false` when the system takes no more for now.
fn push(port: &dyn Net, id: u64, value: &Value, sent: &mut usize) -> Result<bool, NetError> {
    let bytes = content(value).unwrap_or_default();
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
        let task = self.scheduler.active_key()?;
        let port = self.net.port.ok_or(INTERNAL)?;
        let wait = self.scheduler.task(task)?.net.take();
        let window = self
            .state
            .registers
            .get(start..start.saturating_add(arity))
            .ok_or(INTERNAL)?;
        let args: [Value; 3] =
            core::array::from_fn(|n| window.get(n).cloned().unwrap_or(Value::void()));
        if wait.is_none() && matches!(op, Tcp::Send | Tcp::SendBytes) {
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
        let step = match wait {
            Some(wait) if self.net.is_late(&wait, call.now_ms) => {
                // The peer may have a part of the operation under way.
                if wait.has_turn && op != Tcp::Accept {
                    self.net.close(&mut self.scheduler, wait.socket)?;
                }
                TIMED_OUT
            }
            wait => self.tcp_step(op, &call, wait)?,
        };
        let parked = match &step {
            Step::Park(wait) => Some((wait.socket, wait.side)),
            _ => None,
        };
        if let Some(id) = parked.map(|(id, _)| id).or(id)
            && let Some(socket) = self.net.find(id)
        {
            socket.leave(&mut self.scheduler, task, parked.map(|(_, side)| side))?;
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
                self.net.close(&mut self.scheduler, id.ok_or(INTERNAL)?)?;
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
            Tcp::SendBytes if args[1].as_bytes().ok_or(WRONG_TAG)?.len() > LIMIT => Ok(Step::Fail(
                "argument",
                "network: bytes exceed 1048576 per call",
            )),
            Tcp::Send | Tcp::SendBytes => self.send(call, wait),
            Tcp::Close | Tcp::CloseListener => {
                let name = if op == Tcp::Close { SOCKET } else { LISTENER };
                self.net.close(&mut self.scheduler, call.id(name)?)?;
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
        let socket = self.net.find(id).ok_or(INTERNAL)?;
        match opened {
            Ok(Some(end)) if listen => Ok(Step::Ok(handle(LISTENER, id, end.port)?)),
            Ok(Some(end)) => Ok(Step::Ok(connected(socket, &end)?)),
            Ok(None) => {
                socket.enter(Side::Read, call.task)?;
                Ok(Step::Park(NetWait::new(id, Side::Read, deadline, true)))
            }
            Err(error) => {
                self.net.close(&mut self.scheduler, id)?;
                let head = match (error.kind, listen) {
                    (NetErrorKind::HostNotFound, _) => NO_HOST,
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
                self.net.close(&mut self.scheduler, id)?;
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

    fn send(&mut self, call: &Call<'_>, wait: Option<NetWait>) -> Result<Step, Fault> {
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
        let mut sent = wait.and_then(|wait| wait.sending).map_or(0, |(_, n)| n);
        match push(call.port, id, &call.args[1], &mut sent) {
            Ok(true) => Ok(Step::Ok(Value::void())),
            Ok(false) => {
                parked.sending = Some((call.args[1].clone(), sent));
                Ok(Step::Park(parked))
            }
            Err(error) => Ok(Step::System("could not write to the stream", error, None)),
        }
    }
}

fn connected(socket: &mut Socket, peer: &Endpoint) -> Result<Value, Code> {
    socket.peer = Some((text(&peer.address)?, peer.port));
    handle(SOCKET, socket.id, 0)
}

struct Call<'c> {
    task: TaskKey,
    port: &'c dyn Net,
    now_ms: u64,
    args: &'c [Value; 3],
    arity: usize,
}

impl Call<'_> {
    fn int(&self, index: usize) -> Result<i64, Fault> {
        self.args
            .get(index)
            .and_then(Value::as_int)
            .ok_or(WRONG_TAG)
    }

    fn id(&self, name: &str) -> Result<u64, Fault> {
        let handle = &self.args[0];
        let key = handle.resource_key().ok_or(WRONG_TAG)?;
        if handle.resource_name() != Some(name) {
            return Err(WRONG_TAG);
        }
        Ok(key.generation)
    }

    /// When the timeout of argument `index` ends, set by the first run of the
    /// call; no limit when the call has no such argument.
    fn deadline(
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
