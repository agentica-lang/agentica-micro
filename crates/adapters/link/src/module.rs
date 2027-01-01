//! The `Link` host module of one VM (`boards/link/link.agc`): its peers, and
//! the answers of their calls as the program sees them.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt::{self, Write};

use micro_ports::{
    HostCall, HostCancel, HostFunction, HostNode, HostRegistry, HostRelease, HostReturn, HostTree,
    HostType, HostValue,
};
use micro_vm::{Code, Diagnostic, Exit, Vm};

use crate::{Answer, Calls, End, Halt, Line, MAX_REASON, Received, Sent};

/// The most room that a program can ask for, each way. Making a pipe writes
/// all of it, so a larger one could take the memory of the whole machine.
pub const MAX_ROOM: usize = 16 << 20;

const PEER: &str = "Link.Peer";
/// The peer that started this VM.
const PARENT: u64 = 0;
/// Other modules of a target count their tickets from 0.
const FIRST_TICKET: u64 = 1 << 63;

const ARGUMENTS: &str = "unexpected arguments";
const NO_MEMORY: &str = "out of memory";

type Call = Result<HostCall, &'static str>;

/// The cores of a target, as one VM sees them.
pub trait Machine {
    type Line: Line;

    /// How many VMs can run at the same time.
    fn cores(&self) -> usize;

    /// Starts another VM with the same program and `args` for its
    /// `System.args`, on a pipe with `room` bytes each way (1 to `MAX_ROOM`;
    /// a target may refuse a smaller one). The `args` are of this VM's heap.
    fn start(&self, args: Vec<String>, room: usize) -> Result<Self::Line, &'static str>;
}

/// The peers of one VM. When it drops, each peer that was not told how this VM
/// ended hears that it crashed, so it covers a panic, a file that does not
/// load and an early return. Keep it outside of what can fail.
pub struct Links<M: Machine> {
    state: RefCell<State<M::Line>>,
    machine: M,
}

struct State<L: Line> {
    parent: Option<Peer<L>>,
    children: Vec<Peer<L>>,
    now_ns: u64,
    next_id: u64,
    next_ticket: u64,
}

struct Peer<L: Line> {
    id: u64,
    room: usize,
    calls: Calls<L>,
}

impl<L: Line> Drop for Peer<L> {
    fn drop(&mut self) {
        let reason = "the other VM failed inside";
        self.calls.leave(End::Crashed, reason);
    }
}

type Handler<'a> = dyn Fn(Vec<HostValue>) -> Call + 'a;
type Room<'a> = dyn Fn(&[HostValue]) -> usize + 'a;

/// What the functions of the module do, and its hooks.
pub struct Functions<'a> {
    calls: [Box<Handler<'a>>; 6],
    cancel: Box<dyn Fn(HostCancel) + 'a>,
    room: Box<Room<'a>>,
}

impl Functions<'_> {
    pub fn table(&self) -> [HostFunction<'_>; 6] {
        static START: [HostType; 2] = [HostType::List(&HostType::String), HostType::Int];
        static SEND: [HostType; 3] = [HostType::Resource(PEER), HostType::Message, HostType::Int];
        static RECV: [HostType; 2] = [HostType::Resource(PEER), HostType::Int];
        static ONE: [HostType; 1] = [HostType::Resource(PEER)];
        static SOME_PEER: HostType = HostType::Resource(PEER);
        let [cores, start, parent, send, recv, close] = self.calls.each_ref().map(|call| &**call);
        let value = HostReturn::Value;
        let some_peer = HostReturn::Result(SOME_PEER);
        let parent_type = value(HostType::Optional(&SOME_PEER));
        let sent = value(HostType::Result(&HostType::Void));
        let received = value(HostType::Result(&HostType::Message));
        [
            function("Link.cores", &[], value(HostType::Int), cores),
            function("Link.start", &START, some_peer, start),
            function("Link.parent", &[], parent_type, parent),
            function("Link.send", &SEND, sent, send),
            function("Link.recv", &RECV, received, recv),
            function("Link.close", &ONE, value(HostType::Void), close),
        ]
    }

    /// `table`, or one with more modules in it, with the hooks.
    pub fn registry<'a>(&'a self, table: &'a [HostFunction<'a>]) -> HostRegistry<'a> {
        HostRegistry::new(table)
            .on_cancel(&*self.cancel)
            .max_message(&*self.room)
    }
}

/// Room for the largest answer. Taken before a message is, so that a message
/// is not lost for want of it.
fn room_for_answer() -> Result<HostTree, &'static str> {
    HostTree::try_with_capacity(8).map_err(|_| NO_MEMORY)
}

fn filled(
    mut tree: HostTree,
    nodes: impl IntoIterator<Item = HostNode>,
) -> Result<HostValue, &'static str> {
    for node in nodes {
        tree.try_push(node).map_err(|_| NO_MEMORY)?;
    }
    Ok(HostValue::Compound(tree))
}

