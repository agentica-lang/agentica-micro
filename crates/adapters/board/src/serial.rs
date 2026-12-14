use alloc::vec::Vec;

use micro_ports::{HostCall, HostCancel, HostValue};
use micro_vm::{Diagnostic, Vm};

use crate::{ARGUMENTS, Call, NO_ROOM, State, Wiring};

const CLOSED: &str = "the port is closed";
const TIMED_OUT: &str = "timed out";

/// A read ticket is the port id above `SEQUENCE_BITS` and a sequence
/// number below, so a cancel names its port. Neither part wraps: past
/// the limit, `open` and `read` fail.
const SEQUENCE_BITS: u32 = 40;

pub(crate) struct Port {
    pub(crate) id: u64,
    pub(crate) number: u32,
    /// `Serial.close` ran; the entry stays until the VM releases the id.
    pub(crate) open: bool,
    /// How many bytes came off the UART: the stream offset of the next.
    taken: u64,
    /// Bytes of cancelled reads, by stream offset: the next reads get
    /// them first.
    stash: Vec<Span>,
    /// Where the bytes of each completed read start, until the VM tells
    /// their fate. `stash` has room for one span per entry here.
    held: Vec<Held>,
}

struct Span {
    start: u64,
    bytes: Vec<u8>,
}

struct Held {
    ticket: u64,
    start: u64,
}

/// A parked `Serial.read`.
pub(crate) struct Read {
    pub(crate) ticket: u64,
    port: u64,
    max: usize,
    pub(crate) deadline_ns: u64,
}

