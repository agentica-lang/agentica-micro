//! A bounded pipe of messages each way. All its memory is taken when it is
//! made, so a message is copied in and out and no heap frees what another took.

use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Told;

/// The most bytes kept of the words of a crash.
pub const MAX_REASON: usize = 1024;

/// The length before each message.
const HEADER: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Parent,
    Child,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Parent => Self::Child,
            Self::Child => Self::Parent,
        }
    }
}

/// Why nothing more comes from a side, or goes to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Closed,
    Ended,
    /// `Pipe::copy_reason` has its words.
    Crashed,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Put {
    Done,
    /// There is no room now. Its `take` is news for this side.
    Full,
    /// It would not fit in an empty pipe: waiting does not help.
    TooBig,
    Over(End),
}

/// What a `take` finds.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// A message of this many bytes. It stays the next one until this side
    /// takes it.
    Message(usize),
    /// Nothing now. A `put` is news for this side.
    Empty,
    Over(End),
}

/// The messages that one side writes.
struct Lane {
    ring: Vec<u8>,
    start: usize,
    used: usize,
    /// The writer found no room, so a `take` is news for it.
    writer_waits: bool,
    /// The reader found nothing, so a `put` is news for it.
    reader_waits: bool,
    closed: bool,
}

impl Lane {
    fn new(room: usize) -> Result<Self, TryReserveError> {
        let size = room.saturating_add(HEADER);
        let mut ring = Vec::new();
        ring.try_reserve_exact(size)?;
        ring.resize(size, 0);
        Ok(Self {
            ring,
            start: 0,
            used: 0,
            writer_waits: false,
            reader_waits: false,
            closed: false,
        })
    }

    fn at(&self, offset: usize) -> usize {
        let at = self.start.saturating_add(offset);
        at.checked_sub(self.ring.len()).unwrap_or(at)
    }

    /// Writes after what waits. It counts only once `used` says so.
    fn write(&mut self, skip: usize, bytes: &[u8]) {
        let at = self.at(self.used.saturating_add(skip));
        let tail = self.ring.len().saturating_sub(at);
        let (first, rest) = bytes.split_at(bytes.len().min(tail));
        for (at, part) in [(at, first), (0, rest)] {
            let end = at.saturating_add(part.len());
            if let Some(slot) = self.ring.get_mut(at..end) {
                slot.copy_from_slice(part);
            }
        }
    }

    /// `size` bytes after `skip`, in the one or two parts that the ring has.
    fn read(&self, skip: usize, size: usize) -> [&[u8]; 2] {
        let tail = self.ring.get(self.at(skip)..).unwrap_or_default();
        let (first, _) = tail.split_at(size.min(tail.len()));
        let rest = size.saturating_sub(first.len());
        [first, self.ring.get(..rest).unwrap_or_default()]
    }

    fn fits(&self, size: usize) -> bool {
        u32::try_from(size).is_ok() && size.saturating_add(HEADER) <= self.ring.len()
    }

    fn front(&self) -> Option<usize> {
        let mut header = [0; HEADER];
        let [first, rest] = self.read(0, HEADER);
        for (slot, byte) in header.iter_mut().zip(first.iter().chain(rest)) {
            *slot = *byte;
        }
        let size = usize::try_from(u32::from_le_bytes(header)).ok()?;
        (self.used > 0).then_some(size)
    }
}

/// What two VMs share: a lane each way, and how each side ended. A change that
/// answers with a `bool` says whether it is news for the other side: only then
/// can a call of the other VM that waits go on.
pub struct Pipe {
    parent: Lane,
    child: Lane,
    ended: [Option<End>; 2],
    reason: String,
}

impl Pipe {
    /// A pipe that holds `room` bytes each way. A message takes 4 bytes more
    /// than its own, but one of exactly `room` bytes fits when it is empty.
    pub fn new(room: usize) -> Result<Self, TryReserveError> {
        let mut reason = String::new();
        reason.try_reserve_exact(MAX_REASON)?;
        Ok(Self {
            parent: Lane::new(room)?,
            child: Lane::new(room)?,
            ended: [None; 2],
            reason,
        })
    }

    /// The lane that `side` writes.
    fn lane(&mut self, side: Side) -> &mut Lane {
        match side {
            Side::Parent => &mut self.parent,
            Side::Child => &mut self.child,
        }
    }

