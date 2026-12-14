//! The `Serial` host module of a board (`boards/qemu/serial.agc`) over a
//! small `Wiring` trait, and `drive`, the loop that runs a program with it.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod drive;
mod serial;

use alloc::vec::Vec;
use core::cell::RefCell;

use micro_ports::{
    HostCall, HostFunction, HostRegistry, HostRelease, HostReturn, HostType, HostValue,
};
use micro_vm::{Diagnostic, Vm};

pub use drive::drive;

/// The board's hardware as the modules see it. No call blocks.
pub trait Wiring {
    fn open_uart(&mut self, number: u32, baud: u32) -> Result<(), &'static str>;
    fn close_uart(&mut self, number: u32);
    /// Hands one byte to the transmitter; `false` when it has no room.
    fn send(&mut self, number: u32, byte: u8) -> bool;
    fn receive(&mut self, number: u32) -> Option<u8>;
}

/// The resource type name the board gives the VM.
pub const PORT: &str = "Serial.Port";

const ARGUMENTS: &str = "unexpected arguments";
const NO_ROOM: &str = "the board is out of memory";

type Call = Result<HostCall, &'static str>;

pub struct Board<W> {
    state: RefCell<State<W>>,
}

struct State<W> {
    wiring: W,
    now_ns: u64,
    /// Ids and tickets come from counters and are never reused.
    next_id: u64,
    next_ticket: u64,
    ports: Vec<serial::Port>,
    reads: Vec<serial::Read>,
}

impl<W: Wiring> Board<W> {
    pub fn new(wiring: W) -> Self {
        Self {
            state: RefCell::new(State {
                wiring,
                now_ns: 0,
                next_id: 0,
                next_ticket: 0,
                ports: Vec::new(),
                reads: Vec::new(),
            }),
        }
    }

    /// Runs `body` with the registry of the `Serial` functions;
    /// the VM that uses it lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        static INT_INT: [HostType; 2] = [HostType::Int, HostType::Int];
        static PORT_BYTES: [HostType; 2] = [HostType::Resource(PORT), HostType::Bytes];
        static PORT_INT_INT: [HostType; 3] =
            [HostType::Resource(PORT), HostType::Int, HostType::Int];
        static ONE_PORT: [HostType; 1] = [HostType::Resource(PORT)];
        let serial_open = |args: Vec<HostValue>| self.call(|s| s.serial_open(&args));
        let serial_write = |args: Vec<HostValue>| self.call(|s| s.serial_write(&args));
        let serial_read = |args: Vec<HostValue>| self.call(|s| s.serial_read(&args));
        let serial_close = |args: Vec<HostValue>| self.call(|s| s.serial_close(&args));
        let functions = [
            function(
                "Serial.open",
                &INT_INT,
                HostReturn::Result(HostType::Resource(PORT)),
                &serial_open,
            ),
            function(
                "Serial.write",
                &PORT_BYTES,
                HostReturn::Result(HostType::Int),
                &serial_write,
            ),
            function(
                "Serial.read",
                &PORT_INT_INT,
                HostReturn::Result(HostType::Bytes),
                &serial_read,
            ),
            function(
                "Serial.close",
                &ONE_PORT,
                HostReturn::Value(HostType::Void),
                &serial_close,
            ),
        ];
        body(HostRegistry(&functions))
    }

    fn call(&self, op: impl FnOnce(&mut State<W>) -> Call) -> Call {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "the board is busy")?;
        op(&mut state)
    }

    /// Frees what the program has let go of: cancelled reads first, then
    /// released ports.
    fn settle(&self, vm: &mut Vm<'_>) {
        let cancelled = vm.take_cancelled();
        let releases = vm.take_releases();
        let mut state = self.state.borrow_mut();
        state.reads.retain(|read| !cancelled.contains(&read.ticket));
        for release in releases {
            state.release(release);
        }
    }

    /// Completes the reads that have bytes, a closed port or a passed
    /// deadline. Returns whether one completed, and the diagnostic of a
    /// completion the VM had no memory for (the read keeps its outcome).
    fn poll(&self, vm: &mut Vm<'_>, now_ns: u64) -> (bool, Option<Diagnostic>) {
        let mut state = self.state.borrow_mut();
        state.now_ns = now_ns;
        state.poll(vm)
    }

    fn set_now(&self, now_ns: u64) {
        self.state.borrow_mut().now_ns = now_ns;
    }

    /// The first deadline of a read still waiting for bytes.
    fn next_deadline(&self) -> Option<u64> {
        let state = self.state.borrow();
        state
            .reads
            .iter()
            .filter(|read| read.ready.is_none())
            .map(|read| read.deadline_ns)
            .min()
    }

    /// Closes the ports the VM never released (a run that ended without
    /// its releases) and returns how many there were.
    pub fn close_all(&self) -> usize {
        let mut state = self.state.borrow_mut();
        let left = state.ports.len();
        state.reads.clear();
        for port in core::mem::take(&mut state.ports) {
            if port.open {
                state.wiring.close_uart(port.number);
            }
        }
        left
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

impl<W: Wiring> State<W> {
    fn mint(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        id
    }

    fn ticket(&mut self) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket = ticket.wrapping_add(1);
        ticket
    }

    fn release(&mut self, release: HostRelease) {
        if release.name == PORT {
            self.drop_port(release.id);
        }
    }
}
