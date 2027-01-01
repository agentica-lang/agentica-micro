//! The run of one program over a `Window`.

use std::num::NonZeroUsize;
use std::time::Duration;

use micro_canvas::android_canvas::{self, Handler};
use micro_canvas::canvas::{Call, Canvas, Over, Pictures};
use micro_canvas::scene::{MESH_RESOURCE, Scene};
use micro_hosted::phone::{self, Phone};
use micro_hosted::store::{self, Store};
use micro_hosted::{StdClock, heap};
use micro_ports::{Host, HostCall, HostRegistry, HostValue};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm, run_to_end};

use crate::window::Window;

const MAX_HEAP: Option<NonZeroUsize> = NonZeroUsize::new(256 * 1024 * 1024);

/// How long a parked program waits before it looks whether the renderer is
/// still there.
const LOOK: Duration = Duration::from_secs(1);

pub const NO_RENDERER: &str = "Vulkan does not draw, and nothing else does here";
const NO_WIDGETS: &str = "iOS has no widgets of Android: draw with `Canvas`";

/// What the app does for its program.
pub struct Device<'a> {
    pub pictures: &'a dyn Pictures,
    pub store: &'a dyn store::Ops,
    pub phone: &'a dyn phone::Ops,
    /// Whether the renderer is there: the program ends without it.
    pub draws: &'a dyn Fn() -> bool,
}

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
/// its failure.
pub fn run<H: Host>(
    bytes: &[u8],
    host: &mut H,
    window: &Window,
    device: &Device<'_>,
) -> Result<i32, String> {
    let draws = device.draws;
    let clock = StdClock::new();
    let canvas = Canvas::new(window, &clock, Some(device.pictures));
    let scene = Scene::new(&canvas, draws, &|| true);
    let (store, phone) = (Store::new(device.store), Phone::new(device.phone));
    with_functions(&canvas, &scene, &store, &phone, |registry| {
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
    phone: &Phone<'_>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    let widget: Handler<'_> = &|_| Err(NO_WIDGETS);
    let keyboard: Handler<'_> = &|_| Ok(HostCall::Done(HostValue::Void));
    let calls = [widget, widget, widget, keyboard, &vulkan];
    canvas.with_functions(|canvas| {
        scene.with_functions(|scene| {
            store.with_functions(|store| {
                phone.with_functions(|phone| {
                    let functions = [
                        canvas.functions(),
                        &android_canvas::functions(calls),
                        scene.functions(),
                        store.functions(),
                        phone.functions(),
                    ]
                    .concat();
                    body(canvas.with_functions(&functions))
                })
            })
        })
    })
}

/// It always draws, as nothing else does: `false` only says that the program did
/// not ask for it.
fn vulkan(args: Vec<HostValue>) -> Call {
    match args[..] {
        [HostValue::Bool(on)] => Ok(HostCall::Done(HostValue::Bool(on))),
        _ => Err("unexpected arguments"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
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

    /// Hears what it is asked.
    struct Phone {
        language: &'static str,
        clipboard: RefCell<String>,
        asked: RefCell<Vec<String>>,
    }

    fn phone(language: &'static str) -> Phone {
        Phone {
            language,
            clipboard: RefCell::default(),
            asked: RefCell::default(),
        }
    }

    fn give(text: &str, out: &mut [u8]) -> i32 {
        out[..text.len()].copy_from_slice(text.as_bytes());
        text.len() as i32
    }

    impl phone::Ops for Phone {
        fn open_url(&self, url: &str) {
            self.asked.borrow_mut().push(format!("open {url}"));
        }

        fn share_text(&self, text: &str) {
            self.asked.borrow_mut().push(format!("share {text}"));
        }

        fn clipboard_set(&self, text: &str) {
            self.clipboard.replace(text.into());
        }

        fn clipboard_get(&self, out: &mut [u8]) -> i32 {
            give(&self.clipboard.borrow(), out)
        }

        fn language(&self, out: &mut [u8]) -> i32 {
            give(self.language, out)
        }

        fn vibrate(&self, ms: i64) {
            self.asked.borrow_mut().push(format!("vibrate {ms}"));
        }

        fn sensors(&self, on: bool) {
            self.asked.borrow_mut().push(format!("sensors {on}"));
        }

        fn release(&self) {}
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
        play_with(bytes, takes, &no_store(), &phone("und"), draws)
    }

    fn play_with(
        bytes: &[u8],
        takes: impl Fn(&Window, &[u32]) -> bool + Sync,
        store: &Kept,
        phone: &Phone,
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
            let device = Device {
                pictures: &assets(),
                store,
                phone,
                draws,
            };
            run(bytes, &mut host, &window, &device)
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
            let device = Device {
                pictures: &assets(),
                store: &no_store(),
                phone: &phone("und"),
                draws: &draws,
            };
            run(CANVAS, &mut host, &window, &device)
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
            let (result, output) = play_with(bytes, takes, &store, &phone("und"), &draws);
            assert_eq!((result, &*output), (Err(NO_RENDERER.into()), expected));
        }
    }

    /// It starts over for its second step, as in the check of the simulator.
    #[test]
    fn a_program_asks_the_phone() {
        let bytes = include_bytes!("../../../../fixtures/ios/phone.agcb");
        let store = kept("phone");
        let run = |language, last: &str| {
            let phone = phone(language);
            let draws = || {
                phone
                    .asked
                    .borrow()
                    .last()
                    .is_none_or(|asked| asked != last)
            };
            let output = play_with(bytes, |_, _| true, &store, &phone, &draws).1;
            (output, phone.asked.into_inner())
        };
        let (output, asked) = run("tr-TR", "open //example.com");
        let expected = include_str!("../../../../fixtures/ios/phone.stdout");
        assert_eq!(output, format!("{expected}shown\n"));
        assert_eq!(asked[..3], ["sensors true", "vibrate 0", "vibrate 200"]);
        let (output, asked) = run("zh-Hans-CN", "share shared again");
        assert_eq!(output, "step 2 in zh-Hans-CN\nshown\n");
        assert_eq!(asked, ["share shared ñ", "share shared again"]);
    }

    #[test]
    fn vulkan_is_there_and_widgets_are_not() {
        let window = Window::new((400.0, 800.0), |_| {});
        let clock = StdClock::new();
        let canvas = Canvas::new(&window, &clock, None);
        let scene = Scene::new(&canvas, &|| true, &|| true);
        let (store, phone) = (no_store(), phone("und"));
        let (store, phone) = (Store::new(&store), phone::Phone::new(&phone));
        with_functions(&canvas, &scene, &store, &phone, |registry| {
            let call = |key, args| {
                let mut all = registry.functions().iter();
                (all.find(|function| function.key == key).unwrap().call)(args)
            };
            for on in [true, false] {
                let asked = |key| call(key, vec![HostValue::Bool(on)]);
                let answer = HostCall::Done(HostValue::Bool(on));
                assert_eq!(asked("AndroidCanvas.vulkan"), Ok(answer));
                let done = HostCall::Done(HostValue::Void);
                assert_eq!(asked("AndroidCanvas.keyboard"), Ok(done));
            }
            for key in [
                "AndroidCanvas.tree",
                "AndroidCanvas.same_tree",
                "AndroidCanvas.widget",
            ] {
                assert_eq!(call(key, vec![]), Err(NO_WIDGETS));
            }
        });
    }

    /// The renderer goes away with a frame that it did not take.
    #[test]
    fn a_program_ends_without_its_renderer() {
        let window = Window::new((400.0, 800.0), |_| {});
        let (mut host, draws) = (FakeHost::new(), || window.frame_taken());
        let device = Device {
            pictures: &assets(),
            store: &no_store(),
            phone: &phone("und"),
            draws: &draws,
        };
        let result = run(SCENE, &mut host, &window, &device);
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
        let (store, phone) = (no_store(), phone("und"));
        let (store, phone) = (Store::new(&store), phone::Phone::new(&phone));
        with_functions(&canvas, &scene, &store, &phone, |registry| {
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
