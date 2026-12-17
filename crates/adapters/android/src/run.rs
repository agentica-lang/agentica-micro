//! The run of one program over a `Surface`.

use std::num::NonZeroUsize;
use std::time::Duration;

use micro_hosted::{StdClock, heap};
use micro_ports::{Clock, CoarseClock, Console, HostValue, Memory, StdinRead, WriteError};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm};

use crate::canvas::{self, Canvas};
use crate::surface::Surface;

const MAX_HEAP: Option<NonZeroUsize> = NonZeroUsize::new(256 * 1024 * 1024);

/// The program's output goes to the app's log, line by line.
struct AppHost<L> {
    clock: StdClock,
    log: L,
    line: Vec<u8>,
}

impl<L: FnMut(&str)> AppHost<L> {
    fn flush_line(&mut self) {
        if !self.line.is_empty() {
            (self.log)(&String::from_utf8_lossy(&self.line));
            self.line.clear();
        }
    }
}

impl<L> Clock for AppHost<L> {
    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }

    fn coarse(&self) -> Option<CoarseClock> {
        self.clock.coarse()
    }

    fn wall_ms(&self) -> Option<i64> {
        self.clock.wall_ms()
    }
}

impl<L> Memory for AppHost<L> {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl<L: FnMut(&str)> Console for AppHost<L> {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        heap::host_io(|| {
            for part in bytes.split_inclusive(|b| *b == b'\n') {
                match part.strip_suffix(b"\n") {
                    Some(end) => {
                        self.line.extend_from_slice(end);
                        (self.log)(&String::from_utf8_lossy(&self.line));
                        self.line.clear();
                    }
                    None => self.line.extend_from_slice(part),
                }
            }
        });
        Ok(())
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.write_stdout(bytes)
    }

    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

/// Runs the program to its end; `Err` has the text of its failure.
pub fn run(bytes: &[u8], surface: &Surface, log: impl FnMut(&str)) -> Result<(), String> {
    let mut host = AppHost {
        clock: StdClock::new(),
        log,
        line: Vec::new(),
    };
    let canvas = Canvas::new(surface);
    canvas.with_functions(|registry| {
        let mut vm = Vm::load_with_registry(bytes, registry)
            .map_err(|e| format!("invalid bytecode: {e}"))?;
        surface.wait_visible();
        let limit = heap::RunLimit::new(MAX_HEAP);
        let exit = drive(&mut vm, &mut host, &canvas, surface);
        drop(limit);
        host.flush_line();
        match exit {
            Exit::Code(_) => Ok(()),
            Exit::Failed(d) => Err(vm.diagnostic_text(&d).into_owned()),
        }
    })
}

fn drive<L: FnMut(&str)>(
    vm: &mut Vm<'_>,
    host: &mut AppHost<L>,
    canvas: &Canvas<'_>,
    surface: &Surface,
) -> Exit {
    loop {
        surface.wait_visible();
        let wait = match vm.run(host, TURN_STEPS) {
            Status::Finished(exit) => return exit,
            Status::Yielded => None,
            Status::Waiting(wait) => Some(wait),
        };
        loop {
            let shown = heap::host_io(|| canvas.shown());
            let woke = !shown.is_empty();
            for ticket in shown {
                if let Err(d) = vm.complete_host(ticket, Ok(HostValue::Void)) {
                    return Exit::Failed(d);
                }
            }
            let Some(wait) = wait.filter(|_| !woke) else {
                break;
            };
            let now = host.now_ns();
            if wait.until_ns.is_some_and(|due| now >= due) {
                break;
            }
            if wait.until_ns.is_none() && !canvas.waits() {
                return Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0)));
            }
            let limit = wait
                .until_ns
                .map(|due| Duration::from_nanos(due.saturating_sub(now)));
            surface.wait(limit, canvas.waits());
        }
    }
}

