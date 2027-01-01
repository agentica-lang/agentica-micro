//! The runs of the VMs of one program over a `Window`.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use micro_canvas::android_canvas::{self, Handler, NO_SCREEN};
use micro_canvas::canvas::{self, Call, Canvas, Over, Pictures};
use micro_canvas::scene::{self, MESH_RESOURCE, Scene};
use micro_hosted::phone::{self, Phone};
use micro_hosted::sound::{self, CLIP_RESOURCE, Sound};
use micro_hosted::store::{self, Store};
use micro_hosted::threads::{Links, News, Threads};
use micro_hosted::{StdClock, heap, with_merged};
use micro_link::Halt;
use micro_ports::{Host, HostCall, HostRegistry, HostRelease, HostValue};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm, Wait};

use crate::window::Window;

const MAX_HEAP: Option<NonZeroUsize> = NonZeroUsize::new(256 * 1024 * 1024);
const VM_LIMIT: (usize, &str) = (
    16,
    "Link: the limit is 16 VMs including the first VM and retained peers",
);

/// How long the first VM waits before it looks whether the renderer is still
/// there.
const LOOK: Duration = Duration::from_secs(1);

pub const NO_RENDERER: &str = "Vulkan does not draw, and nothing else does here";
const NO_WIDGETS: &str = "iOS has no widgets of Android: draw with `Canvas`";

/// What all VMs of the program share.
pub struct Program<H> {
    pub bytes: Vec<u8>,
    pub window: Arc<Window>,
    /// The host of a VM, on its thread.
    pub host: Box<dyn Fn() -> H + Send + Sync>,
    /// Hears why a child failed, and of the tasks whose crash nobody observed.
    pub log: Box<dyn Fn(&str) + Send + Sync>,
}

/// What the app does for the first VM.
pub struct Device<'a> {
    pub pictures: &'a dyn Pictures,
    pub store: &'a dyn store::Ops,
    pub phone: &'a dyn phone::Ops,
    pub sound: &'a dyn sound::Ops,
    /// Whether the renderer is there: the program ends without it.
    pub draws: &'a dyn Fn() -> bool,
}

/// Runs the program to its end and gives its exit code; `Err` has the text of
/// its failure. The VMs that it started are over then.
pub fn run<H: Host + 'static>(program: Program<H>, device: &Device<'_>) -> Result<i32, String> {
    let window = program.window.clone();
    Threads::run(
        program,
        VM_LIMIT,
        Some(Arc::new(move || window.notify())),
        run_child,
        |program, message| (program.log)(message),
        |links, program, news| {
            // Nobody reads it: `notify` wakes the first VM.
            drop(news);
            run_first(links, program, device)
        },
    )
}

fn run_first<H: Host + 'static>(
    links: &Links<Threads<Program<H>>>,
    program: &Program<H>,
    device: &Device<'_>,
) -> Result<i32, String> {
    let (window, draws) = (&*program.window, device.draws);
    let clock = StdClock::new();
    let canvas = Canvas::new(window, &clock, Some(device.pictures));
    let scene = Scene::new(&canvas, draws, &|| true);
    let (store, phone) = (Store::new(device.store), Phone::new(device.phone));
    let sound = Sound::new(device.sound);
    let mut stopped = false;
    let turn = |vm: &mut Vm<'_>, host: &mut H| {
        window.wait_visible();
        if !draws() {
            stopped = true;
            return Status::Finished(Exit::Code(1));
        }
        links.set_now(host.now_ns());
        while let Some(over) = heap::host_io(|| canvas.over()) {
            let (ticket, outcome) = match over {
                Over::Done(ticket) | Over::Idle { ticket, .. } => (ticket, Ok(HostValue::Void)),
                Over::Loaded { ticket, outcome } => (ticket, outcome),
            };
            if let Err(diagnostic) = vm.complete_host(ticket, outcome) {
                return Status::Finished(Exit::Failed(diagnostic));
            }
        }
        vm.run(host, TURN_STEPS)
    };
    let release = |release: HostRelease| {
        canvas.release(release.name, release.id);
        if release.name == MESH_RESOURCE {
            scene.release(release.id);
        }
        if release.name == CLIP_RESOURCE {
            sound.release(release.id);
        }
    };
    let wait = |left: Option<Duration>| {
        let wish = canvas.wish();
        let event = wish.and_then(|wish| wish.event);
        let limit = left.into_iter().chain(event).fold(LOOK, Duration::min);
        window.wait(limit, wish, links.machine().wake());
    };
    let result = with_functions(&canvas, &scene, &store, &phone, &sound, |own| {
        links.with_registry(|link| {
            with_merged(own, link, |registry| {
                run_vm(links, program, &[], registry, turn, release, wait)
            })
        })
    });
    if stopped {
        return Err(NO_RENDERER.into());
    }
    result
}