fn failure(tree: HostTree, kind: &str, message: &str) -> Result<HostValue, &'static str> {
    let text = |text: &str| {
        let mut copy = String::new();
        copy.try_reserve_exact(text.len()).map_err(|_| NO_MEMORY)?;
        copy.push_str(text);
        Ok(HostNode::Scalar(HostValue::String(copy)))
    };
    let nodes = [
        HostNode::Result(false),
        HostNode::Struct("Error"),
        text(kind)?,
        text(message)?,
        HostNode::Optional(false),
        HostNode::Map(0),
        HostNode::Optional(false),
        text("")?,
    ];
    filled(tree, nodes)
}

impl<L: Line> Peer<L> {
    fn new(id: u64, line: L) -> Self {
        let mut peer = Self {
            id,
            room: 0,
            calls: Calls::new(line),
        };
        peer.room = peer.calls.room();
        peer
    }

    fn answer(&self, tree: HostTree, answer: Answer) -> Result<HostValue, &'static str> {
        let (kind, message) = match answer {
            Answer::Sent(Sent::Done) => return filled(tree, [HostNode::Result(true)]),
            Answer::Received(Received::Message(message)) => {
                let message = HostNode::Scalar(HostValue::Message(message));
                return filled(tree, [HostNode::Result(true), message]);
            }
            Answer::Sent(Sent::TimedOut) | Answer::Received(Received::TimedOut) => {
                ("link.timeout", "link: timed out")
            }
            Answer::Sent(Sent::TooBig) => {
                ("link.too_big", "link: the message is larger than the room")
            }
            Answer::Received(Received::NoHeap) => {
                ("link.no_heap", "link: no memory for the message")
            }
            Answer::Sent(Sent::Over(end)) | Answer::Received(Received::Over(end)) => match end {
                End::Closed => ("link.closed", "link: closed"),
                End::Ended => ("link.ended", "link: the other VM ended"),
                End::Crashed => {
                    let reason = self.calls.reason().map_err(|_| NO_MEMORY)?;
                    return failure(tree, "link.crashed", &reason);
                }
            },
        };
        failure(tree, kind, message)
    }
}

impl<M: Machine> Links<M> {
    /// The module of a VM. `parent` is its end of the pipe to the VM that
    /// started it, `None` for the first one.
    pub fn new(machine: M, parent: Option<M::Line>) -> Self {
        let parent = parent.map(|line| Peer::new(PARENT, line));
        Self {
            state: RefCell::new(State {
                parent,
                children: Vec::new(),
                now_ns: 0,
                next_id: PARENT.saturating_add(1),
                next_ticket: FIRST_TICKET,
            }),
            machine,
        }
    }

    pub fn machine(&self) -> &M {
        &self.machine
    }

