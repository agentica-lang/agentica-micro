//! The run of one program over a `Window`.

use std::num::NonZeroUsize;
use std::time::Duration;

use micro_canvas::canvas::{Canvas, Over, Pictures};
use micro_canvas::scene::{MESH_RESOURCE, Scene};
use micro_hosted::store::{self, Store};
use micro_hosted::{StdClock, heap};
use micro_ports::{Host, HostRegistry, HostValue};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm, run_to_end};

use crate::window::Window;

const MAX_HEAP: Option<NonZeroUsize> = NonZeroUsize::new(256 * 1024 * 1024);

/// How long a parked program waits before it looks whether the renderer is
/// still there.
const LOOK: Duration = Duration::from_secs(1);

pub const NO_RENDERER: &str = "Vulkan does not draw, and nothing else does here";

struct Turns<'a, 'b> {
    vm: Vm<'b>,
    window: &'a Window,
    canvas: &'a Canvas<'a, Window>,
    scene: &'a Scene<'a, Window>,
    draws: &'a dyn Fn() -> bool,
    stopped: bool,
}

impl<H: Host> Run<H> for Turns<'_, '_> {
    fn run(&mut self, host: &mut H, budget: u32) -> Status {
        self.window.wait_visible();
        if !(self.draws)() {
            self.stopped = true;
            return Status::Finished(Exit::Code(1));
        }
        while let Some(over) = heap::host_io(|| self.canvas.over()) {
            let (ticket, outcome) = match over {
                Over::Done(ticket) | Over::Idle { ticket, .. } => (ticket, Ok(HostValue::Void)),
                Over::Loaded { ticket, outcome } => (ticket, outcome),
            };
            if let Err(diagnostic) = self.vm.complete_host(ticket, outcome) {
                return Status::Finished(Exit::Failed(diagnostic));
            }
        }
        let mut status = self.vm.run(host, budget);
        for release in self.vm.take_releases() {
            self.canvas.release(release.name, release.id);
            if release.name == MESH_RESOURCE {
                self.scene.release(release.id);
            }
        }
        // The program hears of an output that fails when it writes again.
        let _ = host.flush_stdout();
        if let (Status::Waiting(wait), Some(wish)) = (&mut status, self.canvas.wish()) {
            let left = wish.event.unwrap_or(LOOK).min(LOOK);
            let due = host.now_ns().saturating_add(left.as_nanos() as u64);
            wait.until_ns = Some(wait.until_ns.map_or(due, |until| until.min(due)));
        }
        status
    }
}

/// Runs the program to its end and gives its exit code; `Err` has the text of
/// its failure. `draws` says whether the renderer is there: the program ends
/// without it.
pub fn run<H: Host>(
    bytes: &[u8],
    host: &mut H,
    window: &Window,
    pictures: &dyn Pictures,
    store: &dyn store::Ops,
    draws: &dyn Fn() -> bool,
) -> Result<i32, String> {
    let clock = StdClock::new();
    let canvas = Canvas::new(window, &clock, Some(pictures));
    let scene = Scene::new(&canvas, draws, &|| true);
    with_functions(&canvas, &scene, &Store::new(store), |registry| {
        let vm = Vm::load_with_registry(bytes, registry)
            .map_err(|error| format!("invalid bytecode: {error}"))?;
        let mut turns = Turns {
            vm,
            window,
            canvas: &canvas,
            scene: &scene,
            draws,
            stopped: false,
        };
        let limit = heap::RunLimit::thread(MAX_HEAP);
        let end = run_to_end(&mut turns, host, TURN_STEPS, |host, wait| {
            let left = wait.until_ns.unwrap_or(0).saturating_sub(host.now_ns());
            window.wait(Duration::from_nanos(left), canvas.wish());
        });
        drop(limit);
        if turns.stopped {
            return Err(NO_RENDERER.into());
        }
        match end {
            Ok(Exit::Failed(diagnostic)) => Err(turns.vm.diagnostic_text(&diagnostic).into()),
            Ok(exit) => Ok(exit.process_code()),
            Err(_) => {
                let stuck = Diagnostic::new(Code::RuntimeInternal).at(Span(0));
                Err(turns.vm.diagnostic_text(&stuck).into())
            }
        }
    })
}

