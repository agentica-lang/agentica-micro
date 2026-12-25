//! Turns of the VM within a slice of time.

use micro_canvas::canvas::{Canvas, Over, Screen};
use micro_hosted::heap;
use micro_ports::{Host, HostValue};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm};

/// What the page does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Goes on after the other work of the page, in so many nanoseconds, or
    /// when a frame was painted, a picture or an input came, or the page is
    /// seen again.
    After(u64),
    /// The program ended with this exit code.
    Over(i32),
}

/// Runs the program until it waits or ends, or for `slice_ns`; one turn at
/// least.
pub fn run<H: Host, S: Screen>(
    vm: &mut Vm<'_>,
    host: &mut H,
    canvas: &Canvas<'_, S>,
    slice_ns: u64,
) -> Next {
    let end = host.now_ns().saturating_add(slice_ns);
    loop {
        let status = vm.run(host, TURN_STEPS);
        for release in vm.take_releases() {
            canvas.release(release.name, release.id);
        }
        let mut done = false;
        while let Some(ended) = heap::host_io(|| canvas.over()) {
            done = true;
            let (ticket, outcome) = match ended {
                Over::Done(ticket) | Over::Idle { ticket, .. } => (ticket, Ok(HostValue::Void)),
                Over::Loaded { ticket, outcome } => (ticket, outcome),
            };
            if let Err(diagnostic) = vm.complete_host(ticket, outcome) {
                return over(vm, host, Exit::Failed(diagnostic));
            }
        }
        let left = match status {
            Status::Finished(exit) => return over(vm, host, exit),
            Status::Yielded => 0,
            Status::Waiting(_) if done => 0,
            Status::Waiting(wait) => {
                let wish = canvas.wish();
                let due = wait.until_ns.map(|due| due.saturating_sub(host.now_ns()));
                let event = wish.and_then(|wish| wish.event);
                let event = event.map(|left| u64::try_from(left.as_nanos()).unwrap_or(u64::MAX));
                match due.into_iter().chain(event).min() {
                    Some(left) => left,
                    None if wish.is_some() => u64::MAX,
                    None => {
                        let stuck = Diagnostic::new(Code::RuntimeInternal).at(Span(0));
                        return over(vm, host, Exit::Failed(stuck));
                    }
                }
            }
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
    use std::cell::Cell;

    use micro_canvas::canvas::Pictures;
    use micro_ports::Clock;
    use micro_testkit::FakeHost;

    use super::*;
    use crate::window::Window;

    const TICKS: &[u8] = include_bytes!("../../../../fixtures/browser/ticks.agcb");
    const TICKS_OUT: &str = include_str!("../../../../fixtures/browser/ticks.stdout");

    const SCENE: &[u8] = include_bytes!("../../../../fixtures/browser/scene.agcb");

    /// The clock of `Canvas`, which goes with that of the host.
    #[derive(Default)]
    struct Time(Cell<u64>);

    impl Clock for Time {
        fn now_ns(&self) -> u64 {
            self.0.get()
        }

        fn wall_ms(&self) -> Option<i64> {
            None
        }
    }

    /// Has its picture when it is asked for the second time.
    #[derive(Default)]
    struct Late(Cell<bool>);

    impl Pictures for Late {
        fn ready(&self, _: &str) -> bool {
            self.0.replace(true)
        }

        fn bounds(&self, _: &str) -> i32 {
            (2 << 12) | 2
        }

        fn pixels(&self, _: &str, out: &mut [u32]) -> i32 {
            out.len() as i32
        }
    }

    /// Plays the page: the exit code, and how often it went on at once and
    /// after a wait.
    fn play(bytes: &[u8], host: &mut FakeHost, slice_ns: u64) -> (i32, u32, u32) {
        let (window, time) = (Window::new([1.0, 1.0], 1.0), Time::default());
        let canvas = Canvas::new(&window, &time, None);
        let mut vm = Vm::load(bytes).unwrap();
        let (mut at_once, mut waits) = (0, 0);
        loop {
            match run(&mut vm, host, &canvas, slice_ns) {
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

    #[test]
    fn a_program_goes_on_when_its_frame_is_painted_and_the_last_one_stays() {
        let (window, time) = (Window::new([300.0, 200.0], 2.0), Time::default());
        let picture = Late::default();
        let canvas = Canvas::new(&window, &time, Some(&picture));
        let words = || {
            let mut words = Vec::new();
            window.show(|frame, area| words = [&[area.dp[0] as u32], &*frame.words].concat());
            words
        };
        canvas.with_functions(|registry| {
            let mut vm = Vm::load_with_registry(SCENE, registry).unwrap();
            let mut host = FakeHost::new();
            let mut next = || {
                loop {
                    match run(&mut vm, &mut host, &canvas, 0) {
                        Next::After(0) => {}
                        Next::After(left) if left < u64::MAX => {
                            time.0.set(time.0.get() + left);
                            host.wait_for(Some(time.0.get()));
                        }
                        next => return next,
                    }
                }
            };
            // One frame is in the place and the next one waits for it.
            assert_eq!((next(), window.waits()), (Next::After(u64::MAX), true));
            assert_eq!(words()[0], 300);
            assert_eq!((next(), window.waits()), (Next::Over(1), true));
            window.resize([400.0, 300.0], 2.0);
            let last = words();
            assert_eq!((last[0], window.waits()), (400, false));
            assert_eq!(words(), last);
            let text = str::from_utf8(host.stderr()).unwrap();
            assert!(text.contains("RUNTIME-DIVISION-BY-ZERO"), "{text}");
        });
    }
}