/// It has no screen, `Store`, `Phone` nor `Sound`, and stands still while the app
/// is hidden.
fn run_child<H: Host + 'static>(
    links: &Links<Threads<Program<H>>>,
    program: &Program<H>,
    args: Vec<String>,
    news: Receiver<News>,
) -> Result<(), String> {
    let machine = links.machine();
    let turn = |vm: &mut Vm<'_>, host: &mut H| {
        program.window.wait_visible_until(|| machine.stopped());
        if machine.stopped() {
            return Status::Yielded;
        }
        links.set_now(host.now_ns());
        vm.run(host, TURN_STEPS)
    };
    without_functions(|own| {
        links.with_registry(|link| {
            with_merged(own, link, |registry| {
                let wait = |left| machine.wait(&news, left);
                run_vm(links, program, &args, registry, turn, |_| {}, wait)
            })
        })
    })?;
    Ok(())
}

/// The calls of `with_functions`, which all fail.
fn without_functions<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    let canvas = canvas::Calls::without_screen();
    let scene = scene::Calls::without_scene();
    let (store, phone) = (store::Calls::without_store(), phone::Calls::without_phone());
    let sound = sound::Calls::without_sound();
    let functions = [
        &canvas.functions()[..],
        &android_canvas::functions([&|_| Err(NO_SCREEN); 5]),
        &scene.functions(),
        &store.functions(),
        &phone.functions(),
        &sound.functions(),
    ]
    .concat();
    body(HostRegistry::new(&functions))
}

fn run_vm<H: Host + 'static>(
    links: &Links<Threads<Program<H>>>,
    program: &Program<H>,
    args: &[String],
    registry: HostRegistry<'_>,
    turn: impl FnMut(&mut Vm<'_>, &mut H) -> Status,
    release: impl FnMut(HostRelease),
    mut wait: impl FnMut(Option<Duration>),
) -> Result<i32, String> {
    let mut host = (program.host)();
    let mut vm = Vm::load_with_registry(&program.bytes, registry)
        .map_err(|error| format!("invalid bytecode: {error}"))?;
    vm.defer_task_summary();
    if let Err(diagnostic) = vm.set_args(args) {
        return Err(vm.diagnostic_text(&diagnostic).into());
    }
    let limit = heap::RunLimit::thread(MAX_HEAP);
    let result = micro_link::drive(
        links,
        &mut vm,
        &mut host,
        || links.machine().stopped(),
        turn,
        release,
        |host, next: Wait| {
            let now = host.now_ns();
            wait(
                next.until_ns
                    .map(|due| Duration::from_nanos(due.saturating_sub(now))),
            );
        },
    );
    drop(limit);
    links.finish(&vm, &result);
    links.machine().join_children();
    // Nobody is left to hear of an output that fails.
    let _ = host.flush_stdout();
    if let Some(crashes) = vm.task_summary() {
        (program.log)(crashes);
    }
    match result {
        Ok(Exit::Failed(diagnostic)) => Err(vm.diagnostic_text(&diagnostic).into()),
        Ok(exit) => Ok(exit.process_code()),
        Err(Halt::Stopped) => Ok(0),
        Err(Halt::Stuck) => {
            let stuck = Diagnostic::new(Code::RuntimeInternal).at(Span(0));
            Err(vm.diagnostic_text(&stuck).into())
        }
    }
}