fn with_functions<R>(
    canvas: &Canvas<'_, Window>,
    scene: &Scene<'_, Window>,
    store: &Store<'_>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    canvas.with_functions(|canvas| {
        scene.with_functions(|scene| {
            store.with_functions(|store| {
                let functions = [canvas.functions(), scene.functions(), store.functions()].concat();
                body(canvas.with_functions(&functions))
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

    use micro_canvas::canvas::Screen;
    use micro_canvas::fingers::Touch;
    use micro_canvas::frame::TEXT;
    use micro_ports::Clock;
    use micro_testkit::FakeHost;
    use micro_vulkan::Frames;

    use super::*;
    use crate::pictures::{Assets, Png};
    use crate::store::Kept;
    use crate::store::tests::kept;

    /// The window ends with the run, also when it panics.
    struct End<'a>(&'a Window);

    impl Drop for End<'_> {
        fn drop(&mut self) {
            self.0.end();
        }
    }

    /// Each picture is white.
    fn assets() -> Assets {
        Assets {
            folder: "../../../fixtures/ios/assets".into(),
            decode: |png, width, height, out| {
                assert_eq!(width * height, out.len());
                out.fill(u32::MAX);
                let none = ["no pixels.png", "cut.png"];
                !matches!(png, Png::File(file) if none.iter().any(|name| file.ends_with(name)))
            },
        }
    }

    /// For a program that keeps nothing.
    fn no_store() -> Kept {
        Kept {
            folder: "no folder".into(),
            assets: "no assets".into(),
        }
    }

    /// Runs `bytes` with a renderer on another thread that takes each frame, or
    /// refuses it when `takes` says so, until the program ends.
    fn play(
        bytes: &[u8],
        takes: impl Fn(&Window, &[u32]) -> bool + Sync,
    ) -> (Result<i32, String>, String) {
        play_while(bytes, takes, &|| true)
    }

    fn play_while(
        bytes: &[u8],
        takes: impl Fn(&Window, &[u32]) -> bool + Sync,
        draws: &dyn Fn() -> bool,
    ) -> (Result<i32, String>, String) {
        play_with(bytes, takes, &no_store(), draws)
    }

    fn play_with(
        bytes: &[u8],
        takes: impl Fn(&Window, &[u32]) -> bool + Sync,
        store: &Kept,
        draws: &dyn Fn() -> bool,
    ) -> (Result<i32, String>, String) {
        let window = Window::new((400.0, 800.0), |_| {});
        let mut host = FakeHost::new();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !window.ended() {
                    let Some(frame) = window.peek() else {
                        std::thread::yield_now();
                        continue;
                    };
                    if takes(&window, &frame.words) {
                        window.take_matching(&frame);
                    } else {
                        window.refuse(&frame);
                    }
                }
            });
            let _end = End(&window);
            run(bytes, &mut host, &window, &assets(), store, draws)
        });
        (result, String::from_utf8(host.stdout().to_vec()).unwrap())
    }

    const CANVAS: &[u8] = include_bytes!("../../../../fixtures/android/canvas.agcb");
    const TOUCHES: &str = "Event.Down(0, 1.5, 2.0)\nEvent.Up(0, -1.0, -1.0)\nEvent.Idle\n";
    const SHAPES: &[u8] = include_bytes!("../../../../fixtures/ios/shapes.agcb");
    const SCENE: &[u8] = include_bytes!("../../../../fixtures/ios/scene.agcb");

    #[test]
    fn a_program_draws_frames_and_hears_the_touches() {
        let touched = AtomicBool::new(false);
        let (result, output) = play(CANVAS, |window, _| {
            // Before the first frame is taken: the second one waits for that,
            // and the program reads the events after it.
            if !touched.swap(true, Relaxed) {
                window.touch(Touch::Down, 1 << 40, 1.5, 2.0);
                window.touch(Touch::Taken, 1 << 40, 0.0, 0.0);
            }
            true
        });
        assert_eq!(result, Ok(0));
        assert_eq!(output, TOUCHES);
    }

    /// The app goes to the background in the first turn, with a finger down, and
    /// comes back once its frame is taken: no other turn starts before that.
    #[test]
    fn a_hidden_program_stands_still_and_its_touches_end() {
        let window = Window::new((400.0, 800.0), |_| {});
        let (first, ran_hidden) = (Cell::new(true), Cell::new(false));
        let draws = || {
            ran_hidden.set(ran_hidden.get() || window.hidden());
            if first.replace(false) {
                window.touch(Touch::Down, 1, 1.5, 2.0);
                window.hide(true);
            }
            true
        };
        let mut host = FakeHost::new();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut frames = 0;
                while !window.ended() {
                    std::thread::yield_now();
                    let Some(frame) = window.peek() else { continue };
                    window.take_matching(&frame);
                    frames += 1;
                    if frames == 1 {
                        (0..10_000).for_each(|_| std::thread::yield_now());
                        window.hide(false);
                    }
                }
            });
            let _end = End(&window);
            run(CANVAS, &mut host, &window, &assets(), &no_store(), &draws)
        });
        assert!(!ran_hidden.into_inner());
        assert_eq!(result, Ok(0));
        assert_eq!(host.stdout(), TOUCHES.as_bytes());
    }

    #[test]
    fn a_program_goes_on_after_a_frame_that_is_not_shown() {
        let (result, output) = play(SHAPES, |_, words| words[2] != TEXT);
        assert_eq!((result, output.as_str()), (Ok(3), "shown\n"));
    }

    /// The frames have five times the room that all images may take.
    #[test]
    fn a_program_loads_pictures_and_hears_of_those_it_cannot() {
        let frames = AtomicUsize::new(0);
        let pictures = include_bytes!("../../../../fixtures/ios/pictures.agcb");
        let takes = |_: &Window, _: &[u32]| {
            frames.fetch_add(1, Relaxed);
            true
        };
        let (result, output) = play_while(pictures, takes, &|| frames.load(Relaxed) < 20);
        assert_eq!(result, Err(NO_RENDERER.to_string()));
        let expected = include_str!("../../../../fixtures/ios/pictures.stdout");
        let said: Vec<_> = output.lines().filter(|line| *line != "shown").collect();
        assert_eq!(said, expected.lines().collect::<Vec<_>>());
    }

    /// The second run starts over the same folder, as in the check of the
    /// simulator. The first one is in the middle of its writes at its end.
    #[test]
    fn a_program_finds_what_it_kept() {
        let bytes = include_bytes!("../../../../fixtures/ios/kept.agcb");
        let store = kept("program");
        for expected in [
            include_str!("../../../../fixtures/ios/kept.stdout"),
            include_str!("../../../../fixtures/ios/kept-again.stdout"),
        ] {
            let frames = AtomicUsize::new(0);
            let takes = |_: &Window, _: &[u32]| {
                frames.fetch_add(1, Relaxed);
                true
            };
            let draws = || frames.load(Relaxed) < 2;
            let (result, output) = play_with(bytes, takes, &store, &draws);
            assert_eq!((result, &*output), (Err(NO_RENDERER.into()), expected));
        }
    }

    /// The renderer goes away with a frame that it did not take.
    #[test]
    fn a_program_ends_without_its_renderer() {
        let window = Window::new((400.0, 800.0), |_| {});
        let (mut host, draws) = (FakeHost::new(), || window.frame_taken());
        let result = run(SCENE, &mut host, &window, &assets(), &no_store(), &draws);
        assert_eq!(result, Err(NO_RENDERER.to_string()));
        let frame = window.peek().unwrap();
        assert!(frame.scene.is_some());
    }

    /// A parked program looks for the renderer each second, however long its own
    /// wait is, and with none at all.
    #[test]
    fn a_parked_program_hears_that_its_renderer_is_gone() {
        let parked = include_bytes!("../../../../fixtures/ios/parked.agcb");
        let (window, clock) = (Window::new((400.0, 800.0), |_| {}), StdClock::new());
        let canvas = Canvas::new(&window, &clock, None);
        let draws = Cell::new(true);
        let there = || draws.get();
        let scene = Scene::new(&canvas, &there, &|| true);
        let store = no_store();
        with_functions(&canvas, &scene, &Store::new(&store), |registry| {
            let mut turns = Turns {
                vm: Vm::load_with_registry(parked, registry).unwrap(),
                window: &window,
                canvas: &canvas,
                scene: &scene,
                draws: &there,
                stopped: false,
            };
            let mut host = FakeHost::new();
            let mut parks = |event: bool| loop {
                match turns.run(&mut host, TURN_STEPS) {
                    Status::Yielded => {}
                    Status::Waiting(wait) => {
                        let wish = canvas.wish().unwrap();
                        // Not the turn that each `present` ends.
                        if wish.event != Some(Duration::ZERO) {
                            assert_eq!(wish.event.is_some(), event);
                            return wait.until_ns.map(|due| due - host.now_ns());
                        }
                    }
                    end => panic!("{end:?}"),
                }
            };
            let look = Some(LOOK.as_nanos() as u64);
            assert_eq!(parks(true), look);
            window.touch(Touch::Down, 1, 0.0, 0.0);
            assert_eq!(parks(false), look);
            draws.set(false);
            assert!(matches!(
                turns.run(&mut host, TURN_STEPS),
                Status::Finished(_)
            ));
            assert!(turns.stopped);
        });
    }

    #[test]
    fn a_failure_has_its_code() {
        let bytes = include_bytes!("../../../../fixtures/conformance/division-by-zero.agcb");
        let failure = play(bytes, |_, _| true).0.unwrap_err();
        assert!(failure.contains("RUNTIME-DIVISION-BY-ZERO"), "{failure}");
        let failure = play(b"", |_, _| true).0.unwrap_err();
        assert!(failure.starts_with("invalid bytecode"), "{failure}");
    }
}
