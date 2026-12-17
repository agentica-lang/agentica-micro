//! The sends and receives of one VM on its end of a pipe, with those that
//! wait. A call is known by the ticket that its VM picks, never one twice.

use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{End, Line, MAX_REASON, Next, Put};

#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    Done,
    /// Nothing of the message went out.
    TimedOut,
    /// The message is larger than the room of the pipe.
    TooBig,
    Over(End),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    Message(Vec<u8>),
    /// Nothing was taken.
    TimedOut,
    /// The heap of this VM has no room for the message, which stays the next.
    NoHeap,
    Over(End),
}

/// How a call that waited ends.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Sent(Sent),
    Received(Received),
}

struct Waiting<T> {
    ticket: u64,
    until_ns: u64,
    /// It was the first one and tried, so it has a last try at its time.
    tried: bool,
    what: T,
}

/// Takes out a call whose time ended before it had a turn. These go before the
/// first one tries, so none gets its turn after its time.
fn late<T>(calls: &mut Vec<Waiting<T>>, now_ns: u64) -> Option<u64> {
    let late = |call: &Waiting<T>| !call.tried && call.until_ns <= now_ns;
    let index = calls.iter().position(late)?;
    Some(calls.remove(index).ticket)
}

fn try_send<L: Line>(line: &L, message: &[u8]) -> Option<Sent> {
    match line.change(|pipe, side| pipe.put(side, message)) {
        Put::Done => Some(Sent::Done),
        Put::Full => None,
        Put::TooBig => Some(Sent::TooBig),
        Put::Over(end) => Some(Sent::Over(end)),
    }
}

/// One VM's end of a pipe. Sends go out in the order they came, and
/// receives take in the order they came: only the first one tries, and a later
/// one waits even if it could end now. The VM calls `next_done` until it gives
/// `None` after news, when `next_deadline` has passed, and after a `cancel` or
/// a `close` of its own.
pub struct Calls<L> {
    line: L,
    sends: Vec<Waiting<Vec<u8>>>,
    receives: Vec<Waiting<()>>,
    /// The messages taken so far, which gives each one its place.
    taken: u64,
    /// The place of a message that a receive got and its task may not have
    /// read, by its ticket.
    unread: Vec<(u64, u64)>,
    /// Messages of cancelled receives, by place.
    back: Vec<(u64, Vec<u8>)>,
}

impl<L: Line> Calls<L> {
    pub fn new(line: L) -> Self {
        Self {
            line,
            sends: Vec::new(),
            receives: Vec::new(),
            taken: 0,
            unread: Vec::new(),
            back: Vec::new(),
        }
    }

    /// Sends now, or waits as `ticket` (`None`) until `until_ns`. A time that
    /// is not after `now_ns` never waits. An error keeps no call.
    pub fn send(
        &mut self,
        ticket: u64,
        message: Vec<u8>,
        now_ns: u64,
        until_ns: u64,
    ) -> Result<Option<Sent>, TryReserveError> {
        let tried = self.sends.is_empty();
        if tried {
            if let Some(sent) = try_send(&self.line, &message) {
                return Ok(Some(sent));
            }
        } else {
            let refused = self.line.change(|pipe, side| {
                let sent = pipe
                    .send_end(side)
                    .map(Sent::Over)
                    .or_else(|| (!pipe.fits(message.len())).then_some(Sent::TooBig));
                (sent, false)
            });
            if refused.is_some() {
                return Ok(refused);
            }
        }
        if until_ns <= now_ns {
            return Ok(Some(Sent::TimedOut));
        }
        self.sends.try_reserve(1)?;
        self.sends.push(Waiting {
            ticket,
            until_ns,
            tried,
            what: message,
        });
        Ok(None)
    }

    pub(crate) fn room(&self) -> usize {
        self.line.change(|pipe, _| (pipe.room(), false))
    }

    pub(crate) fn oversized(&self) -> Sent {
        self.line
            .change(|pipe, side| (pipe.send_end(side).map_or(Sent::TooBig, Sent::Over), false))
    }

    /// Takes the next message now, or waits as `send` does.
    pub fn receive(
        &mut self,
        ticket: u64,
        now_ns: u64,
        until_ns: u64,
    ) -> Result<Option<Received>, TryReserveError> {
        let tried = self.receives.is_empty();
        if tried && let Some((received, _)) = self.try_receive() {
            return Ok(Some(received));
        }
        if until_ns <= now_ns {
            return Ok(Some(Received::TimedOut));
        }
        // A cancel must find its room, so it is taken here.
        let waiting = self.receives.len().saturating_add(1);
        self.receives.try_reserve(1)?;
        self.unread.try_reserve(waiting)?;
        self.back
            .try_reserve(waiting.saturating_add(self.unread.len()))?;
        self.receives.push(Waiting {
            ticket,
            until_ns,
            tried,
            what: (),
        });
        Ok(None)
    }

