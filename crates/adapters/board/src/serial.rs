use alloc::vec::Vec;

use micro_ports::{HostCall, HostValue};
use micro_vm::{Code, Diagnostic, Vm};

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
    /// Bytes of reads the VM gave back on cancel, by ticket: they came
    /// off the UART first, so the next reads get them first.
    stash: Vec<Returned>,
}

struct Returned {
    ticket: u64,
    bytes: Vec<u8>,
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
            stash: Vec::new(),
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
            let bytes = self.take(id, max);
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

    /// Up to `max` bytes the open port `id` has now: given-back bytes
    /// first, then the UART. Room is made before a byte leaves either.
    fn take(&mut self, id: u64, max: usize) -> Vec<u8> {
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id && p.open) else {
            return Vec::new();
        };
        let mut bytes = Vec::new();
        while let Some(first) = port.stash.first_mut() {
            let n = first.bytes.len().min(max.saturating_sub(bytes.len()));
            if n == 0 || bytes.try_reserve(n).is_err() {
                return bytes;
            }
            bytes.extend(first.bytes.drain(..n));
            if first.bytes.is_empty() {
                port.stash.remove(0);
            }
        }
        while bytes.len() < max && bytes.try_reserve(1).is_ok() {
            let Some(byte) = self.wiring.receive(port.number) else {
                break;
            };
            bytes.push(byte);
        }
        bytes
    }

    /// Keeps the bytes of a cancelled read for the next reads of its port,
    /// in ticket order. `RUNTIME-HEAP-LIMIT` when there is no room for them.
    pub(crate) fn give_back(&mut self, ticket: u64, bytes: Vec<u8>) -> Result<(), Diagnostic> {
        let id = ticket >> SEQUENCE_BITS;
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id && p.open) else {
            return Ok(());
        };
        if bytes.is_empty() {
            return Ok(());
        }
        port.stash
            .try_reserve(1)
            .map_err(|_| Diagnostic::new(Code::RuntimeHeapLimit))?;
        let at = port
            .stash
            .iter()
            .position(|returned| returned.ticket > ticket)
            .unwrap_or(port.stash.len());
        port.stash.insert(at, Returned { ticket, bytes });
        Ok(())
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
            let bytes = if open && !behind {
                self.take(port, max)
            } else {
                Vec::new()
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
            moved |= vm.complete_host(ticket, outcome)?;
        }
        Ok(moved)
    }
}