/// The frame that shows a failure: its lines, cut to the screen.
pub fn failure_frame(message: &str, width: f32) -> Vec<u32> {
    const SIZE: f64 = 12.0;
    let columns = ((f64::from(width) - 32.0) / (SIZE * 0.55)).max(20.0) as usize;
    let mut words = Vec::new();
    canvas::clear(&mut words, 0xff1a_0c0c);
    let mut y = 48.0;
    let mut put = |color, line: &str| {
        canvas::text(&mut words, [16.0, y, SIZE, 0.0], color, line);
        y += SIZE * 1.5;
    };
    put(0xffff_6b6b, "The program failed");
    for line in message.lines() {
        let chars: Vec<char> = line.chars().collect();
        for part in chars.chunks(columns) {
            put(0xffff_ffff, &part.iter().collect::<String>());
        }
    }
    put(0xff9a_9aa5, "Go back to close");
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::{Event, Taken};

    const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/canvas.agcb");

    /// Runs `bytes` with the UI side on another thread, which takes each
    /// frame and answers the first one with `events`.
    fn play(bytes: &[u8], events: &[Event]) -> (Result<(), String>, Vec<Vec<u32>>, Vec<String>) {
        let surface = Surface::new();
        surface.resize(400.0, 800.0);
        assert!(surface.begin());
        let mut log = Vec::new();
        std::thread::scope(|scope| {
            let ui = scope.spawn(|| {
                let mut frames = Vec::new();
                loop {
                    match surface.take() {
                        Taken::Frame(frame) => {
                            if frames.is_empty() {
                                events.iter().for_each(|event| surface.push(*event));
                            }
                            frames.push(frame.to_vec());
                        }
                        Taken::Nothing => std::thread::yield_now(),
                        Taken::Ended => return frames,
                    }
                }
            });
            let result = run(bytes, &surface, |line| log.push(line.to_string()));
            surface.end();
            (result, ui.join().unwrap(), log)
        })
    }

    #[test]
    fn a_program_draws_frames_and_reads_input() {
        let (result, frames, log) = play(
            PROGRAM,
            &[Event::Down(1.5, 2.0), Event::Up(3.0, 4.0), Event::Back],
        );
        assert_eq!(result, Ok(()));
        let words: Vec<u32> = include_str!("../../../../fixtures/android/canvas.frame")
            .split_whitespace()
            .map(|word| u32::from_str_radix(word, 16).unwrap())
            .collect();
        assert_eq!(frames, [words, Vec::new()]);
        assert_eq!(
            log,
            [
                "Event.Down(1.5, 2.0)",
                "Event.Up(3.0, 4.0)",
                "Event.Back",
                "Event.Idle"
            ]
        );
    }

    #[test]
    fn a_failure_names_its_code() {
        let bytes = include_bytes!("../../../../fixtures/cli/hello-043.agcb");
        assert!(
            play(bytes, &[])
                .0
                .unwrap_err()
                .starts_with("invalid bytecode")
        );
        let bytes = include_bytes!("../../../../fixtures/android/two-points.agcb");
        assert!(play(bytes, &[]).0.unwrap_err().contains("RUNTIME-HOST"));
    }

    #[test]
    fn a_shape_past_the_limit_leaves_whole_shapes() {
        let bytes = include_bytes!("../../../../fixtures/android/too-many.agcb");
        let (result, frames, log) = play(bytes, &[]);
        assert_eq!(result, Ok(()));
        assert!(
            log.iter().any(|line| line.contains("RUNTIME-HOST")),
            "{log:?}"
        );
        let lines = canvas::MAX_WORDS / 7;
        assert_eq!(frames[0].len(), lines * 7);
    }

    #[test]
    fn a_failed_program_stays_until_back() {
        let surface = Surface::new();
        assert!(surface.begin());
        surface.fail(failure_frame("agentica: RUNTIME-HOST", 400.0));
        assert!(matches!(surface.take(), Taken::Frame(_)));
        assert_eq!(surface.take(), Taken::Nothing);
        surface.push(Event::Back);
        assert_eq!(surface.take(), Taken::Ended);
    }

    #[test]
    fn a_new_activity_sees_the_last_frame_again() {
        let surface = Surface::new();
        assert!(surface.begin());
        surface.present(vec![1, 2]);
        let first = surface.take();
        assert!(!surface.begin());
        assert_eq!(surface.take(), first);
    }
}