    fn ended(&mut self, side: Side) -> &mut Option<End> {
        let [parent, child] = &mut self.ended;
        match side {
            Side::Parent => parent,
            Side::Child => child,
        }
    }

    /// The bytes of the largest message.
    pub fn room(&self) -> usize {
        self.parent.ring.len().saturating_sub(HEADER)
    }

    /// Whether a message of `size` bytes can ever pass.
    pub fn fits(&self, size: usize) -> bool {
        self.parent.fits(size)
    }

    pub(crate) fn send_end(&mut self, side: Side) -> Option<End> {
        (*self.ended(side.other())).or_else(|| self.lane(side).closed.then_some(End::Closed))
    }

    /// Copies a whole message in, or nothing of it.
    pub fn put(&mut self, side: Side, message: &[u8]) -> (Put, bool) {
        if let Some(end) = self.send_end(side) {
            return (Put::Over(end), false);
        }
        let lane = self.lane(side);
        let header = match u32::try_from(message.len()) {
            Ok(size) if lane.fits(message.len()) => size.to_le_bytes(),
            _ => return (Put::TooBig, false),
        };
        let size = message.len().saturating_add(HEADER);
        if size > lane.ring.len().saturating_sub(lane.used) {
            lane.writer_waits = true;
            return (Put::Full, false);
        }
        lane.write(0, &header);
        lane.write(HEADER, message);
        lane.used = lane.used.saturating_add(size);
        (Put::Done, core::mem::take(&mut lane.reader_waits))
    }

    /// What comes next for `side`. What was sent before an end comes first.
    pub fn next(&mut self, side: Side) -> Next {
        let end = *self.ended(side.other());
        let lane = self.lane(side.other());
        if let Some(size) = lane.front() {
            return Next::Message(size);
        }
        if let Some(end) = end.or(lane.closed.then_some(End::Closed)) {
            return Next::Over(end);
        }
        lane.reader_waits = true;
        Next::Empty
    }

    /// Moves the next message to the end of `into`, which has room for it
    /// already: without the room, or with no message, nothing changes.
    pub fn take(&mut self, side: Side, into: &mut Vec<u8>) -> bool {
        let lane = self.lane(side.other());
        let spare = into.capacity().saturating_sub(into.len());
        let Some(size) = lane.front().filter(|size| *size <= spare) else {
            return false;
        };
        for part in lane.read(HEADER, size) {
            into.extend_from_slice(part);
        }
        self.skip(side)
    }

    /// Drops the next message for `side`.
    pub(crate) fn skip(&mut self, side: Side) -> bool {
        let lane = self.lane(side.other());
        let Some(size) = lane.front() else {
            return false;
        };
        let all = size.saturating_add(HEADER);
        lane.start = lane.at(all);
        lane.used = lane.used.saturating_sub(all);
        core::mem::take(&mut lane.writer_waits)
    }

    /// `side` sends no more. It can still take what comes.
    pub fn close(&mut self, side: Side) -> bool {
        !core::mem::replace(&mut self.lane(side).closed, true)
    }

    /// `side` is gone, so its own way closes too. The first end counts.
    pub fn leave(&mut self, side: Side, end: End, reason: &str) -> bool {
        if self.ended(side).is_some() {
            return false;
        }
        *self.ended(side) = Some(end);
        self.lane(side).closed = true;
        if end == End::Crashed {
            let cut = reason.floor_char_boundary(MAX_REASON);
            self.reason.clear();
            self.reason.push_str(reason.get(..cut).unwrap_or_default());
        }
        true
    }

    /// Adds the words of the last crash to `into`, which has room for
    /// `MAX_REASON` bytes already.
    pub fn copy_reason(&self, into: &mut String) {
        if into.capacity().saturating_sub(into.len()) >= self.reason.len() {
            into.push_str(&self.reason);
        }
    }

    /// What `since` compares.
    pub(crate) fn mark(&mut self, side: Side) -> Mark {
        Mark {
            sent: self.lane(side).used,
            waits: self.lane(side.other()).used,
            closed: self.lane(side).closed,
            ended: self.ended(side).is_some(),
        }
    }