impl<W: Wiring> State<W> {
    fn port(&self, args: &[HostValue]) -> Result<&Port, &'static str> {
        let Some(HostValue::Resource(id)) = args.first() else {
            return Err(ARGUMENTS);
        };
        self.ports
            .iter()
            .find(|port| port.id == *id && port.open)
            .ok_or(CLOSED)
    }

    pub(crate) fn serial_open(&mut self, args: &[HostValue]) -> Call {
        let [HostValue::Int(number), HostValue::Int(baud)] = args else {
            return Err(ARGUMENTS);
        };
        let number = u32::try_from(*number).map_err(|_| "no such port")?;
        let baud = u32::try_from(*baud)
            .ok()
            .filter(|baud| *baud > 0)
            .ok_or("the baud rate is out of range")?;
        if self.ports.iter().any(|p| p.number == number && p.open) {
            return Err("the port is already open");
        }
        if self.next_id >> (u64::BITS - SEQUENCE_BITS) != 0 {
            return Err("too many ports were opened");
        }
        self.ports.try_reserve(1).map_err(|_| NO_ROOM)?;
        self.wiring.open_uart(number, baud)?;
        let id = self.next_id;
        self.next_id = id.saturating_add(1);
        self.ports.push(Port {
            id,
            number,
            open: true,
            taken: 0,
            stash: Vec::new(),
            held: Vec::new(),
        });
        Ok(HostCall::Done(HostValue::Resource(id)))
    }

    pub(crate) fn serial_write(&mut self, args: &[HostValue]) -> Call {
        let number = self.port(args)?.number;
        let Some(HostValue::Bytes(data)) = args.get(1) else {
            return Err(ARGUMENTS);
        };
        let sent = data
            .iter()
            .take_while(|byte| self.wiring.send(number, **byte))
            .count();
        let sent = i64::try_from(sent).map_err(|_| ARGUMENTS)?;
        Ok(HostCall::Done(HostValue::Int(sent)))
    }

    pub(crate) fn serial_read(&mut self, args: &[HostValue]) -> Call {
        let id = self.port(args)?.id;
        let [_, HostValue::Int(max), HostValue::Int(timeout_ms)] = args else {
            return Err(ARGUMENTS);
        };
        let max = usize::try_from(*max)
            .ok()
            .filter(|max| *max > 0)
            .ok_or("max must be positive")?;
        let timeout_ns = u64::try_from(*timeout_ms)
            .map_err(|_| "the timeout must not be negative")?
            .saturating_mul(1_000_000);
        if !self.reads.iter().any(|read| read.port == id) {
            let (_, bytes) = self.take(id, max);
            if !bytes.is_empty() {
                return Ok(HostCall::Done(HostValue::Bytes(bytes)));
            }
        }
        if timeout_ns == 0 {
            return Err(TIMED_OUT);
        }
        let sequence = self.next_ticket;
        if sequence >> SEQUENCE_BITS != 0 {
            return Err("too many reads were made");
        }
        self.reads.try_reserve(1).map_err(|_| NO_ROOM)?;
        self.next_ticket = sequence.saturating_add(1);
        let ticket = id << SEQUENCE_BITS | sequence;
        self.reads.push(Read {
            ticket,
            port: id,
            max,
            deadline_ns: self.now_ns.saturating_add(timeout_ns),
        });
        Ok(HostCall::Pending(ticket))
    }

    pub(crate) fn serial_close(&mut self, args: &[HostValue]) -> Call {
        let Some(HostValue::Resource(id)) = args.first() else {
            return Err(ARGUMENTS);
        };
        if let Some(port) = self.ports.iter_mut().find(|p| p.id == *id && p.open) {
            port.open = false;
            self.wiring.close_uart(port.number);
        }
        Ok(HostCall::Done(HostValue::Void))
    }

    /// Up to `max` bytes the port `id` has now and the stream
    /// offset of the first: from the stash while its spans follow on,
    /// else from the UART, never both. Room is made before a byte leaves either.
    fn take(&mut self, id: u64, max: usize) -> (u64, Vec<u8>) {
        let mut bytes = Vec::new();
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id) else {
            return (0, bytes);
        };
        if let Some(first) = port.stash.first() {
            let start = first.start;
            let mut next = start;
            while let Some(span) = port.stash.first_mut()
                && span.start == next
            {
                let n = span.bytes.len().min(max.saturating_sub(bytes.len()));
                if n == 0 || bytes.try_reserve(n).is_err() {
                    break;
                }
                bytes.extend(span.bytes.drain(..n));
                next = next.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
                span.start = next;
                if span.bytes.is_empty() {
                    port.stash.remove(0);
                }
            }
            return (start, bytes);
        }
        let start = port.taken;
        while bytes.len() < max && bytes.try_reserve(1).is_ok() {
            let Some(byte) = self.wiring.receive(port.number) else {
                break;
            };
            bytes.push(byte);
        }
        port.taken = start.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        (start, bytes)
    }

    /// Room to remember one more completed read of `id` and to stash its
    /// bytes if it is cancelled.
    fn reserve_held(&mut self, id: u64) -> bool {
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id) else {
            return true;
        };
        let spans = port.stash.len().saturating_add(port.held.len());
        port.held.try_reserve(1).is_ok()
            && port
                .stash
                .try_reserve(spans.saturating_add(1).saturating_sub(port.stash.len()))
                .is_ok()
    }

    /// Hears a cancelled read: forgets it, and puts the bytes its task
    /// never took back in the stash at their place in the stream.
    /// Allocates nothing: the room was made when the read completed.
    pub(crate) fn cancel(&mut self, cancel: HostCancel) {
        self.reads.retain(|read| read.ticket != cancel.ticket);
        let id = cancel.ticket >> SEQUENCE_BITS;
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id) else {
            return;
        };
        let Some(index) = port.held.iter().position(|h| h.ticket == cancel.ticket) else {
            return;
        };
        let start = port.held.swap_remove(index).start;
        let Some(Ok(HostValue::Bytes(bytes))) = cancel.outcome else {
            return;
        };
        if bytes.is_empty() || port.stash.len() == port.stash.capacity() {
            return;
        }
        let at = port
            .stash
            .iter()
            .position(|span| span.start > start)
            .unwrap_or(port.stash.len());
        port.stash.insert(at, Span { start, bytes });
    }

    /// Drops the records of completed reads that are no longer open: their
    /// task took the bytes, so no cancel can give them back.
    pub(crate) fn forget_taken(&mut self, vm: &Vm<'_>) {
        for port in &mut self.ports {
            port.held.retain(|held| vm.host_open(held.ticket));
        }
    }

    pub(crate) fn held(&self) -> usize {
        self.ports.iter().map(|port| port.held.len()).sum()
    }

    pub(crate) fn drop_port(&mut self, id: u64) {
        if let Some(index) = self.ports.iter().position(|port| port.id == id) {
            let port = self.ports.swap_remove(index);
            if port.open {
                self.wiring.close_uart(port.number);
            }
        }
    }

    /// Completes, in order, the reads that have bytes, a closed port or a
    /// passed deadline. A read behind another on its port takes no bytes,
    /// so reads get them in order, but it still times out. `true` when a
    /// task woke.
    pub(crate) fn poll(&mut self, vm: &mut Vm<'_>) -> Result<bool, Diagnostic> {
        let mut moved = false;
        let mut index = 0;
        while let Some(read) = self.reads.get(index) {
            let (ticket, port, max, deadline_ns) =
                (read.ticket, read.port, read.max, read.deadline_ns);
            let earlier = self.reads.get(..index).unwrap_or_default();
            let behind = earlier.iter().any(|read| read.port == port);
            let open = self.ports.iter().any(|p| p.id == port && p.open);
            let (start, bytes) = if open && !behind && self.reserve_held(port) {
                self.take(port, max)
            } else {
                (0, Vec::new())
            };
            let outcome = if !open {
                Err(CLOSED)
            } else if !bytes.is_empty() {
                Ok(HostValue::Bytes(bytes))
            } else if self.now_ns >= deadline_ns {
                Err(TIMED_OUT)
            } else {
                index = index.saturating_add(1);
                continue;
            };
            self.reads.remove(index);
            let bytes = outcome.is_ok();
            let woke = vm.complete_host(ticket, outcome)?;
            if woke
                && bytes
                && let Some(port) = self.ports.iter_mut().find(|p| p.id == port)
            {
                port.held.push(Held { ticket, start });
            }
            moved |= woke;
        }
        Ok(moved)
    }
}