    /// Gives `body` the functions of the module and a registry that has its
    /// hooks. A target with more modules makes one registry of all.
    pub fn with_registry<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        let functions = self.functions();
        body(functions.registry(&functions.table()))
    }

    /// The same for a target that cannot keep its VM inside a call.
    pub fn functions(&self) -> Functions<'_> {
        Functions {
            calls: [
                Box::new(|_| {
                    let cores = i64::try_from(self.machine.cores()).unwrap_or(i64::MAX);
                    Ok(HostCall::Done(HostValue::Int(cores)))
                }),
                Box::new(|args| self.start(args)),
                Box::new(|_| self.parent()),
                Box::new(|args| self.send(args)),
                Box::new(|args| self.recv(&args)),
                Box::new(|args| self.close(&args)),
            ],
            cancel: Box::new(|cancel| self.state.borrow_mut().cancel(cancel)),
            room: Box::new(|args| self.room(args)),
        }
    }

    fn start(&self, args: Vec<HostValue>) -> Call {
        let mut args = args.into_iter();
        let (Some(HostValue::Compound(list)), Some(HostValue::Int(room))) =
            (args.next(), args.next())
        else {
            return Err(ARGUMENTS);
        };
        let room = usize::try_from(room)
            .ok()
            .filter(|room| (1..=MAX_ROOM).contains(room))
            .ok_or("the room must be 1 byte to 16 MiB")?;
        let nodes = list.into_nodes();
        let mut texts = Vec::new();
        texts
            .try_reserve_exact(nodes.len())
            .map_err(|_| NO_MEMORY)?;
        texts.extend(nodes.into_iter().filter_map(|node| match node {
            HostNode::Scalar(HostValue::String(text)) => Some(text),
            _ => None,
        }));
        let mut state = self.state.borrow_mut();
        state.children.try_reserve(1).map_err(|_| NO_MEMORY)?;
        let line = self.machine.start(texts, room)?;
        let id = state.next_id;
        state.next_id = id.saturating_add(1);
        state.children.push(Peer::new(id, line));
        Ok(HostCall::Done(HostValue::Resource(id)))
    }

    fn parent(&self) -> Call {
        let known = self.state.borrow_mut().peer(PARENT).is_ok();
        let peer = known.then_some(HostNode::Scalar(HostValue::Resource(PARENT)));
        let nodes = [HostNode::Optional(known)].into_iter().chain(peer);
        filled(room_for_answer()?, nodes).map(HostCall::Done)
    }

    fn send(&self, args: Vec<HostValue>) -> Call {
        let mut args = args.into_iter();
        let (Some(HostValue::Resource(id)), Some(message), Some(HostValue::Int(ms))) =
            (args.next(), args.next(), args.next())
        else {
            return Err(ARGUMENTS);
        };
        self.call(id, ms, |calls, ticket, now, until| match message {
            HostValue::Message(message) => calls
                .send(ticket, message, now, until)
                .map(|sent| sent.map(Answer::Sent))
                .map_err(|_| NO_MEMORY),
            HostValue::MessageTooBig => Ok(Some(Answer::Sent(calls.oversized()))),
            _ => Err(ARGUMENTS),
        })
    }

    fn recv(&self, args: &[HostValue]) -> Call {
        let [HostValue::Resource(id), HostValue::Int(ms)] = args else {
            return Err(ARGUMENTS);
        };
        self.call(*id, *ms, |calls, ticket, now, until| {
            let received = calls.receive(ticket, now, until);
            received
                .map(|received| received.map(Answer::Received))
                .map_err(|_| NO_MEMORY)
        })
    }

    fn close(&self, args: &[HostValue]) -> Call {
        let [HostValue::Resource(id)] = args else {
            return Err(ARGUMENTS);
        };
        self.state.borrow_mut().peer(*id)?.calls.close();
        Ok(HostCall::Done(HostValue::Void))
    }

    /// The most bytes of a message to the peer that `args` start with.
    fn room(&self, args: &[HostValue]) -> usize {
        match args {
            [HostValue::Resource(id), ..] => {
                let mut state = self.state.borrow_mut();
                state.peer(*id).map_or(0, |peer| peer.room)
            }
            _ => 0,
        }
    }

    fn call(
        &self,
        id: u64,
        timeout_ms: i64,
        call: impl FnOnce(&mut Calls<M::Line>, u64, u64, u64) -> Result<Option<Answer>, &'static str>,
    ) -> Call {
        let timeout_ms = u64::try_from(timeout_ms).map_err(|_| "a timeout cannot be negative")?;
        let tree = room_for_answer()?;
        let mut state = self.state.borrow_mut();
        let (ticket, now) = (state.next_ticket, state.now_ns);
        state.next_ticket = ticket.saturating_add(1);
        let until = now.saturating_add(timeout_ms.saturating_mul(1_000_000));
        let peer = state.peer(id)?;
        match call(&mut peer.calls, ticket, now, until)? {
            Some(answer) => peer.answer(tree, answer).map(HostCall::Done),
            None => Ok(HostCall::Pending(ticket)),
        }
    }

    /// The time that the limit of a call starts from.
    pub fn set_now(&self, now_ns: u64) {
        self.state.borrow_mut().now_ns = now_ns;
    }

    /// After each turn: forgets what the program has read, and leaves the
    /// peers that it let go of.
    pub(crate) fn settle(&self, vm: &mut Vm<'_>, mut release: impl FnMut(HostRelease)) {
        let mut state = self.state.borrow_mut();
        for item in vm.take_releases() {
            // The first VM stays known: the program can ask for it again.
            if item.name == PEER {
                if item.id != PARENT {
                    state.children.retain(|peer| {
                        let gone = peer.id == item.id;
                        if gone {
                            peer.calls.leave(End::Closed, "");
                        }
                        !gone
                    });
                }
            } else {
                release(item);
            }
        }
        for peer in state.peers_mut() {
            peer.calls.forget(|ticket| vm.host_open(ticket));
        }
    }

    /// Completes the calls that can end now; `true` when a task woke.
    pub(crate) fn serve(&self, vm: &mut Vm<'_>, now_ns: u64) -> Result<bool, Diagnostic> {
        let mut state = self.state.borrow_mut();
        let mut woke = false;
        for peer in state.peers_mut() {
            while peer.calls.next_deadline().is_some() {
                let tree =
                    room_for_answer().map_err(|_| Diagnostic::new(Code::RuntimeHeapLimit))?;
                let Some((ticket, answer)) = peer.calls.next_done(now_ns) else {
                    break;
                };
                woke |= vm.complete_host(ticket, peer.answer(tree, answer))?;
            }
        }
        Ok(woke)
    }

    /// The first time at which a call that waits ends.
    pub(crate) fn next_deadline(&self) -> Option<u64> {
        let state = self.state.borrow();
        let deadlines = state.peers().map(|peer| peer.calls.next_deadline());
        deadlines.flatten().min()
    }

    /// Tells every peer how this VM ended, with the result of `drive`. It asks
    /// for memory that it does not check, so lift a heap limit before.
    pub fn finish(&self, vm: &Vm<'_>, result: &Result<Exit, Halt>) {
        match (result, vm.task_summary()) {
            (Ok(Exit::Failed(d)), _) => {
                let mut reason = Reason(String::with_capacity(MAX_REASON));
                let _ = vm.write_diagnostic(&mut reason, d);
                self.leave(End::Crashed, &reason.0);
            }
            (Err(Halt::Stuck), _) => self.leave(End::Crashed, "nothing could run any more"),
            (Ok(Exit::Code(_)), Some(crash)) => self.leave(End::Crashed, crash),
            _ => self.leave(End::Ended, ""),
        }
    }

    /// Tells every peer that this VM is gone, and why. The first end counts.
    pub fn leave(&self, end: End, reason: &str) {
        for peer in self.state.borrow().peers() {
            peer.calls.leave(end, reason);
        }
    }
}

