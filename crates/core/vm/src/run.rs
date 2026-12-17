use micro_diag::{Code, Diagnostic};
use micro_ports::Host;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The turn budget is used; call `run` again.
    Yielded,
    /// Nothing can run before this time or this input.
    Waiting(Wait),
    Finished(Exit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    pub until_ns: Option<u64>,
    pub stdin: bool,
    /// A task is parked on a host call (`Vm::complete_host` wakes it).
    pub host: bool,
    /// A socket may have news (`Net::ready`).
    pub net: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i64),
    Failed(Diagnostic),
}

impl Exit {
    pub fn process_code(self) -> i32 {
        match self {
            Self::Code(raw) => u8::try_from(raw).map_or(0, i32::from),
            Self::Failed(d) if d.code == Code::RuntimeHeapLimit => 70,
            Self::Failed(_) => 1,
        }
    }
}

/// Waiting with no deadline, input or socket to wait for: nothing can ever run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stuck;

/// The contract of the VM's turn: the adapter and the tests drive it with
/// `run_to_end`. `Vm` implements it with its first interpreter step.
pub trait Run<H: Host> {
    fn run(&mut self, host: &mut H, budget: u32) -> Status;
}

/// Runs turns until the program ends. `wait` is the one place that waits: an
/// adapter sleeps or polls, a test moves the fake clock. A run that waits
/// only on host calls is `Stuck` here, because `wait` cannot complete a
/// ticket; an adapter with parking calls drives `Vm::run` itself.
pub fn run_to_end<H: Host>(
    vm: &mut impl Run<H>,
    host: &mut H,
    budget: u32,
    mut wait: impl FnMut(&mut H, Wait),
) -> Result<Exit, Stuck> {
    loop {
        match vm.run(host, budget) {
            Status::Yielded => {}
            Status::Waiting(w) if w.until_ns.is_none() && !w.stdin && !w.net => return Err(Stuck),
            Status::Waiting(w) => wait(host, w),
            Status::Finished(exit) => return Ok(exit),
        }
    }
}
