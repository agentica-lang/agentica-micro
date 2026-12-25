//! Turns of the VM within a slice of time.

use micro_ports::Host;
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm};

/// What the page does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Goes on after the other work of the page, in so many nanoseconds.
    After(u64),
    /// The program ended with this exit code.
    Over(i32),
}

/// Runs the program until it waits or ends, or for `slice_ns`; one turn at
/// least.
pub fn run<H: Host>(vm: &mut Vm<'_>, host: &mut H, slice_ns: u64) -> Next {
    let end = host.now_ns().saturating_add(slice_ns);
    loop {
        let left = match vm.run(host, TURN_STEPS) {
            Status::Yielded => 0,
            Status::Waiting(wait) => match wait.until_ns {
                Some(due) => due.saturating_sub(host.now_ns()),
                None => {
                    let stuck = Diagnostic::new(Code::RuntimeInternal).at(Span(0));
                    return over(vm, host, Exit::Failed(stuck));
                }
            },
            Status::Finished(exit) => return over(vm, host, exit),
        };
        if left > 0 || host.now_ns() >= end {
            return Next::After(left);
        }
    }
}

fn over<H: Host>(vm: &Vm<'_>, host: &mut H, exit: Exit) -> Next {
    if let Exit::Failed(diagnostic) = exit {
        // The page keeps what it is given: it has no reader that could be gone.
        let _ = host.write_stderr(vm.diagnostic_text(&diagnostic).as_bytes());
    }
    Next::Over(exit.process_code())
}

#[cfg(test)]
mod tests {
    use micro_ports::Clock;
    use micro_testkit::FakeHost;

    use super::*;

    const TICKS: &[u8] = include_bytes!("../../../../fixtures/browser/ticks.agcb");
    const TICKS_OUT: &str = include_str!("../../../../fixtures/browser/ticks.stdout");

    /// Plays the page: the exit code, and how often it went on at once and
    /// after a wait.
    fn play(bytes: &[u8], host: &mut FakeHost, slice_ns: u64) -> (i32, u32, u32) {
        let mut vm = Vm::load(bytes).unwrap();
        let (mut at_once, mut waits) = (0, 0);
        loop {
            match run(&mut vm, host, slice_ns) {
                Next::After(0) => at_once += 1,
                Next::After(left) => {
                    waits += 1;
                    host.wait_for(Some(host.now_ns() + left));
                }
                Next::Over(code) => return (code, at_once, waits),
            }
        }
    }

    #[test]
    fn a_program_sleeps_between_turns_and_ends_with_its_code() {
        let mut host = FakeHost::new();
        let (code, _, waits) = play(TICKS, &mut host, 8_000_000);
        assert_eq!(str::from_utf8(host.stdout()).unwrap(), TICKS_OUT);
        assert_eq!((code, waits), (3, 3));
    }

    #[test]
    fn the_page_gets_control_back_when_the_slice_is_over() {
        let mut host = FakeHost::new();
        let (code, at_once, _) = play(TICKS, &mut host, 0);
        assert_eq!(str::from_utf8(host.stdout()).unwrap(), TICKS_OUT);
        assert_eq!(code, 3);
        assert!(at_once > 1, "{at_once}");
    }

    #[test]
    fn a_failure_is_written_with_its_code() {
        const FAILS: &[u8] =
            include_bytes!("../../../../fixtures/conformance/division-by-zero.agcb");
        let mut host = FakeHost::new();
        assert_eq!(play(FAILS, &mut host, 0).0, 1);
        let text = str::from_utf8(host.stderr()).unwrap();
        assert!(text.contains("RUNTIME-DIVISION-BY-ZERO"), "{text}");
    }
}