fn with_functions<R>(
    canvas: &Canvas<'_, Window>,
    scene: &Scene<'_, Window>,
    store: &Store<'_>,
    phone: &Phone<'_>,
    sound: &Sound<'_>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    let widget: Handler<'_> = &|_| Err(NO_WIDGETS);
    let keyboard: Handler<'_> = &|_| Ok(HostCall::Done(HostValue::Void));
    let calls = [widget, widget, widget, keyboard, &vulkan];
    let sound = sound.calls();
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
                        &sound.functions(),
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
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

    use micro_canvas::canvas::Screen;
    use micro_canvas::fingers::Touch;
    use micro_canvas::frame::TEXT;
    use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
    use micro_vulkan::Frames;

    use super::*;
    use crate::pictures::{Assets, Png};
    use crate::store::Kept;
    use crate::store::tests::kept;

    type Said = Arc<Mutex<String>>;

    /// The output of all VMs goes to one text.
    struct Host {
        clock: StdClock,
        line: String,
        said: Said,
    }

    impl Clock for Host {
        fn now_ns(&self) -> u64 {
            self.clock.now_ns()
        }
    }

    impl Memory for Host {
        fn available(&self) -> usize {
            heap::available()
        }
    }

    impl Console for Host {
        fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            heap::host_io(|| self.line.push_str(str::from_utf8(bytes).unwrap()));
            if bytes.ends_with(b"\n") {
                return self.flush_stdout();
            }
            Ok(())
        }

        fn flush_stdout(&mut self) -> Result<(), WriteError> {
            heap::host_io(|| self.said.lock().unwrap().push_str(&self.line));
            self.line.clear();
            Ok(())
        }

        fn write_stderr(&mut self, _: &[u8]) -> Result<(), WriteError> {
            Ok(())
        }

        fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
            StdinRead::Eof
        }
    }

    fn window() -> Arc<Window> {
        Arc::new(Window::new((400.0, 800.0), |_| {}))
    }

    /// The program with what it says and what its children fail with.
    fn program(bytes: &[u8], window: &Arc<Window>) -> (Program<Host>, Said, Said) {
        let (said, failed) = (Said::default(), Said::default());
        let (out, log) = (said.clone(), failed.clone());
        let program = Program {
            bytes: bytes.to_vec(),
            window: window.clone(),
            host: Box::new(move || Host {
                clock: StdClock::new(),
                line: String::new(),
                said: out.clone(),
            }),
            log: Box::new(move |text| log.lock().unwrap().push_str(text)),
        };
        (program, said, failed)
    }

    fn take(said: &Said) -> String {
        std::mem::take(&mut said.lock().unwrap())
    }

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

    /// Hears what it is asked.
    #[derive(Default)]
    struct Speaker(RefCell<Vec<String>>);

    impl Speaker {
        fn note(&self, asked: String) -> i32 {
            self.0.borrow_mut().push(asked);
            self.0.borrow().len() as i32
        }
    }

    impl sound::Player for Speaker {
        fn play(&self, clip: i32, volume: f32, rate: f32) -> i32 {
            self.note(format!("play {clip} {volume} {rate}"))
        }

        fn stop(&self, stream: i32) {
            self.note(format!("stop {stream}"));
        }

        fn unload(&self, clip: i32) {
            self.note(format!("unload {clip}"));
        }

        fn music_volume(&self, _: f32) {}

        fn pause_music(&self, _: bool) {}

        fn stop_music(&self) {}

        fn release(&self) {
            self.note("release".into());
        }
    }

    /// The names say what is wrong with a file.
    impl sound::Ops for Speaker {
        fn load(&self, name: &str) -> i32 {
            match name {
                "sounds/none.wav" => -1,
                "sounds/over.wav" => -2,
                "sounds/long.wav" => -4,
                "sounds/limit.wav" => self.note("load".into()),
                _ => -5,
            }
        }

        fn play_music(&self, name: &str, _: f32, _: bool) -> i32 {
            if name == "sounds/over.ogg" { -2 } else { -1 }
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
        play_with(bytes, takes, &no_store(), &phone("und"), draws)
    }

    fn play_with(
        bytes: &[u8],
        takes: impl Fn(&Window, &[u32]) -> bool + Sync,
        store: &Kept,
        phone: &Phone,
        draws: &dyn Fn() -> bool,
    ) -> (Result<i32, String>, String) {
        let window = window();
        let (program, said, _) = program(bytes, &window);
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
                sound: &Speaker::default(),
                draws,
            };
            run(program, &device)
        });
        (result, take(&said))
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
        let window = window();
        let (program, said, _) = program(CANVAS, &window);
        let (first, ran_hidden) = (Cell::new(true), Cell::new(false));
        let draws = || {
            ran_hidden.set(ran_hidden.get() || window.hidden());
            if first.replace(false) {
                window.touch(Touch::Down, 1, 1.5, 2.0);
                window.hide(true);
            }
            true
        };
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
                sound: &Speaker::default(),
                draws: &draws,
            };
            run(program, &device)
        });
        assert!(!ran_hidden.into_inner());
        assert_eq!(result, Ok(0));
        assert_eq!(take(&said), TOUCHES);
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

    /// It loads 220 clips, and no more than 16 may be there at a time.
    #[test]
    fn a_program_loads_clips_and_lets_them_go() {
        let bytes = include_bytes!("../../../../fixtures/ios/clips.agcb");
        let window = window();
        let speaker = Speaker::default();
        let (program, said, _) = program(bytes, &window);
        let device = Device {
            pictures: &assets(),
            store: &no_store(),
            phone: &phone("und"),
            sound: &speaker,
            draws: &|| window.peek().is_none(),
        };
        assert_eq!(run(program, &device), Err(NO_RENDERER.to_string()));
        let whole = include_str!("../../../../fixtures/ios/clips.stdout");
        assert_eq!(take(&said) + "loaded\nmade\n", whole);
        let asked = speaker.0.into_inner();
        let count = |what: &str| asked.iter().filter(|one| one.starts_with(what)).count();
        assert_eq!(["load", "play", "stop", "unload"].map(count), [20; 4]);
        assert_eq!(asked.last().unwrap(), "release");
    }

    #[test]
    fn vulkan_is_there_and_widgets_are_not_and_a_child_has_neither() {
        let (window, clock) = (window(), StdClock::new());
        let canvas = Canvas::new(&*window, &clock, None);
        let scene = Scene::new(&canvas, &|| true, &|| true);
        let (store, phone) = (no_store(), phone("und"));
        let (store, phone) = (Store::new(&store), phone::Phone::new(&phone));
        let speaker = Speaker::default();
        let sound = Sound::new(&speaker);
        with_functions(&canvas, &scene, &store, &phone, &sound, |registry| {
            without_functions(|refused| {
                let keys = |of: &HostRegistry<'_>| -> Vec<_> {
                    of.functions()
                        .iter()
                        .map(|one| one.key.to_string())
                        .collect()
                };
                assert_eq!(keys(&refused), keys(&registry));
                for function in refused.functions() {
                    assert!((function.call)(vec![]).is_err(), "{}", function.key);
                }
            });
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
        let window = window();
        let draws = || window.frame_taken();
        let device = Device {
            pictures: &assets(),
            store: &no_store(),
            phone: &phone("und"),
            sound: &Speaker::default(),
            draws: &draws,
        };
        let result = run(program(SCENE, &window).0, &device);
        assert_eq!(result, Err(NO_RENDERER.to_string()));
        let frame = window.peek().unwrap();
        assert!(frame.scene.is_some());
    }

    /// A program that waits an hour for an event, or for the place of a frame
    /// that nobody takes, looks for the renderer each second.
    #[test]
    fn a_parked_program_hears_that_its_renderer_is_gone() {
        let bytes = include_bytes!("../../../../fixtures/ios/parked.agcb");
        std::thread::scope(|scope| {
            for touched in [false, true] {
                scope.spawn(move || {
                    let window = window();
                    if touched {
                        window.touch(Touch::Down, 1, 0.0, 0.0);
                    }
                    // It is parked before the last of these turns.
                    let turns = Cell::new(0);
                    let draws = || turns.replace(turns.get() + 1) < 4;
                    let device = Device {
                        pictures: &assets(),
                        store: &no_store(),
                        phone: &phone("und"),
                        sound: &Speaker::default(),
                        draws: &draws,
                    };
                    let result = run(program(bytes, &window).0, &device);
                    assert_eq!(result, Err(NO_RENDERER.to_string()));
                });
            }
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

    const LINK: &[u8] = include_bytes!("../../../../fixtures/ios/link.agcb");

    /// The app is hidden while the children run, and again as the first VM ends:
    /// then they have to stop where they stand still.
    #[test]
    fn a_program_draws_while_its_children_run() {
        const TICK: &str = "a child goes on\n";
        let window = window();
        let (program, said, failed) = program(LINK, &window);
        let heard = |text: &str| said.lock().unwrap().matches(text).count();
        let start = std::time::Instant::now();
        let late = || start.elapsed() > Duration::from_secs(60);
        let until = |mut comes: Box<dyn FnMut() -> bool + '_>| {
            while !late() && !comes() {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let draws = || {
            if heard("over with") > 0 {
                window.hide(true);
                // The children come to their next turns, and the first VM has
                // slept enough to end in this one.
                std::thread::sleep(Duration::from_millis(60));
            }
            !late()
        };
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !window.ended() {
                    match window.peek() {
                        Some(frame) => drop(window.take_matching(&frame)),
                        None => std::thread::yield_now(),
                    }
                }
            });
            scope.spawn(|| {
                for _ in 0..2 {
                    let (frames, ticks) = (heard("shown"), heard(TICK));
                    until(Box::new(|| {
                        heard("shown") > frames + 9 && heard(TICK) > ticks + 2
                    }));
                    window.hide(true);
                    let mut before = usize::MAX;
                    until(Box::new(|| {
                        let now = said.lock().unwrap().len();
                        std::thread::sleep(Duration::from_millis(200));
                        std::mem::replace(&mut before, now) == now
                    }));
                    window.hide(false);
                }
                window.resize((800.0, 400.0));
            });
            let _end = End(&window);
            let device = Device {
                pictures: &assets(),
                store: &no_store(),
                phone: &phone("und"),
                sound: &Speaker::default(),
                draws: &draws,
            };
            run(program, &device)
        });
        let said = take(&said);
        assert_eq!(result, Ok(0), "{said}");
        let expected = include_str!("../../../../fixtures/ios/link.stdout");
        assert!(said.starts_with(expected), "{said}");
        assert!(said.contains("over with 3 children\n"), "{said}");
        let failed = take(&failed);
        for reason in [
            "RUNTIME-INDEX-OUT-OF-RANGE",
            "1 task crash was not observed",
            "RUNTIME-HEAP-LIMIT",
            NO_SCREEN,
        ] {
            assert!(failed.contains(reason), "{reason}: {failed}");
        }
    }

    #[test]
    fn the_children_end_when_the_renderer_is_gone() {
        let window = window();
        let (program, said, _) = program(LINK, &window);
        let draws = || !said.lock().unwrap().contains("goes on");
        let device = Device {
            pictures: &assets(),
            store: &no_store(),
            phone: &phone("und"),
            sound: &Speaker::default(),
            draws: &draws,
        };
        // The first VM waits for a frame to be taken, which nobody does.
        assert_eq!(run(program, &device), Err(NO_RENDERER.to_string()));
        assert!(!take(&said).contains("over with"));
    }

    #[test]
    fn a_call_after_a_hide_has_all_its_time() {
        let bytes = include_bytes!("../../../../fixtures/link/hidden.agcb");
        let window = window();
        let (program, said, _) = program(bytes, &window);
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !window.over() && said.lock().unwrap().matches("ready").count() < 2 {
                    std::thread::yield_now();
                }
                window.hide(true);
                std::thread::sleep(Duration::from_millis(1200));
                window.hide(false);
            });
            let _end = End(&window);
            let device = Device {
                pictures: &assets(),
                store: &no_store(),
                phone: &phone("und"),
                sound: &Speaker::default(),
                draws: &|| true,
            };
            run(program, &device)
        });
        assert_eq!(result, Ok(0));
        assert_eq!(take(&said), "ready\nready\nheard 1\nheard 1\nover");
    }
}
