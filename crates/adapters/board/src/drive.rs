use micro_ports::Host;
use micro_vm::{Exit, Run, Status, Stuck, TURN_STEPS, Vm};

use crate::{Board, Wiring};

/// Runs the program to its end with the board's modules, as `run_to_end`
/// does, and also completes parked reads. After each turn it takes the
/// cancelled reads, then the released ports, then completes what can
/// complete. `idle(host, until_ns, listening)` is the one place that
/// waits: until `until_ns` at most, and while `listening` only briefly,
/// since a UART byte may come at any time. A run it ends early (`Stuck`,
/// or a failure of the board such as `RUNTIME-HEAP-LIMIT`) gets
/// `Board::close_all` first.
pub fn drive<W: Wiring, H: Host>(
    board: &Board<W>,
    vm: &mut Vm<'_>,
    host: &mut H,
    mut idle: impl FnMut(&mut H, Option<u64>, bool),
) -> Result<Exit, Stuck> {
    let end = |result| {
        board.close_all();
        result
    };
    loop {
        board.set_now(host.now_ns());
        let status = vm.run(host, TURN_STEPS);
        if let Err(diagnostic) = board.settle(vm) {
            return end(Ok(Exit::Failed(diagnostic)));
        }
        let wait = match status {
            Status::Finished(exit) => return Ok(exit),
            Status::Yielded => match board.poll(vm, host.now_ns()) {
                Ok(_) => continue,
                Err(diagnostic) => return end(Ok(Exit::Failed(diagnostic))),
            },
            Status::Waiting(wait) => wait,
        };
        loop {
            let now = host.now_ns();
            match board.poll(vm, now) {
                Ok(true) => break,
                Ok(false) => {}
                Err(diagnostic) => return end(Ok(Exit::Failed(diagnostic))),
            }
            let reads = board.next_deadline();
            let next = match (wait.until_ns, reads) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if next.is_some_and(|due| now >= due) {
                break;
            }
            if next.is_none() && !wait.stdin {
                return end(Err(Stuck));
            }
            idle(host, next, reads.is_some());
            if wait.stdin {
                break;
            }
        }
    }
}
