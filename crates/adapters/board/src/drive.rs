use micro_ports::Host;
use micro_vm::{Exit, Run, Status, Stuck, TURN_STEPS, Vm};

use crate::{Board, Wiring};

/// Runs the program to its end with the board's modules, as `run_to_end`
/// does, and also completes parked reads. `idle(host, until_ns, listening)`
/// is the one place that waits: until `until_ns` at most, and while
/// `listening` only briefly, since a UART byte may come at any time.
/// A completion the VM has no memory for, with nothing else to wake the
/// program, ends the run with that diagnostic.
pub fn drive<W: Wiring, H: Host>(
    board: &Board<W>,
    vm: &mut Vm<'_>,
    host: &mut H,
    mut idle: impl FnMut(&mut H, Option<u64>, bool),
) -> Result<Exit, Stuck> {
    loop {
        board.set_now(host.now_ns());
        let status = vm.run(host, TURN_STEPS);
        board.settle(vm);
        let wait = match status {
            Status::Finished(exit) => return Ok(exit),
            Status::Yielded => {
                board.poll(vm, host.now_ns());
                continue;
            }
            Status::Waiting(wait) => wait,
        };
        loop {
            let now = host.now_ns();
            let (moved, starved) = board.poll(vm, now);
            if moved {
                break;
            }
            let reads = board.next_deadline();
            let next = match (wait.until_ns, reads) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if let Some(diagnostic) = starved
                && wait.until_ns.is_none()
                && !wait.stdin
            {
                return Ok(Exit::Failed(diagnostic));
            }
            if next.is_some_and(|due| now >= due) {
                break;
            }
            if next.is_none() && !wait.stdin {
                return Err(Stuck);
            }
            idle(host, next, reads.is_some());
            if wait.stdin {
                break;
            }
        }
    }
}