    /// The one thing that `side` did since `before`, with its bytes.
    pub(crate) fn since(&mut self, side: Side, before: &Mark) -> Option<(Told, [&[u8]; 2])> {
        let now = self.mark(side);
        if now.sent > before.sent {
            let size = now.sent.saturating_sub(before.sent).saturating_sub(HEADER);
            let skip = before.sent.saturating_add(HEADER);
            return Some((Told::Put, self.lane(side).read(skip, size)));
        }
        if now.waits < before.waits {
            return Some((Told::Took, [&[]; 2]));
        }
        if now.ended && !before.ended {
            let end = (*self.ended(side))?;
            let reason = if end == End::Crashed {
                &*self.reason
            } else {
                ""
            };
            return Some((Told::End(end), [reason.as_bytes(), &[]]));
        }
        (now.closed && !before.closed).then_some((Told::Close, [&[]; 2]))
    }
}

pub(crate) struct Mark {
    sent: usize,
    waits: usize,
    closed: bool,
    ended: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(pipe: &mut Pipe, side: Side) -> (Vec<u8>, bool) {
        let Next::Message(size) = pipe.next(side) else {
            panic!("no message");
        };
        let mut message = Vec::new();
        if size > 0 {
            assert!(!pipe.take(side, &mut message) && message.is_empty());
            message.reserve_exact(size);
        }
        let news = pipe.take(side, &mut message);
        assert_eq!(message.len(), size);
        (message, news)
    }

    #[test]
    fn messages_pass_whole_and_in_order_at_every_place_of_the_ring() {
        let mut pipe = Pipe::new(13).unwrap();
        let (mut sent, mut taken) = (0u8, 0u8);
        for round in 0..200u32 {
            loop {
                let message = [sent; 14];
                match pipe.put(Side::Parent, &message[..usize::from(sent % 14)]).0 {
                    Put::Done => sent = sent.wrapping_add(1),
                    put => break assert_eq!(put, Put::Full),
                }
            }
            assert!(pipe.parent.used <= 13 + HEADER);
            for _ in 0..=round % 2 {
                if taken != sent {
                    let (message, _) = take(&mut pipe, Side::Child);
                    assert_eq!(message, [taken; 14][..usize::from(taken % 14)]);
                    taken = taken.wrapping_add(1);
                }
            }
        }
        assert_eq!(pipe.put(Side::Parent, &[0; 14]), (Put::TooBig, false));
        assert!(pipe.fits(13) && !pipe.fits(14) && !pipe.fits(usize::MAX));
    }

    #[test]
    fn what_was_sent_comes_before_each_kind_of_end() {
        let pipe = || {
            let mut pipe = Pipe::new(4).unwrap();
            assert_eq!(pipe.put(Side::Child, b"last"), (Put::Done, false));
            pipe
        };
        let mut closed = pipe();
        assert!(closed.close(Side::Child) && !closed.close(Side::Child));
        assert_eq!(closed.put(Side::Child, b"").0, Put::Over(End::Closed));
        assert_eq!(take(&mut closed, Side::Parent).0, b"last");
        assert_eq!(closed.next(Side::Parent), Next::Over(End::Closed));
        // The other way is still open.
        assert_eq!(closed.put(Side::Parent, b"on"), (Put::Done, false));
        assert_eq!(take(&mut closed, Side::Child).0, b"on");

        let mut crashed = pipe();
        let long = "é".repeat(MAX_REASON);
        assert!(crashed.leave(Side::Child, End::Crashed, &long));
        assert!(!crashed.leave(Side::Child, End::Ended, "later"));
        assert_eq!(crashed.put(Side::Child, b"").0, Put::Over(End::Closed));
        assert_eq!(crashed.put(Side::Parent, b"").0, Put::Over(End::Crashed));
        assert_eq!(take(&mut crashed, Side::Parent).0, b"last");
        assert_eq!(crashed.next(Side::Parent), Next::Over(End::Crashed));
        let mut reason = String::with_capacity(MAX_REASON);
        crashed.copy_reason(&mut reason);
        assert_eq!(reason, "é".repeat(MAX_REASON / 2));
    }

    #[test]
    fn only_a_side_that_found_nothing_to_do_gets_news() {
        let mut pipe = Pipe::new(4).unwrap();
        assert_eq!(pipe.put(Side::Parent, b"1234"), (Put::Done, false));
        assert!(!take(&mut pipe, Side::Child).1);
        assert_eq!(pipe.next(Side::Child), Next::Empty);
        assert_eq!(pipe.put(Side::Parent, b"1234"), (Put::Done, true));
        assert_eq!(pipe.put(Side::Parent, b"1"), (Put::Full, false));
        assert!(take(&mut pipe, Side::Child).1);
        assert_eq!(pipe.put(Side::Parent, b"1"), (Put::Done, false));
    }
}
