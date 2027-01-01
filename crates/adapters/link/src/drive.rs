use micro_ports::{Host, HostRelease};
use micro_vm::{Exit, Status, Vm, Wait};

use crate::{Links, Machine};

/// Why a run ended before its program did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// Nothing can ever run.
    Stuck,
    /// `stopped` said so.
    Stopped,
}

/// Runs the program to its end and completes its `Link` calls that wait.
///
/// `turn` runs one turn of the VM. One that first waits for something else, such
/// as an app that is hidden, calls `Links::set_now` after that.
///
/// `wait` is the one place that waits: for the time, the input or the sockets
/// that it is given, and with `Wait::host` for the news of a pipe. It takes the
/// flag of that news back before it returns, so news that comes while the calls
/// are served ends the next wait at once.
/// `stopped` is asked before each turn and right before waiting.
///
/// `release` receives any dropped host resource other than `Link.Peer`.
///
/// Call `Links::finish` with the result, once no heap limit is in force.
pub fn drive<M: Machine, H: Host>(
    links: &Links<M>,
    vm: &mut Vm<'_>,
    host: &mut H,
    stopped: impl Fn() -> bool,
    mut turn: impl FnMut(&mut Vm<'_>, &mut H) -> Status,
    mut release: impl FnMut(HostRelease),
    mut wait: impl FnMut(&mut H, Wait),
) -> Result<Exit, Halt> {
    while !stopped() {
        links.set_now(host.now_ns());
        let status = turn(vm, host);
        if let Status::Finished(exit) = status {
            return Ok(exit);
        }
        links.settle(vm, &mut release);
        match links.serve(vm, host.now_ns()) {
            Ok(false) => {}
            Ok(true) => continue,
            Err(diagnostic) => return Ok(Exit::Failed(diagnostic)),
        }
        let Status::Waiting(mut next) = status else {
            continue;
        };
        let due = links.next_deadline();
        next.until_ns = next.until_ns.into_iter().chain(due).min();
        if next.until_ns.is_none() && !next.stdin && !next.net && !next.host {
            return Err(Halt::Stuck);
        }
        if stopped() {
            return Err(Halt::Stopped);
        }
        wait(host, next);
    }
    Err(Halt::Stopped)
}