struct Reason(String);

impl Write for Reason {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = MAX_REASON.saturating_sub(self.0.len());
        let end = text.floor_char_boundary(room.min(text.len()));
        self.0.push_str(text.get(..end).unwrap_or_default());
        if end < text.len() {
            return Err(fmt::Error);
        }
        Ok(())
    }
}

fn function<'a>(
    key: &'a str,
    params: &'a [HostType],
    returns: HostReturn,
    call: &'a dyn Fn(Vec<HostValue>) -> Call,
) -> HostFunction<'a> {
    HostFunction {
        key,
        params,
        returns,
        call,
    }
}

impl<L: Line> State<L> {
    fn peers(&self) -> impl Iterator<Item = &Peer<L>> {
        self.parent.iter().chain(&self.children)
    }

    fn peers_mut(&mut self) -> impl Iterator<Item = &mut Peer<L>> {
        self.parent.iter_mut().chain(&mut self.children)
    }

    fn peer(&mut self, id: u64) -> Result<&mut Peer<L>, &'static str> {
        self.peers_mut()
            .find(|peer| peer.id == id)
            .ok_or("no such peer")
    }

    fn cancel(&mut self, cancel: HostCancel) {
        let mut message = match cancel.outcome {
            Some(Ok(HostValue::Compound(tree))) => tree.into_nodes().pop(),
            _ => None,
        };
        for peer in self.peers_mut() {
            if peer.calls.knows(cancel.ticket) {
                let unread = match message.take() {
                    Some(HostNode::Scalar(HostValue::Message(message))) => Some(message),
                    _ => None,
                };
                peer.calls.cancel(cancel.ticket, unread);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/fake/mod.rs"]
mod fake;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use micro_testkit::FakeHost;
    use micro_vm::{Run, Status, TURN_STEPS};

    use super::{FIRST_TICKET, Links, Machine, PARENT, RefCell, String, Vec, Vm, fake::FakeLine};

    struct OneCore(RefCell<Option<FakeLine>>);

    impl Machine for OneCore {
        type Line = FakeLine;

        fn cores(&self) -> usize {
            1
        }

        fn start(&self, _: Vec<String>, _: usize) -> Result<FakeLine, &'static str> {
            self.0.take().ok_or("no more cores")
        }
    }

    #[test]
    fn a_read_message_stops_holding_its_ticket() {
        let ([first, second], _) = FakeLine::pair(1024);
        let parent = Links::new(OneCore(RefCell::new(Some(first))), None);
        let child = Links::new(OneCore(RefCell::new(None)), Some(second));
        let bytes = include_bytes!("../../../../fixtures/link/limits.agcb");
        child.with_registry(|registry| {
            let mut vm = Vm::load_with_registry(bytes, registry).unwrap();
            let mut host = FakeHost::new();
            assert!(matches!(vm.run(&mut host, TURN_STEPS), Status::Waiting(_)));

            parent.with_registry(|registry| {
                let mut vm = Vm::load_with_registry(bytes, registry).unwrap();
                assert!(matches!(
                    vm.run(&mut FakeHost::new(), TURN_STEPS),
                    Status::Waiting(_)
                ));
            });
            assert!(child.serve(&mut vm, 0).unwrap());
            let knows = || {
                child
                    .state
                    .borrow_mut()
                    .peer(PARENT)
                    .unwrap()
                    .calls
                    .knows(FIRST_TICKET)
            };
            assert!(knows());

            vm.run(&mut host, TURN_STEPS);
            assert!(!vm.host_open(FIRST_TICKET));
            child.settle(&mut vm, |_| {});
            assert!(!knows());
        });
    }
}