    /// The next message with its place, or why none comes.
    fn try_receive(&mut self) -> Option<(Received, u64)> {
        if !self.back.is_empty() {
            let (place, message) = self.back.remove(0);
            return Some((Received::Message(message), place));
        }
        let place = self.taken;
        let received = match self.line.change(|pipe, side| (pipe.next(side), false)) {
            Next::Empty => return None,
            Next::Over(end) => Received::Over(end),
            Next::Message(size) => {
                let mut message = Vec::new();
                if message.try_reserve_exact(size).is_err() {
                    Received::NoHeap
                } else {
                    let into = &mut message;
                    self.line.change(|pipe, side| ((), pipe.take(side, into)));
                    self.taken = place.saturating_add(1);
                    Received::Message(message)
                }
            }
        };
        Some((received, place))
    }

    /// The next waiting call that ends now: its ticket and its answer.
    pub fn next_done(&mut self, now_ns: u64) -> Option<(u64, Answer)> {
        if let Some(ticket) = late(&mut self.sends, now_ns) {
            return Some((ticket, Answer::Sent(Sent::TimedOut)));
        }
        if let Some(call) = self.sends.first_mut() {
            call.tried = true;
            let late = call.until_ns <= now_ns;
            let sent = try_send(&self.line, &call.what);
            if let Some(sent) = sent.or(late.then_some(Sent::TimedOut)) {
                let ticket = self.sends.remove(0).ticket;
                return Some((ticket, Answer::Sent(sent)));
            }
        }
        if let Some(ticket) = late(&mut self.receives, now_ns) {
            return Some((ticket, Answer::Received(Received::TimedOut)));
        }
        let call = self.receives.first_mut()?;
        call.tried = true;
        let (ticket, late) = (call.ticket, call.until_ns <= now_ns);
        let received = match self.try_receive() {
            Some((received, place)) => {
                if matches!(received, Received::Message(_)) {
                    self.unread.push((ticket, place));
                }
                received
            }
            None if late => Received::TimedOut,
            None => return None,
        };
        self.receives.remove(0);
        Some((ticket, Answer::Received(received)))
    }

    /// The first time at which a waiting call ends.
    pub fn next_deadline(&self) -> Option<u64> {
        let sends = self.sends.iter().map(|call| call.until_ns);
        let receives = self.receives.iter().map(|call| call.until_ns);
        sends.chain(receives).min()
    }

    /// Whether `ticket` waits here, or holds a message that may be unread.
    pub fn knows(&self, ticket: u64) -> bool {
        self.sends.iter().any(|call| call.ticket == ticket)
            || self.receives.iter().any(|call| call.ticket == ticket)
            || self.unread.iter().any(|(of, _)| *of == ticket)
    }

    /// The task of `ticket` is gone. A send that waited sends nothing. The
    /// message that a receive got and the task did not read goes back to its
    /// place. It asks for no memory.
    pub fn cancel(&mut self, ticket: u64, unread: Option<Vec<u8>>) {
        self.sends.retain(|call| call.ticket != ticket);
        self.receives.retain(|call| call.ticket != ticket);
        if let Some(index) = self.unread.iter().position(|(of, _)| *of == ticket) {
            let (_, place) = self.unread.swap_remove(index);
            if let Some(message) = unread {
                let at = self.back.partition_point(|(other, _)| *other < place);
                self.back.insert(at, (place, message));
            }
        }
    }

    /// Drops what is kept for the tickets that are not `open`: their tasks
    /// have read the message. Call it after each turn of the VM, or what is
    /// kept grows with every receive that waited.
    pub fn forget(&mut self, open: impl Fn(u64) -> bool) {
        self.unread.retain(|(ticket, _)| open(*ticket));
    }

    /// Sends no more: a send that waits ends with `End::Closed`. Receives go
    /// on.
    pub fn close(&self) {
        self.line.change(|pipe, side| ((), pipe.close(side)));
    }

    /// Tells the other VM that this one is gone, and why.
    pub fn leave(&self, end: End, reason: &str) {
        self.line
            .change(|pipe, side| ((), pipe.leave(side, end, reason)));
    }

    /// The words of `End::Crashed`.
    pub fn reason(&self) -> Result<String, TryReserveError> {
        let mut reason = String::new();
        reason.try_reserve_exact(MAX_REASON)?;
        let into = &mut reason;
        self.line.change(|pipe, _| (pipe.copy_reason(into), false));
        Ok(reason)
    }
}
