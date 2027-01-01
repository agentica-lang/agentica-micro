//! Turns of the VM within a slice of time.

use std::cell::{Cell, RefCell};
use std::{iter, mem};

use micro_canvas::canvas::{Canvas, Over, Screen};
use micro_canvas::scene::{Drawn, MESH_RESOURCE, Scene};
use micro_hosted::heap;
use micro_hosted::sound::CLIP_RESOURCE;
use micro_link::{Halt, Links, Machine, drive};
use micro_ports::{Host, HostValue};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm};

use crate::sound::Sounds;
use crate::store::Store;

/// What the page does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Goes on after the other work of the page, in so many nanoseconds, or
    /// when a frame was painted, a picture, an answer for `Store` or `Sound`, an
    /// input or news of another VM came, or the page is seen again or lets the
    /// program go on.
    After(u64),
    /// The program ended with this exit code.
    Over(i32),
}

/// What the program has of the page.
pub struct Modules<'a, S: Screen<Scene = Drawn>> {
    pub canvas: &'a Canvas<'a, S>,
    pub scene: &'a Scene<'a, S>,
    pub store: &'a Store<'a>,
    pub sounds: &'a Sounds<'a>,
}

/// Runs the program until it waits or ends, or for `slice_ns`; one turn at
/// least. At its end, its peers hear of it.
pub fn run<M: Machine, H: Host, S: Screen<Scene = Drawn>>(
    links: &Links<M>,
    vm: &mut Vm<'_>,
    host: &mut H,
    modules: &Modules<'_, S>,
    slice_ns: u64,
) -> Next {
    let Modules {
        canvas,
        scene,
        store,
        sounds,
    } = modules;
    let end = host.now_ns().saturating_add(slice_ns);
    let after = Cell::new(None);
    let over = RefCell::new(None);
    let next_over = || {
        let over = heap::host_io(|| canvas.over()).map(|over| match over {
            Over::Done(ticket) | Over::Idle { ticket, .. } => (ticket, Ok(HostValue::Void)),
            Over::Loaded { ticket, outcome } => (ticket, outcome),
        });
        over.or_else(|| store.over()).or_else(|| sounds.over())
    };
    let mut ran = false;
    let result = drive(
        links,
        vm,
        host,
        || after.get().is_some(),
        |vm, host| {
            let ended = over.take();
            for (ticket, outcome) in ended.into_iter().chain(iter::from_fn(next_over)) {
                if let Err(diagnostic) = vm.complete_host(ticket, outcome) {
                    return Status::Finished(Exit::Failed(diagnostic));
                }
            }
            if mem::replace(&mut ran, true) && host.now_ns() >= end {
                after.set(Some(0));
                return Status::Yielded;
            }
            vm.run(host, TURN_STEPS)
        },
        |release| {
            canvas.release(release.name, release.id);
            if release.name == MESH_RESOURCE {
                scene.release(release.id);
            }
            if release.name == CLIP_RESOURCE {
                sounds.release(release.id);
            }
        },
        |host, wait| {
            over.replace(next_over());
            if over.borrow().is_some() {
                return;
            }
            let due = wait.until_ns.map(|due| due.saturating_sub(host.now_ns()));
            let event = canvas.wish().and_then(|wish| wish.event);
            let event = event.map(|left| u64::try_from(left.as_nanos()).unwrap_or(u64::MAX));
            let left = due.into_iter().chain(event).min().unwrap_or(u64::MAX);
            if left > 0 {
                after.set(Some(left));
            }
        },
    );
    if result == Err(Halt::Stopped) {
        return Next::After(after.get().unwrap_or(0));
    }
    let stuck = || Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0)));
    let exit = result.unwrap_or_else(|_| stuck());
    if let Exit::Failed(diagnostic) = exit {
        // The page keeps what it is given: it has no reader that could be gone.
        let _ = host.write_stderr(vm.diagnostic_text(&diagnostic).as_bytes());
    }
    heap::host_io(|| links.finish(vm, &result));
    Next::Over(exit.process_code())
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use micro_canvas::canvas::Pictures;
    use micro_link::{Post, Told, Twin};
    use micro_ports::Clock;
    use micro_testkit::FakeHost;

    use super::*;
    use crate::sound::tests::Fake;
    use crate::window::Window;

    const TICKS: &[u8] = include_bytes!("../../../../fixtures/browser/ticks.agcb");
    const TICKS_OUT: &str = include_str!("../../../../fixtures/browser/ticks.stdout");

    const SCENE: &[u8] = include_bytes!("../../../../fixtures/browser/scene.agcb");

    struct Alone;

    impl Machine for Alone {
        type Line = Rc<Twin<Lost>>;

        fn cores(&self) -> usize {
            1
        }

        fn start(&self, _: Vec<String>, _: usize) -> Result<Self::Line, &'static str> {
            Err("no Worker")
        }
    }

    struct Lost;

    impl Post for Lost {
        fn tell(&self, _: Told, _: [&[u8]; 2]) {}
    }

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
        let scene = Scene::new(&canvas, &|| false, &|| false);
        let links = Links::new(Alone, None);
        let page = Fake::default();
        let modules = Modules {
            canvas: &canvas,
            scene: &scene,
            store: &Store::new(&|_, _, _, _| {}),
            sounds: &Sounds::new(&page),
        };
        let mut vm = Vm::load(bytes).unwrap();
        let (mut at_once, mut waits) = (0, 0);
        loop {
            match run(&links, &mut vm, host, &modules, slice_ns) {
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
        let scene = Scene::new(&canvas, &|| false, &|| false);
        let words = || {
            let mut words = Vec::new();
            window.show(|frame, area| words = [&[area.dp[0] as u32], &*frame.words].concat());
            words
        };
        let links = Links::new(Alone, None);
        let page = Fake::default();
        let modules = Modules {
            canvas: &canvas,
            scene: &scene,
            store: &Store::new(&|_, _, _, _| {}),
            sounds: &Sounds::new(&page),
        };
        canvas.with_functions(|registry| {
            let mut vm = Vm::load_with_registry(SCENE, registry).unwrap();
            let mut host = FakeHost::new();
            let mut next = || {
                loop {
                    match run(&links, &mut vm, &mut host, &modules, 0) {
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
