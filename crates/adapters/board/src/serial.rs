use alloc::vec::Vec;

use micro_ports::{HostCall, HostValue};
use micro_vm::{Diagnostic, Vm};

use crate::{ARGUMENTS, Call, NO_ROOM, State, Wiring};

const CLOSED: &str = "the port is closed";
const TIMED_OUT: &str = "timed out";

pub(crate) struct Port {
    pub(crate) id: u64,
    pub(crate) number: u32,
    /// `Serial.close` ran; the entry stays until the VM releases the id.
    pub(crate) open: bool,
    /// Bytes a cancelled read took from the UART, for the next read.
    stash: Vec<u8>,
}

/// A parked `Serial.read`. `ready` holds an outcome the VM had no memory
/// for, so the bytes taken from the UART are not lost.
pub(crate) struct Read {
    pub(crate) ticket: u64,
    port: u64,
    max: usize,
    pub(crate) deadline_ns: u64,
    pub(crate) ready: Option<Result<Vec<u8>, &'static str>>,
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
        self.ports.try_reserve(1).map_err(|_| NO_ROOM)?;
        self.wiring.open_uart(number, baud)?;
        let id = self.mint();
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
        self.reads.try_reserve(1).map_err(|_| NO_ROOM)?;
        let ticket = self.ticket();
        self.reads.push(Read {
            ticket,
            port: id,
            max,
            deadline_ns: self.now_ns.saturating_add(timeout_ns),
            ready: None,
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

    /// Up to `max` bytes the open port `id` has now: its stash first, then
    /// the UART. Room is made before a byte leaves the UART.
    fn take(&mut self, id: u64, max: usize) -> Vec<u8> {
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id && p.open) else {
            return Vec::new();
        };
        let mut bytes = Vec::new();
        let stashed = port.stash.len().min(max);
        if bytes.try_reserve(stashed).is_err() {
            return bytes;
        }
        bytes.extend(port.stash.drain(..stashed));
        while bytes.len() < max && bytes.try_reserve(1).is_ok() {
            let Some(byte) = self.wiring.receive(port.number) else {
                break;
            };
            bytes.push(byte);
        }
        bytes
    }

    /// Puts back the bytes of a read the VM no longer waits for.
    fn give_back(&mut self, id: u64, mut bytes: Vec<u8>) {
        let Some(port) = self.ports.iter_mut().find(|p| p.id == id) else {
            return;
        };
        if bytes.try_reserve(port.stash.len()).is_ok() {
            bytes.append(&mut port.stash);
            port.stash = bytes;
        }
    }

    pub(crate) fn drop_port(&mut self, id: u64) {
        self.reads.retain(|read| read.port != id);
        if let Some(index) = self.ports.iter().position(|port| port.id == id) {
            let port = self.ports.swap_remove(index);
            if port.open {
                self.wiring.close_uart(port.number);
            }
        }
    }

    pub(crate) fn poll(&mut self, vm: &mut Vm<'_>) -> (bool, Option<Diagnostic>) {
        let (mut moved, mut starved) = (false, None);
        let mut index = 0;
        while let Some(read) = self.reads.get(index) {
            let (ticket, port) = (read.ticket, read.port);
            let earlier = self.reads.get(..index).unwrap_or_default();
            let behind = earlier.iter().any(|read| read.port == port);
            let outcome = match &read.ready {
                Some(ready) => copy(ready),
                None => self.outcome(index, behind),
            };
            let Some(outcome) = outcome else {
                index = index.saturating_add(1);
                continue;
            };
            match vm.complete_host(ticket, outcome.map(HostValue::Bytes)) {
                Ok(woke) => {
                    let read = self.reads.remove(index);
                    if let (false, Some(Ok(bytes))) = (woke, read.ready) {
                        self.give_back(port, bytes);
                    }
                    moved |= woke;
                }
                Err(diagnostic) => {
                    starved = Some(diagnostic);
                    index = index.saturating_add(1);
                }
            }
        }
        (moved, starved)
    }

    /// The outcome of read `index` now, if it has one; kept in `ready`
    /// until the VM takes it. A read `behind` an earlier one on its port
    /// takes no bytes, so reads get them in order, but it still times out.
    fn outcome(&mut self, index: usize, behind: bool) -> Option<Result<Vec<u8>, &'static str>> {
        let read = self.reads.get(index)?;
        let (port, max, deadline_ns) = (read.port, read.max, read.deadline_ns);
        let open = self.ports.iter().any(|p| p.id == port && p.open);
        let bytes = if behind {
            Vec::new()
        } else {
            self.take(port, max)
        };
        let ready = match bytes {
            _ if !open => Err(CLOSED),
            bytes if !bytes.is_empty() => Ok(bytes),
            _ if self.now_ns < deadline_ns => return None,
            _ => Err(TIMED_OUT),
        };
        let outcome = copy(&ready);
        self.reads.get_mut(index)?.ready = Some(ready);
        outcome
    }
}

/// A copy for `complete_host`, which drops an outcome it refuses; `None`
/// when the copy does not fit.
fn copy(ready: &Result<Vec<u8>, &'static str>) -> Option<Result<Vec<u8>, &'static str>> {
    match ready {
        Ok(bytes) => {
            let mut out = Vec::new();
            out.try_reserve_exact(bytes.len()).ok()?;
            out.extend_from_slice(bytes);
            Some(Ok(out))
        }
        Err(message) => Some(Err(message)),
    }
}
