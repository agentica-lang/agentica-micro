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
    HostCall, HostCancel, HostFunction, HostRegistry, HostRelease, HostReturn, HostType, HostValue,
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
    /// Port ids and read sequence numbers come from counters and are
    /// never reused.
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
        let cancel = |cancel: HostCancel| {
            if let Ok(mut state) = self.state.try_borrow_mut() {
                state.cancel(cancel);
            }
        };
        body(HostRegistry::new(&functions).on_cancel(&cancel))
    }

    fn call(&self, op: impl FnOnce(&mut State<W>) -> Call) -> Call {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "the board is busy")?;
        op(&mut state)
    }

    /// Closes the ports the program has let go of, and forgets the reads
    /// whose task has taken the bytes.
    fn settle(&self, vm: &mut Vm<'_>) {
        let releases = vm.take_releases();
        let mut state = self.state.borrow_mut();
        for release in releases {
            state.release(release);
        }
        state.forget_taken(vm);
    }

    /// How many completed reads the board still remembers.
    pub fn held(&self) -> usize {
        self.state.borrow().held()
    }

    /// Completes the reads that have bytes, a closed port or a passed
    /// deadline; `true` when a task woke. An error of `complete_host`
    /// (none is expected for a byte outcome) ends the run.
    fn poll(&self, vm: &mut Vm<'_>, now_ns: u64) -> Result<bool, Diagnostic> {
        let mut state = self.state.borrow_mut();
        state.now_ns = now_ns;
        state.poll(vm)
    }

    fn set_now(&self, now_ns: u64) {
        self.state.borrow_mut().now_ns = now_ns;
    }

    /// The first deadline of a waiting read.
    fn next_deadline(&self) -> Option<u64> {
        let state = self.state.borrow();
        state.reads.iter().map(|read| read.deadline_ns).min()
    }

    /// Closes the ports the VM never released and returns how many there
    /// were. `drive` calls it when it ends
    /// a run early; after a normal end, a count above 0 is a leak.
    pub fn close_all(&self) -> usize {
        let mut state = self.state.borrow_mut();
        let left = state.ports.len();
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
    fn release(&mut self, release: HostRelease) {
        if release.name == PORT {
            self.drop_port(release.id);
        }
    }
}
