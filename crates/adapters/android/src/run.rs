//! The run of one program over a `Surface`.

#[cfg(feature = "profile")]
use std::cell::RefCell;
use std::num::NonZeroUsize;
use std::ops::Deref;
use std::sync::Arc;
#[cfg(feature = "profile")]
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use micro_hosted::threads::{News, Threads};
use micro_hosted::{StdClock, heap};
use micro_link::{Halt, Links};
use micro_ports::{
    Clock, CoarseClock, Console, HostCancel, HostRegistry, HostRelease, Memory, Net, StdinRead,
    WriteError,
};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm};
use micro_vulkan::scene::{self, Scene};

use crate::android_canvas::{self, AndroidCanvas};
use crate::canvas::{self, Pictures as PicturesOps};
use crate::extras::{Ops as PhoneOps, Phone};
use crate::frame;
use crate::gamepad::with_gamepad;
#[cfg(feature = "profile")]
use crate::profile::{self, Profiler};
use crate::sound::{Ops as SoundOps, Sound};
use crate::store::{Ops as StoreOps, Store};
use crate::surface::Surface;

const MAX_HEAP: Option<NonZeroUsize> = NonZeroUsize::new(256 * 1024 * 1024);
const VM_LIMIT: (usize, &str) = (
    16,
    "Link: the limit is 16 VMs including the first VM and retained peers",
);

/// The log of Android cuts a longer entry.
const MAX_LINE: usize = 4000;

/// The program's output goes to the app's log, line by line.
pub(crate) struct AppHost<L> {
    clock: StdClock,
    log: L,
    line: Vec<u8>,
}

impl<L: FnMut(&str)> AppHost<L> {
    fn log_line(&mut self) {
        (self.log)(&String::from_utf8_lossy(&self.line));
        self.line.clear();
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
            for byte in bytes {
                if *byte == b'\n' {
                    self.log_line();
                    continue;
                }
                if self.line.len() == MAX_LINE {
                    // A character that the cut would split, 3 bytes at most,
                    // starts the next entry.
                    let last = self.line.utf8_chunks().last();
                    let cut = MAX_LINE - last.map_or(0, |chunk| chunk.invalid().len());
                    let rest = self.line.split_off(cut);
                    self.log_line();
                    self.line = rest;
                }
                self.line.push(*byte);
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

#[derive(Clone)]
pub enum SurfaceRef {
    Static(&'static Surface),
    Shared(Arc<Surface>),
}

impl Deref for SurfaceRef {
    type Target = Surface;

    fn deref(&self) -> &Surface {
        match self {
            Self::Static(surface) => surface,
            Self::Shared(surface) => surface,
        }
    }
}

impl From<&'static Surface> for SurfaceRef {
    fn from(surface: &'static Surface) -> Self {
        Self::Static(surface)
    }
}

impl From<Arc<Surface>> for SurfaceRef {
    fn from(surface: Arc<Surface>) -> Self {
        Self::Shared(surface)
    }
}

struct AndroidProgram {
    bytes: Vec<u8>,
    surface: SurfaceRef,
    log: Arc<dyn Fn(&str) + Send + Sync>,
    #[cfg(feature = "profile")]
    vms: std::sync::atomic::AtomicUsize,
}

/// Runs the program to its end; `Err` has the text of its failure, or of a
/// task crash that nobody observed. `System.exit` is an end like any other.
#[allow(clippy::too_many_arguments)]
pub fn run(
    bytes: &[u8],
    surface: impl Into<SurfaceRef>,
    net: Option<&dyn Net>,
    store: Option<&dyn StoreOps>,
    sound: Option<&dyn SoundOps>,
    pictures: Option<&dyn PicturesOps>,
    phone: Option<&dyn PhoneOps>,
    log: Arc<dyn Fn(&str) + Send + Sync>,
) -> Result<(), String> {
    let surface = surface.into();
    let notify_surface = surface.clone();
    let program = AndroidProgram {
        bytes: bytes.to_vec(),
        surface,
        log,
        #[cfg(feature = "profile")]
        vms: Default::default(),
    };
    Threads::run(
        program,
        VM_LIMIT,
        Some(Arc::new(move || notify_surface.notify())),
        run_child,
        |program, message| (program.log)(message),
        |links, program, _| run_first(links, program, net, store, sound, pictures, phone),
    )
}

/// One registry out of two, with both cancel hooks (the first hears its
/// tickets as abandoned with no outcome, as in `with_combined_registry`).
pub(crate) fn with_merged<R>(
    first: HostRegistry<'_>,
    second: HostRegistry<'_>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    let functions: Vec<_> = first
        .functions()
        .iter()
        .chain(second.functions())
        .copied()
        .collect();
    let first_cancel = first.cancel_hook();
    let second_cancel = second.cancel_hook();
    let cancel = |cancel: HostCancel| {
        if let Some(hook) = first_cancel {
            hook(HostCancel {
                ticket: cancel.ticket,
                outcome: None,
            });
        }
        if let Some(hook) = second_cancel {
            hook(cancel);
        }
    };
    body(first.with_functions(&functions).on_cancel(&cancel))
}

/// The registry of a VM with no screen.
fn without_screen<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    android_canvas::without_screen(|canvas| {
        scene::without_scene(|scene| {
            with_merged(canvas, scene, |merged| {
                with_gamepad(None, |gamepad| with_merged(merged, gamepad, body))
            })
        })
    })
}

fn with_combined_registry<R>(
    links: &Links<Threads<AndroidProgram>>,
    first_registry: HostRegistry<'_>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    links.with_registry(|link_registry| {
        let functions: Vec<_> = first_registry
            .functions()
            .iter()
            .chain(link_registry.functions())
            .copied()
            .collect();
        let first_cancel = first_registry.cancel_hook();
        let link_cancel = link_registry.cancel_hook();
        let cancel = |cancel: HostCancel| {
            if let Some(hook) = first_cancel {
                hook(HostCancel {
                    ticket: cancel.ticket,
                    outcome: None,
                });
            }
            if let Some(hook) = link_cancel {
                hook(cancel);
            }
        };
        body(link_registry.with_functions(&functions).on_cancel(&cancel))
    })
}

fn finish_run(
    vm: &Vm<'_>,
    host: &mut AppHost<impl FnMut(&str)>,
    result: Result<Exit, Halt>,
) -> Result<(), String> {
    if !host.line.is_empty() {
        host.log_line();
    }
    match result {
        Ok(Exit::Code(_)) => vm.task_summary().map_or(Ok(()), |text| Err(text.into())),
        Ok(Exit::Failed(d)) => Err(vm.diagnostic_text(&d).into_owned()),
        Err(Halt::Stopped) => Ok(()),
        Err(Halt::Stuck) => {
            let d = Diagnostic::new(Code::RuntimeInternal).at(Span(0));
            Err(vm.diagnostic_text(&d).into_owned())
        }
    }
}

struct Launch<'a> {
    args: &'a [String],
    net: Option<&'a dyn Net>,
}

fn run_vm<'a>(
    links: &Links<Threads<AndroidProgram>>,
    program: &'a AndroidProgram,
    launch: Launch<'_>,
    registry: HostRegistry<'_>,
    turn: impl FnMut(&mut Vm<'_>, &mut AppHost<&'a (dyn Fn(&str) + Send + Sync)>) -> Status,
    release: impl FnMut(HostRelease),
    wait: impl FnMut(&mut AppHost<&'a (dyn Fn(&str) + Send + Sync)>, micro_vm::Wait),
) -> Result<(), String> {
    let mut host = AppHost {
        clock: StdClock::new(),
        log: &*program.log,
        line: Vec::new(),
    };
    let mut vm = Vm::load_with_registry(&program.bytes, registry)
        .map_err(|e| format!("invalid bytecode: {e}"))?;
    // A program compiled against the older Canvas (`Event` touches with
    // no pointer id) would load and draw, then fail with RUNTIME-HOST at
    // its first touch, because the registry now lends it another shape.
    // Refuse it here instead, where the fix is obvious. This recognizes
    // that previous shape specifically; it is no general ABI check (it
    // does not look at the field types or the other variants): a
    // hand-copied declaration with the same arities but another shape
    // still fails late with RUNTIME-HOST, and the loader trusts the
    // pinned compiler.
    if vm.uses_host("Canvas.event")
        && ["Down", "Move", "Up"]
            .iter()
            .any(|tag| vm.variant_arity("Event", canvas::EVENT_VARIANTS, tag) != Some(3))
    {
        return Err("the program was compiled against an older \
                    boards/android/canvas.agc: recompile against the current \
                    boards/android/canvas.agc"
            .into());
    }
    if let Some(net) = launch.net {
        vm.set_net(net);
    }
    vm.defer_task_summary();
    if let Err(d) = vm.set_args(launch.args) {
        return Err(vm.diagnostic_text(&d).into_owned());
    }
    program
        .surface
        .wait_visible_until(|| links.machine().stopped());
    #[cfg(feature = "profile")]
    let shared = || program.vms.load(Relaxed) > 1;
    #[cfg(feature = "profile")]
    let folder = profile::folder(&std::fs::read("/proc/self/cmdline").unwrap_or_default());
    #[cfg(feature = "profile")]
    let profiler = RefCell::new(Profiler::new(
        program.vms.fetch_add(1, Relaxed) + 1,
        launch.args,
        &folder,
        &|| crate::jni::property(c"debug.agentica.profile"),
        &shared,
        &*program.log,
    ));
    #[cfg(feature = "profile")]
    let (mut turn, mut wait) = (turn, wait);
    #[cfg(feature = "profile")]
    let turn = |vm: &mut Vm<'_>, host: &mut AppHost<&'a (dyn Fn(&str) + Send + Sync)>| {
        profiler.borrow_mut().turn(vm, host, &mut turn)
    };
    #[cfg(feature = "profile")]
    let wait = |host: &mut AppHost<&'a (dyn Fn(&str) + Send + Sync)>, next: micro_vm::Wait| {
        let next = profiler.borrow().until_poll(next);
        wait(host, next);
    };
    let limit = heap::RunLimit::thread(MAX_HEAP);
    let result = micro_link::drive(
        links,
        &mut vm,
        &mut host,
        || links.machine().stopped(),
        turn,
        release,
        wait,
    );
    drop(limit);
    #[cfg(feature = "profile")]
    profiler.borrow_mut().close(&mut vm, &host);
    links.finish(&vm, &result);
    links.machine().join_children();
    finish_run(&vm, &mut host, result)
}

fn run_first(
    links: &Links<Threads<AndroidProgram>>,
    program: &AndroidProgram,
    net: Option<&dyn Net>,
    store: Option<&dyn StoreOps>,
    sound: Option<&dyn SoundOps>,
    pictures: Option<&dyn PicturesOps>,
    phone: Option<&dyn PhoneOps>,
) -> Result<(), String> {
    let surface = &*program.surface;
    let clock = StdClock::new();
    let screen = AndroidCanvas::new(surface, &clock, pictures);
    let had_vulkan = || screen.had_vulkan();
    let scene = Scene::new(&screen.canvas, &micro_vulkan::wanted, &had_vulkan);
    let sound = sound.map(Sound::new);
    let phone = phone.map(Phone::new);
    let result = screen.with_functions(|canvas_registry| {
        let run_with: &dyn for<'r> Fn(HostRegistry<'r>) -> Result<(), String> = &|first_registry| {
            with_combined_registry(links, first_registry, |registry| {
                run_vm(
                    links,
                    program,
                    Launch { args: &[], net },
                    registry,
                    |vm, host| {
                        surface.wait_visible();
                        while let Some((ticket, outcome)) = heap::host_io(|| screen.over()) {
                            if let Err(d) = vm.complete_host(ticket, outcome) {
                                return Status::Finished(Exit::Failed(d));
                            }
                        }
                        vm.run(host, TURN_STEPS)
                    },
                    |release| {
                        screen.canvas.release(release.name, release.id);
                        if release.name == scene::MESH_RESOURCE {
                            scene.release(release.id);
                        }
                        if release.name == crate::sound::CLIP_RESOURCE
                            && let Some(sound) = &sound
                        {
                            sound.release(release.id);
                        }
                    },
                    |host, wait| {
                        if wait.net && surface.has_news() {
                            return;
                        }
                        let now = host.now_ns();
                        if wait.until_ns.is_some_and(|due| now >= due) {
                            return;
                        }
                        let wish = screen.canvas.wish();
                        let limit = wait
                            .until_ns
                            .map(|due| Duration::from_nanos(due.saturating_sub(now)));
                        surface.wait(limit, wish, wait.net, Some(links.machine().wake()));
                    },
                )
            })
        };
        let with_phone: &dyn Fn(HostRegistry<'_>) -> Result<(), String> =
            &|merged: HostRegistry<'_>| match &phone {
                Some(phone) => phone
                    .with_functions(|phone_registry| with_merged(merged, phone_registry, run_with)),
                None => crate::extras::without_phone(|phone_registry| {
                    with_merged(merged, phone_registry, run_with)
                }),
            };
        let with_sound: &dyn Fn(HostRegistry<'_>) -> Result<(), String> =
            &|merged: HostRegistry<'_>| match &sound {
                Some(sound) => sound.with_functions(|sound_registry| {
                    with_merged(merged, sound_registry, with_phone)
                }),
                None => crate::sound::without_sound(|sound_registry| {
                    with_merged(merged, sound_registry, with_phone)
                }),
            };
        let with_scene: &dyn Fn(HostRegistry<'_>) -> Result<(), String> =
            &|merged: HostRegistry<'_>| {
                scene.with_functions(|scene| {
                    with_merged(merged, scene, |merged| {
                        with_gamepad(Some(surface), |gamepad| {
                            with_merged(merged, gamepad, with_sound)
                        })
                    })
                })
            };
        // `NetRandom` is stateless, so the first VM and every child get
        // the real source: `/dev/urandom` read from this process.
        micro_hosted::random::with_functions(|random| match store {
            Some(ops) => Store::new(ops).with_functions(|store_registry| {
                with_merged(canvas_registry, store_registry, |merged| {
                    with_merged(merged, HostRegistry::new(random), with_scene)
                })
            }),
            None => crate::store::without_store(|store_registry| {
                with_merged(canvas_registry, store_registry, |merged| {
                    with_merged(merged, HostRegistry::new(random), with_scene)
                })
            }),
        })
    });
    if let Some(phone) = &phone {
        phone.release();
    }
    result
}

fn run_child(
    links: &Links<Threads<AndroidProgram>>,
    program: &AndroidProgram,
    args: Vec<String>,
    news: Receiver<News>,
) -> Result<(), String> {
    let surface = &*program.surface;
    micro_hosted::random::with_functions(|random| {
        without_screen(|canvas_registry| {
            crate::store::without_store(|store_registry| {
                with_merged(canvas_registry, store_registry, |merged_registry| {
                    with_merged(
                        merged_registry,
                        HostRegistry::new(random),
                        |merged_registry| {
                            crate::sound::without_sound(|sound_registry| {
                                with_merged(merged_registry, sound_registry, |merged_registry| {
                                    crate::extras::without_phone(|phone_registry| {
                                        with_merged(
                                            merged_registry,
                                            phone_registry,
                                            |first_registry| {
                                                with_combined_registry(
                                                    links,
                                                    first_registry,
                                                    |registry| {
                                                        run_vm(
                                                            links,
                                                            program,
                                                            Launch {
                                                                args: &args,
                                                                net: None,
                                                            },
                                                            registry,
                                                            |vm, host| {
                                                                surface.wait_visible_until(|| {
                                                                    links.machine().stopped()
                                                                });
                                                                if links.machine().stopped() {
                                                                    return Status::Yielded;
                                                                }
                                                                vm.run(host, TURN_STEPS)
                                                            },
                                                            |_| {},
                                                            |host, wait| {
                                                                let now = host.now_ns();
                                                                match wait.until_ns {
                                                                    Some(due) if now >= due => {
                                                                        return;
                                                                    }
                                                                    Some(due) => {
                                                                        let limit =
                                                                            Duration::from_nanos(
                                                                                due.saturating_sub(
                                                                                    now,
                                                                                ),
                                                                            );
                                                                        let _ = news
                                                                            .recv_timeout(limit);
                                                                    }
                                                                    None => {
                                                                        let _ = news.recv();
                                                                    }
                                                                }
                                                                links.machine().wake().received();
                                                            },
                                                        )
                                                    },
                                                )
                                            },
                                        )
                                    })
                                })
                            })
                        },
                    )
                })
            })
        })
    })
}

/// The frame that shows a failure: its lines, wrapped to the width and cut
/// to the rows that fit. A size of 0 is a screen with no layout yet.
pub fn failure_frame(message: &str, (width, height): (f32, f32)) -> Vec<u32> {
    const SIZE: f64 = 12.0;
    const ROW: f64 = SIZE * 1.5;
    const TOP: f64 = 48.0;
    let height = if height > 0.0 { height.into() } else { 400.0 };
    let columns = ((f64::from(width) - 32.0) / (SIZE * 0.55)).clamp(20.0, 400.0) as usize;
    let rows = ((height - TOP) / ROW - 1.0).clamp(0.0, 100.0) as usize;
    let mut words = Vec::new();
    frame::clear(&mut words, 0xff1a_0c0c);
    let mut y = TOP;
    let mut put = |color, line: &str| {
        frame::text(&mut words, [16.0, y, SIZE, 0.0], color, line);
        y = (y + ROW).min(height - SIZE / 2.0);
    };
    put(0xffff_6b6b, "The program failed");
    let parts = message.lines().flat_map(|line| {
        let chars: Vec<char> = line.chars().take(columns * rows).collect();
        let parts = chars.chunks(columns).map(String::from_iter);
        parts.collect::<Vec<_>>()
    });
    for part in parts.take(rows) {
        put(0xffff_ffff, &part);
    }
    put(0xff9a_9aa5, "Go back to close");
    words
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, TryRecvError, channel};

    use super::*;
    use crate::surface::{Event, Frame, Taken};
    use micro_canvas::event::{MAX_PASTE, MAX_TEXT};

    const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/canvas.agcb");

    #[cfg(feature = "profile")]
    pub(crate) fn app_host<L: FnMut(&str)>(log: L) -> AppHost<L> {
        AppHost {
            clock: StdClock::new(),
            log,
            line: Vec::new(),
        }
    }

    struct End<'a>(&'a Surface);

    impl Drop for End<'_> {
        fn drop(&mut self) {
            self.0.end();
        }
    }

    /// Runs `bytes` with `ui` on another thread, which also gets the log.
    /// The surface ends with the run, also when it panics.
    pub fn play_with<T: Send>(
        bytes: &[u8],
        ui: impl FnOnce(&Surface, Receiver<String>) -> T + Send,
    ) -> (Result<(), String>, T, Vec<String>) {
        let surface = Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            let (lines, seen) = channel();
            let ui_surface = Arc::clone(&surface);
            let ui = scope.spawn(move || ui(&ui_surface, seen));
            let end = End(&surface);
            let log_out = Arc::clone(&log);
            let send = lines.clone();
            let result = run(
                bytes,
                Arc::clone(&surface),
                None,
                None,
                None,
                None,
                None,
                Arc::new(move |line| {
                    log_out.lock().unwrap().push(line.to_string());
                    let _ = send.send(line.to_string());
                }),
            );
            drop((end, lines));
            let ui_result = ui.join().unwrap();
            let log = std::mem::take(&mut *log.lock().unwrap());
            (result, ui_result, log)
        })
    }

    /// Takes each frame until the end and answers the first with `events`.
    fn drain(surface: &Surface, events: &[Event]) -> Vec<Vec<u32>> {
        let mut frames = Vec::new();
        let mut answered = false;
        loop {
            // The answer goes with the take, in its lock: the take
            // releases the program parked in `present`.
            let answer = if answered { &[][..] } else { events };
            match surface.take_answering(answer) {
                Taken::Frame(frame) => {
                    answered = true;
                    frames.push(frame.words.clone());
                }
                Taken::Nothing => std::thread::yield_now(),
                Taken::Ended => return frames,
            }
        }
    }

    fn play(bytes: &[u8], events: &[Event]) -> (Result<(), String>, Vec<Vec<u32>>, Vec<String>) {
        play_with(bytes, |surface, _| drain(surface, events))
    }

    #[test]
    fn a_program_draws_frames_and_reads_input() {
        let (result, frames, log) = play(
            PROGRAM,
            &[
                Event::Down(7, 1.5, 2.0),
                Event::Up(9, 3.0, 4.0),
                Event::Back,
            ],
        );
        assert_eq!(result, Ok(()));
        let words: Vec<u32> = include_str!("../../../../fixtures/android/canvas.frame")
            .split_whitespace()
            .map(|word| u32::from_str_radix(word, 16).unwrap())
            .collect();
        assert_eq!(frames, [words, vec![1, 0xff00_0000]]);
        assert_eq!(
            log,
            [
                "Event.Down(7, 1.5, 2.0)",
                "Event.Up(9, 3.0, 4.0)",
                "Event.Back",
                "Event.Idle"
            ]
        );
    }

    /// The `canvas.agcb` of `main` before `Event` gained its pointer
    /// id: it must be refused at the start, not at its first touch.
    #[test]
    fn an_old_event_program_is_refused_at_the_start() {
        const OLD: &[u8] = include_bytes!("../../../../fixtures/android/canvas-old-event.agcb");
        let (result, frames, log) = play(OLD, &[Event::Down(0, 1.0, 1.0)]);
        let failure = result.unwrap_err();
        assert!(
            failure.contains("recompile against the current boards/android/canvas.agc"),
            "{failure} {log:?}"
        );
        assert!(!failure.contains("RUNTIME-HOST"), "{failure}");
        assert!(frames.is_empty(), "{frames:?}");
    }

    /// A program with its own one-variant `Event` beside the current
    /// Canvas one is not the old program: it runs, and its touches are
    /// read as the current ones.
    #[test]
    fn a_program_with_its_own_event_is_not_refused() {
        const TWO: &[u8] = include_bytes!("../../../../fixtures/android/two-events.agcb");
        // Many times over: the answer to the first frame must land
        // before the take releases the parked present, every time.
        for _ in 0..100 {
            let (result, frames, log) = play(TWO, &[Event::Down(4, 5.0, 6.0)]);
            assert_eq!(result, Ok(()));
            assert_eq!(frames, [vec![1, 0xff00_0000]]);
            assert_eq!(log, ["Event.Only(3)", "Event.Down(4, 5.0, 6.0)"]);
        }
    }

    /// `Vm::variant_arity` over the parsed tables: the `canvas.agcb` of
    /// `main` has 2-field touches, the current one has 3, and neither
    /// has the variants or owners that are not there.
    #[test]
    fn variant_arity_tells_the_old_event_from_the_new() {
        let surface = Surface::new();
        let clock = StdClock::new();
        let canvas = AndroidCanvas::new(&surface, &clock, None);
        let arity = |bytes: &[u8], owner: &str, variants: usize, tag: &str| {
            canvas.with_functions(|registry| {
                let vm = Vm::load_with_registry(bytes, registry).expect("load");
                vm.variant_arity(owner, variants, tag)
            })
        };
        let new = include_bytes!("../../../../fixtures/android/canvas.agcb");
        assert_eq!(arity(new, "Event", canvas::EVENT_VARIANTS, "Down"), Some(3));
        assert_eq!(
            arity(new, "Event", canvas::EVENT_VARIANTS, "Widget"),
            Some(5)
        );
        assert_eq!(arity(new, "Event", canvas::EVENT_VARIANTS, "Nope"), None);
        assert_eq!(arity(new, "Event", 1, "Down"), None);
        let old = include_bytes!("../../../../fixtures/android/canvas-old-event.agcb");
        // The old Event has ten variants, 2-field touches; under the
        // current count it is not there at all, which is how the refusal
        // above recognizes it.
        assert_eq!(arity(old, "Event", canvas::EVENT_VARIANTS, "Down"), None);
        assert_eq!(arity(old, "Event", 10, "Down"), Some(2));
        assert_eq!(arity(old, "Nope", canvas::EVENT_VARIANTS, "Down"), None);
        // A program's own one-variant Event beside the Canvas one.
        let two = include_bytes!("../../../../fixtures/android/two-events.agcb");
        assert_eq!(arity(two, "Event", 1, "Only"), Some(1));
        assert_eq!(arity(two, "Event", canvas::EVENT_VARIANTS, "Down"), Some(3));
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
    fn an_image_lives_while_the_program_or_the_screen_has_it() {
        let next = |surface: &Surface, log: &Receiver<String>| {
            while surface.frame_taken() && log.try_recv() != Err(TryRecvError::Disconnected) {
                std::thread::yield_now();
            }
            surface.take();
            surface.image(0).map(|image| image.pixels.clone())
        };
        let (result, (shown, cleared), _) = play_with(PROGRAM, |surface, log| {
            let images = (next(surface, &log), next(surface, &log));
            drain(surface, &[]);
            images
        });
        let (red, green) = (0xffff_0000, 0x8000_ff00);
        assert_eq!(result, Ok(()));
        assert_eq!(shown, Some(vec![0, red, green, red, 0, green]));
        assert_eq!(cleared, None);
    }

    /// Forty dropped images would be nine times the limit. Four fit at a
    /// time, and the frame on the screen holds one of them.
    #[test]
    fn images_have_a_limit_and_whole_rows() {
        let bytes = include_bytes!("../../../../fixtures/android/images.agcb");
        let (result, frames, log) = play(bytes, &[]);
        assert_eq!(frames.len(), 40);
        let refused = |text: &str| {
            let errors = log.iter().filter(|line| line.starts_with("error("));
            errors.filter(|line| line.contains(text)).count()
        };
        assert_eq!(refused("an image needs whole rows"), 5, "{log:?}");
        assert_eq!(refused("past the end of the palette"), 1, "{log:?}");
        assert_eq!(log[0], "dropped");
        assert_eq!(log.last().map(String::as_str), Some("held 3"));
        let failure = result.unwrap_err();
        assert!(failure.contains("RUNTIME-HOST"), "{failure}");
        assert!(failure.contains("more than 17 MiB"), "{failure}");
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
        let lines = frame::MAX_WORDS / 7;
        assert_eq!(frames[0].len(), lines * 7);
    }

    /// A sprite is 14 words: with 8 already spent the last one fits in
    /// exactly the words that are left, and the frame is full.
    #[test]
    fn a_sprite_fits_in_exactly_the_words_left() {
        let bytes = include_bytes!("../../../../fixtures/android/sprite-fit.agcb");
        let (result, frames, log) = play(bytes, &[]);
        assert_eq!(result, Ok(()));
        assert!(
            log.iter().any(|line| line.contains("RUNTIME-HOST")),
            "{log:?}"
        );
        assert_eq!(frames[0].len(), frame::MAX_WORDS);
    }

    /// With nothing spent first, 8 words are left over and a sprite
    /// (14 words) is refused whole: the frame stops 8 short.
    #[test]
    fn a_sprite_needs_all_its_words() {
        let bytes = include_bytes!("../../../../fixtures/android/sprite-no-fit.agcb");
        let (result, frames, log) = play(bytes, &[]);
        assert_eq!(result, Ok(()));
        assert!(
            log.iter().any(|line| line.contains("RUNTIME-HOST")),
            "{log:?}"
        );
        assert_eq!(frames[0].len(), frame::MAX_WORDS - 8);
    }

    /// A source rect component past the `i32` range (4294967297, which
    /// would wrap to 1 as a `u32`) goes out as -1 in its word: the
    /// painter refuses a negative origin or size and draws nothing,
    /// instead of drawing the wrapped rect.
    #[test]
    fn an_out_of_range_source_rect_goes_out_as_minus_one() {
        let bytes = include_bytes!("../../../../fixtures/android/sprite-wrap.agcb");
        let (result, frames, _) = play(bytes, &[]);
        assert_eq!(result, Ok(()));
        assert_eq!(frames.len(), 1);
        // Two sprites of 14 words: op, id, columns, rows, src_x, src_y, src_w, src_h, ...
        assert_eq!(frames[0].len(), 28);
        assert_eq!(frames[0][4], u32::MAX, "src_x of the first sprite");
        assert_eq!(frames[0][6], 1, "src_w of the first sprite");
        assert_eq!(frames[0][14 + 4], 0, "src_x of the second sprite");
        assert_eq!(frames[0][14 + 6], u32::MAX, "src_w of the second sprite");
    }

    /// `cell` gives the words that the same `sprite_atlas` does, also when the
    /// program has dropped the image; the frame of what shows nothing is empty.
    #[test]
    fn a_cell_is_a_part_of_its_sheet() {
        let bytes = include_bytes!("../../../../fixtures/android/cells.agcb");
        let (result, frames, log) = play(bytes, &[]);
        let [sprites, cells, nothing] = &frames[..] else {
            panic!("{log:?}");
        };
        assert_eq!(cells.len(), 2 + 6 * 14);
        assert_eq!(cells, sprites);
        assert_eq!(nothing.len(), 2);
        let errors = log.iter().filter(|line| line.starts_with("error("));
        let refused = errors.filter(|line| line.contains("RUNTIME-HOST"));
        assert_eq!(refused.count(), 14);
        assert_eq!(log.last().map(String::as_str), Some("held 1024"));
        let failure = result.unwrap_err();
        assert!(failure.contains("RUNTIME-HOST"), "{failure}");
        assert!(failure.contains("up to 1024 sheets"), "{failure}");
    }

    /// A layer gives the words of the same shapes drawn directly, moved and
    /// scaled, also from inside another one; the numbers of the fixture are
    /// exact in both ways. What a layer does not take ends its recording and
    /// leaves the frame as it was.
    #[test]
    fn a_layer_is_its_drawings_moved_and_scaled() {
        let bytes = include_bytes!("../../../../fixtures/android/layers.agcb");
        let (result, mut frames, log) = play(bytes, &[]);
        assert_eq!(frames.len(), 8, "{log:?}");
        // The numbers of the images, a new one for each direct picture.
        for frame in &mut frames[..6] {
            for at in [9, 23] {
                assert_eq!(frame[at], frame::SPRITE);
                frame[at + 1] = 0;
            }
        }
        for direct in [0, 2, 4] {
            assert_eq!(frames[direct], frames[direct + 1], "{direct}");
        }
        assert_eq!(frames[6].len(), 2);
        let nine = 9.0_f32.to_bits();
        let circle = [1, 0xFF20_3040, frame::CIRCLE, nine, nine, nine, 9];
        assert_eq!(frames[7], circle);
        let errors = log.iter().filter(|line| line.starts_with("error("));
        let refused = errors.filter(|line| line.contains("RUNTIME-HOST"));
        assert_eq!(refused.count(), 5);
        assert!(log.contains(&"dropped".to_string()));
        assert_eq!(log.last().map(String::as_str), Some("held 5"));
        let failure = result.unwrap_err();
        assert!(failure.contains("RUNTIME-HOST"), "{failure}");
        assert!(failure.contains("more than 1 MiB"), "{failure}");
    }

    #[test]
    fn only_one_task_presents_until_it_is_cancelled() {
        let bytes = include_bytes!("../../../../fixtures/android/two-tasks.agcb");
        let (result, frames, _) = play_with(bytes, |surface, log| {
            log.iter().find(|line| line == "Cancelled");
            drain(surface, &[])
        });
        assert!(result.unwrap_err().contains("RUNTIME-HOST"));
        assert_eq!(frames, [[1, 5], [1, 7]]);
    }

    const PRESENT: &[u8] = include_bytes!("../../../../fixtures/android/present.agcb");

    /// What the program says until it has no more to do. Each answer takes
    /// it a turn, and ten turns are more than any step of the programs needs.
    fn says(surface: &Surface, log: &Receiver<String>) -> Vec<String> {
        let mut said = Vec::new();
        for _ in 0..10 {
            surface.push(Event::Enter);
            said.extend(log.iter().take_while(|line| line != "Event.Enter"));
        }
        said
    }

    #[test]
    fn present_waits_only_while_the_frame_before_does() {
        let (result, (said, frames), _) = play_with(PRESENT, |surface, log| {
            let mut frames = Vec::new();
            let mut take = || {
                if let Taken::Frame(frame) = surface.take() {
                    frames.push(frame.words.clone());
                }
                says(surface, &log)
            };
            let said = [
                says(surface, &log),
                take(),
                // The third frame has its place, and is not taken.
                take(),
                take(),
                take(),
            ];
            frames.extend(drain(surface, &[]));
            (said, frames)
        });
        assert_eq!(result, Ok(()));
        let none: [&str; 0] = [];
        assert_eq!(said[0], ["one"]);
        assert_eq!(said[1], ["two"]);
        assert_eq!(said[2], none);
        assert_eq!(said[3], ["three", "four"]);
        assert_eq!(said[4], ["vulkan false"]);
        let all: Vec<_> = (1..=500).map(|frame| vec![1, frame]).collect();
        assert_eq!(frames, all);
    }

    #[test]
    fn vulkan_answers_in_its_turn_beside_a_task_that_draws() {
        let bytes = include_bytes!("../../../../fixtures/android/vulkan-tasks.agcb");
        let (result, said, _) = play_with(bytes, |surface, log| {
            let mut said = vec![says(surface, &log)];
            for _ in 0..2 {
                surface.take();
                said.push(says(surface, &log));
            }
            drain(surface, &[]);
            said
        });
        assert_eq!(result, Ok(()));
        // The first call is taken back; the second is for after frame 2.
        assert_eq!(said[0], ["vulkan false"]);
        assert_eq!(said[1], ["frame 2"]);
        assert_eq!(said[2], ["vulkan false", "frame 3"]);
    }

    #[test]
    fn the_scene_fixture_goes_on_without_vulkan() {
        let bytes = include_bytes!("../../../../fixtures/android/scene.agcb");
        let (result, frames, log) = play(bytes, &[Event::Down(0, 1.0, 1.0), Event::Back]);
        assert_eq!((result, log), (Ok(()), vec!["vulkan false".to_string()]));
        // The last one has the shapes of `Canvas`, and no mesh.
        assert_eq!(frames.last().unwrap()[..3], [1, 0xFF20_3040, 2]);
    }

    #[test]
    fn a_program_calls_all_of_scene_and_draws_nothing_without_vulkan() {
        let bytes = include_bytes!("../../../../fixtures/android/scene-calls.agcb");
        let (result, _, log) = play(bytes, &[]);
        assert_eq!(log, ["available false"]);
        let error = result.unwrap_err();
        assert!(error.contains("RUNTIME-HOST") && error.contains("3D needs Vulkan"));
    }

    #[test]
    fn a_hidden_app_waits() {
        let (result, (hidden, shown), _) = play_with(PRESENT, |surface, log| {
            says(surface, &log);
            surface.pause(true);
            surface.take();
            let hidden = (0..10_000)
                .filter(|_| {
                    std::thread::yield_now();
                    surface.take() != Taken::Nothing
                })
                .count();
            surface.pause(false);
            (hidden, drain(surface, &[]).len())
        });
        assert_eq!((result, hidden, shown), (Ok(()), 0, 499));
    }

    #[test]
    fn a_timer_falls_due_with_and_without_a_waiting_frame() {
        let bytes = include_bytes!("../../../../fixtures/android/timers.agcb");
        let (result, (slept, frames), log) = play_with(bytes, |surface, log| {
            let slept = (0..10_000_000).any(|_| {
                std::thread::yield_now();
                log.try_recv().is_ok_and(|line| line.ends_with("frame"))
            });
            (slept, drain(surface, &[]))
        });
        assert_eq!((result, slept), (Ok(()), true));
        assert_eq!(log, ["Slept", "Slept beside a frame"]);
        assert_eq!(frames, [Vec::new()]);
    }

    #[test]
    fn a_wait_ends_with_an_event_or_its_time() {
        let bytes = include_bytes!("../../../../fixtures/android/waiting.agcb");
        let (result, _, log) = play_with(bytes, |surface, log| {
            let _ = log.recv();
            surface.push(Event::Enter);
            let _ = (log.recv(), log.recv());
            surface.resize(400.0, 300.0, 800.0);
            surface.resize(400.0, 800.0, 800.0);
            surface.resize(400.0, 300.0, 800.0);
            drain(surface, &[])
        });
        assert!(result.unwrap_err().contains("RUNTIME-HOST"));
        assert_eq!(
            log[..7],
            [
                "beside",
                "Event.Enter",
                "800.0 high",
                "Event.Resize",
                "300.0 high",
                "Event.Idle",
                "again"
            ]
        );
    }

    #[test]
    fn a_crash_nobody_observed_is_a_failure_but_an_exit_is_not() {
        let bytes = include_bytes!("../../../../fixtures/android/task-crash.agcb");
        let (result, _, log) = play(bytes, &[]);
        assert!(result.unwrap_err().contains("not observed; first: "));
        // The cut falls before the character that does not fit whole.
        let pieces: Vec<usize> = log.iter().take(2).map(String::len).collect();
        assert_eq!(pieces, [3999, 2002]);
        assert_eq!(log[..2].concat(), format!("x{}", "é".repeat(3000)));
        assert_eq!(play(bytes, &[Event::Back]).0, Ok(()));
    }

    /// Takes frames until one is of the screen with the text `title`.
    fn shows(surface: &Surface, title: &str) -> Option<Arc<Frame>> {
        const MENU: &str = "Agentica Micro";
        for _ in 0..10_000_000 {
            match surface.take() {
                Taken::Frame(frame) => {
                    let has = |text: &str| {
                        let mut words = Vec::new();
                        frame::text(&mut words, [0.0; 4], 0, text);
                        let words = &words[7..];
                        frame.words.windows(words.len()).any(|at| at == words)
                    };
                    if has(title) && has(MENU) == (title == MENU) {
                        return Some(frame);
                    }
                }
                Taken::Nothing => std::thread::yield_now(),
                Taken::Ended => return None,
            }
        }
        None
    }

    #[test]
    fn typed_text_reaches_the_program_in_order() {
        let bytes = include_bytes!("../../../../fixtures/android/typing.agcb");
        let paste = "ñ".repeat(10_000);
        let (result, steps, log) = play_with(bytes, |surface, log| {
            let mut steps = Vec::new();
            let mut step = |name, ok| steps.push((name, ok));
            surface.push(Event::Backspace(3));
            step(
                "an empty field",
                shows(surface, "0 characters, 800 dp").is_some(),
            );
            step("no keyboard yet", surface.keyboard_asked().is_none());
            surface.push(Event::Down(0, 9.0, 9.0));
            surface.push(Event::Up(0, -1.0, -1.0));
            surface.push(Event::Text("ñ".into()));
            step("no tap", shows(surface, "1 characters, 800 dp").is_some());
            step("still no keyboard", surface.keyboard_asked().is_none());
            surface.push(Event::Up(0, 9.0, 9.0));
            step("a tap", shows(surface, "ñ|").is_some());
            step("the keyboard", surface.keyboard_asked() == Some(true));
            step("asked once", surface.keyboard_asked().is_none());
            surface.resize(400.0, 300.0, 800.0);
            step(
                "over the keyboard",
                shows(surface, "1 characters, 300 dp").is_some(),
            );
            surface.push_text("e\u{301}\u{1F600}\u{1F600}a\tb\n");
            surface.push(Event::Backspace(1));
            step(
                "typed",
                shows(surface, "ñe\u{301}\u{1F600}\u{1F600}a b|").is_some(),
            );
            surface.push(Event::Backspace(5));
            surface.push(Event::Backspace(1));
            step("erased", shows(surface, "ñe|").is_some());
            surface.push(Event::Enter);
            // The two frames on their way may be from before the key.
            for _ in 0..3 {
                shows(surface, "2 characters, 300 dp");
            }
            step("printed", log.try_recv().as_deref() == Ok("ñe"));
            step("closed", surface.keyboard_asked() == Some(false));
            step("a whole paste", surface.push_text(&paste));
            step(
                "pasted",
                shows(surface, "10002 characters, 300 dp").is_some(),
            );
            surface.push(Event::Back);
            drain(surface, &[]);
            steps
        });
        assert_eq!((result, log), (Ok(()), vec!["ñe".to_string()]));
        let failed: Vec<_> = steps.iter().filter(|(_, ok)| !ok).collect();
        assert!(failed.is_empty(), "{failed:?}");
    }

    /// Where each text of a frame ends, with a third of its size below it.
    fn text_bottoms(mut frame: &[u32]) -> Vec<f32> {
        let mut bottoms = Vec::new();
        while let [op, rest @ ..] = frame {
            let words = match op {
                1 => 1,
                3 => 4,
                7 => 7,
                5 => 2 + rest[1] as usize,
                6 => {
                    bottoms.push(f32::from_bits(rest[1]) + f32::from_bits(rest[2]) / 3.0);
                    6 + rest[5].div_ceil(4) as usize
                }
                _ => 6,
            };
            frame = &rest[words..];
        }
        bottoms
    }

    #[test]
    fn the_hub_opens_each_row_and_leaves() {
        const HUB: &[u8] = include_bytes!("../../../../fixtures/android/hub.agcb");
        let down = |surface: &Surface, y| surface.push(Event::Down(0, 200.0, y));
        let (result, steps, _) = play_with(HUB, |surface, _| {
            let mut steps = vec![("menu", shows(surface, "Agentica Micro").is_some())];
            down(surface, 250.0);
            surface.push(Event::Up(0, -1.0, -1.0));
            // The frame on its way may be from before the touch.
            let after = (0..4).all(|_| shows(surface, "Agentica Micro").is_some());
            steps.push(("a cancelled touch", after));
            let mut open = |title, y| {
                down(surface, y);
                surface.push(Event::Up(0, 200.0, y));
                steps.push((title, shows(surface, title).is_some()));
                if title == "Finger paint" {
                    down(surface, 300.0);
                    let mut last = None;
                    for _ in 0..40 {
                        // Half of the queue: the last batch may be unread.
                        (0..120).for_each(|x| surface.push(Event::Move(0, x as f32, 300.0)));
                        last = shows(surface, title);
                    }
                    steps.push((
                        "at most 4000 strokes",
                        last.is_some_and(|frame| frame.words.len() < 4100 * 7),
                    ));
                    surface.push(Event::Up(0, 1.0, 300.0));
                }
                if title == "About" {
                    surface.resize(400.0, 300.0, 800.0);
                    // The size may change in the middle of the first one.
                    shows(surface, "Screen: 400 x 300 dp");
                    let low = shows(surface, "Screen: 400 x 300 dp");
                    let bottoms = low.map_or(Vec::new(), |frame| text_bottoms(&frame.words));
                    let inside = bottoms.len() == 8 && bottoms.iter().all(|y| *y <= 300.0);
                    steps.push(("all of the about text", inside));
                }
                down(surface, 20.0);
                surface.push(Event::Up(0, 200.0, 20.0));
                steps.push(("menu", shows(surface, "Agentica Micro").is_some()));
            };
            let row_y = |row: usize, height: f32| {
                // The hub pitch for its 9 rows: (854 - 220) / 9, capped at 78.
                let pitch = ((854.0f32 - 220.0) / 9.0).min(78.0);
                (220.0 + pitch * row as f32 + (pitch - 12.0) / 2.0) * (height / 854.0).min(1.0)
            };
            // The Vulkan row shows the Canvas balls title here: the host
            // has no Vulkan, so AndroidCanvas.vulkan answers false and the case
            // is the fallback demo (on a phone it presents on Vulkan).
            for (row, title) in [
                "3D cube",
                "Fireworks",
                "Bouncing balls",
                "Bouncing balls",
                "Finger paint",
            ]
            .into_iter()
            .enumerate()
            {
                open(title, row_y(row, 800.0));
            }
            open("Network", row_y(6, 800.0));
            open("Cores", row_y(8, 800.0));
            surface.resize(400.0, 310.0, 800.0);
            open("About", row_y(7, 310.0));
            while surface.take() != Taken::Ended {
                surface.push(Event::Back);
                std::thread::yield_now();
            }
            steps
        });
        assert_eq!(result, Ok(()));
        let failed: Vec<_> = steps.iter().filter(|(_, ok)| !ok).collect();
        assert!(failed.is_empty(), "{failed:?}");
    }

    /// A Back in the menu ends the program, so a scene that did not open
    /// leaves the next one with no frames.
    #[test]
    fn the_arcade_plays_each_scene() {
        const ARCADE: &[u8] = include_bytes!("../../../../fixtures/android/arcade.agcb");
        let frames = |surface: &Surface, count| {
            let mut left = count;
            while left > 0 {
                match surface.take() {
                    Taken::Frame(_) => left -= 1,
                    Taken::Nothing => std::thread::yield_now(),
                    Taken::Ended => return false,
                }
            }
            true
        };
        let (result, played, _) = play_with(ARCADE, |surface, _| {
            let played = [0.0, 1.0, 2.0, 3.0].map(|row: f32| {
                let y = 300.0 + 64.0 * row;
                surface.push(Event::Down(0, 200.0, y));
                surface.push(Event::Up(0, 200.0, y));
                let opened = frames(surface, 10);
                surface.push(Event::Down(0, 120.0, 600.0));
                surface.push(Event::Move(0, 300.0, 500.0));
                let played = opened && frames(surface, 60);
                surface.push(Event::Back);
                played && frames(surface, 3)
            });
            surface.push(Event::Back);
            while surface.take() != Taken::Ended {
                std::thread::yield_now();
            }
            played
        });
        assert_eq!((result, played), (Ok(()), [true; 4]));
    }

    /// Smoke test: the GameKit fixture (`gamekit.agcb`) plays without
    /// error at 400x800 — a few frames, the pause tap at the top right
    /// (x=370 is past width-70, y=20 is above the 56 bar) on and off,
    /// drags across the screen, and Back to end it.
    #[test]
    fn the_gamekit_fixture_plays() {
        const GAMEKIT: &[u8] = include_bytes!("../../../../fixtures/android/gamekit.agcb");
        let frames = |surface: &Surface, count| {
            let mut left = count;
            while left > 0 {
                match surface.take() {
                    Taken::Frame(_) => left -= 1,
                    Taken::Nothing => std::thread::yield_now(),
                    Taken::Ended => return false,
                }
            }
            true
        };
        let (result, played, _) = play_with(GAMEKIT, |surface, _| {
            let mut played = frames(surface, 10);
            for _ in 0..2 {
                surface.push(Event::Down(0, 370.0, 20.0));
                surface.push(Event::Up(0, 370.0, 20.0));
                played &= frames(surface, 5);
            }
            surface.push(Event::Down(0, 200.0, 400.0));
            surface.push(Event::Move(0, 260.0, 400.0));
            surface.push(Event::Up(0, 260.0, 400.0));
            played &= frames(surface, 60);
            for _ in 0..2 {
                surface.push(Event::Down(0, 200.0, 400.0));
                surface.push(Event::Move(0, 390.0, 400.0));
                surface.push(Event::Up(0, 390.0, 400.0));
                played &= frames(surface, 10);
            }
            surface.push(Event::Back);
            while surface.take() != Taken::Ended {
                std::thread::yield_now();
            }
            played
        });
        assert_eq!((result, played), (Ok(()), true));
    }

    #[test]
    fn a_failure_frame_fits_the_screen() {
        let lines = "a message\n".repeat(40_000);
        let line = "\u{1F600}".repeat(1_000_000);
        for size in [(0.0, 0.0), (400.0, 800.0), (320.0, 50.0), (9e9, 9e9)] {
            for message in ["", &lines, &line] {
                let frame = failure_frame(message, size);
                assert!(frame.len() <= frame::MAX_WORDS, "{size:?}");
                // The last text is 7 words and the 16 bytes of its line.
                let last = &frame[frame.len() - 11..];
                assert_eq!(last[6], 16);
                assert_eq!(last[7].to_le_bytes(), *b"Go b");
                let y = f32::from_bits(last[2]);
                assert!(y <= if size.1 > 0.0 { size.1 } else { 400.0 }, "{size:?}");
            }
        }
    }

    #[test]
    fn a_full_queue_drops_moves_first() {
        let surface = Surface::new();
        surface.resize(400.0, 800.0, 800.0);
        assert_eq!(surface.pop(), None);
        // A width of 0 is a size like any other once the run has one.
        for size in [(0.0, 0.0), (400.0, 500.0)] {
            surface.resize(size.0, size.1, 800.0);
            assert_eq!(surface.pop(), Some(Event::Resize), "{size:?}");
        }
        surface.resize(400.0, 300.0, 800.0);
        surface.push(Event::Down(0, 0.0, 0.0));
        (0..300).for_each(|x| surface.push(Event::Move(0, x as f32, 0.0)));
        surface.push(Event::Up(0, 1.0, 1.0));
        surface.push(Event::Back);
        assert_eq!(surface.pop(), Some(Event::Resize));
        let events: Vec<Event> = std::iter::from_fn(|| surface.pop()).collect();
        assert_eq!(events.len(), 256);
        assert_eq!(
            events[..2],
            [Event::Down(0, 0.0, 0.0), Event::Move(0, 47.0, 0.0)]
        );
        assert_eq!(events[254..], [Event::Up(0, 1.0, 1.0), Event::Back]);
        (0..300).for_each(|x| surface.push(Event::Up(0, x as f32, 0.0)));
        assert_eq!(surface.pop(), Some(Event::Up(0, 44.0, 0.0)));
    }

    #[test]
    fn a_full_queue_keeps_typed_input() {
        let surface = Surface::new();
        for i in 0..300 {
            surface.push(Event::Up(0, i as f32, 0.0));
            if i % 3 == 0 {
                surface.push_text("é");
                surface.push(Event::Enter);
            }
        }
        (0..999).for_each(|x| surface.push(Event::Move(0, x as f32, 0.0)));
        let events: Vec<Event> = std::iter::from_fn(|| surface.pop()).collect();
        let count = |event: Event| events.iter().filter(|e| **e == event).count();
        assert_eq!(events.len(), 256);
        assert_eq!(count(Event::Text("é".into())), 100);
        assert_eq!(count(Event::Enter), 100);

        // With typed input alone, what comes last is refused.
        let paste = "a".repeat(MAX_TEXT);
        for _ in 0..128 {
            assert!(surface.push_text(&paste));
            surface.push(Event::Enter);
        }
        assert!(!surface.push_text("b"));
        surface.push(Event::Down(0, 1.0, 1.0));
        let events: Vec<Event> = std::iter::from_fn(|| surface.pop()).collect();
        assert_eq!(events.len(), 256);
        assert_eq!(events.last(), Some(&Event::Enter));
    }

    #[test]
    fn a_long_text_comes_in_pieces_up_to_its_limit() {
        let texts = |text: &str| {
            let surface = Surface::new();
            let whole = surface.push_text(text);
            let pieces: Vec<String> = std::iter::from_fn(|| surface.pop())
                .map(|event| match event {
                    Event::Text(piece) => piece,
                    other => panic!("{other:?}"),
                })
                .collect();
            assert!(pieces.iter().all(|piece| piece.len() <= MAX_TEXT));
            (whole, pieces.concat())
        };
        let fits = "x".repeat(MAX_PASTE);
        assert_eq!(texts(&fits), (true, fits.clone()));
        // Three bytes each: neither limit falls between two characters.
        let long = "€".repeat(MAX_PASTE);
        assert_eq!(texts(&long), (false, "€".repeat(MAX_PASTE / 3)));
        assert_eq!(texts(""), (true, String::new()));
    }

    #[test]
    fn a_failed_program_stays_until_back() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        surface.ask_keyboard(true);
        surface.fail(failure_frame("agentica: RUNTIME-HOST", (400.0, 800.0)));
        assert!(matches!(surface.take(), Taken::Frame(_)));
        assert_eq!(surface.take(), Taken::Nothing);
        assert_eq!(surface.keyboard_asked(), Some(false));
        surface.push(Event::Back);
        assert_eq!(surface.take(), Taken::Ended);
    }

    #[test]
    fn a_new_activity_sees_the_last_frame_again() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        surface.resize(400.0, 300.0, 800.0);
        surface.present(vec![1, 2].into());
        surface.ask_keyboard(true);
        let first = (surface.take(), surface.keyboard_asked());
        assert!(!surface.begin(0));
        assert_eq!((surface.take(), surface.keyboard_asked()), first);
        assert_eq!(first.1, Some(true));
        assert_eq!(surface.size(), (400.0, 300.0));
        assert_eq!(surface.full_size(), (400.0, 800.0));
        surface.end();
        assert!(surface.begin(0));
        assert_eq!(surface.keyboard_asked(), None);
        let none = (0.0, 0.0);
        assert_eq!((surface.size(), surface.full_size()), (none, none));
    }

    const LINK_TEST: &[u8] = include_bytes!("../../../../fixtures/android/link_test.agcb");

    #[test]
    fn link_child_sends_and_second_run_starts() {
        let surface = Arc::new(Surface::new());
        for session in [1, 2] {
            assert!(surface.begin(session));
            surface.resize(400.0, 800.0, 800.0);
            surface.push(Event::Text("draw".into()));
            let frames = std::thread::scope(|scope| {
                let ui_surface = Arc::clone(&surface);
                let ui = scope.spawn(move || drain(&ui_surface, &[]));
                let end = End(&surface);
                let result = run(
                    LINK_TEST,
                    Arc::clone(&surface),
                    None,
                    None,
                    None,
                    None,
                    None,
                    Arc::new(|_| {}),
                );
                drop(end);
                assert_eq!(result, Ok(()));
                ui.join().unwrap()
            });
            assert_eq!(frames, [vec![1, 0xff00_000b]]);
        }
    }

    #[test]
    fn link_message_wakes_frame_wait_and_timer() {
        for (mode, expected) in [
            ("wake_frame", "woke 99"),
            ("wake_wait", "woke 42"),
            ("wake_timer", "woke 77"),
        ] {
            let started = std::time::Instant::now();
            let (result, _, log) = play_with(LINK_TEST, |surface, log| {
                surface.push(Event::Text(mode.into()));
                let _ = log.recv();
                drain(surface, &[])
            });
            assert_eq!(result, Ok(()), "{mode}");
            assert_eq!(log, [expected], "{mode}");
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "{mode} took {:?}",
                started.elapsed()
            );
        }
    }

    #[test]
    fn link_ends_with_child_that_never_ends() {
        let (result, frames, _) = play_with(LINK_TEST, |surface, _| {
            surface.push(Event::Text("forever".into()));
            drain(surface, &[])
        });
        assert_eq!(result, Ok(()));
        assert_eq!(frames, [vec![1, 2]]);
    }

    #[test]
    fn link_hidden_pauses_and_resumes() {
        let (result, (hidden, resumed), _) = play_with(LINK_TEST, |surface, _| {
            surface.push(Event::Text("hidden".into()));
            while !matches!(surface.take(), Taken::Frame(_)) {
                std::thread::yield_now();
            }
            surface.pause(true);
            let _ = surface.take();
            let hidden = (0..10_000)
                .filter(|_| {
                    std::thread::yield_now();
                    surface.take() != Taken::Nothing
                })
                .count();
            surface.pause(false);
            let mut resumed = None;
            for _ in 0..10_000_000 {
                if let Taken::Frame(frame) = surface.take() {
                    resumed = Some(frame.words.clone());
                    break;
                }
                std::thread::yield_now();
            }
            surface.push(Event::Back);
            drain(surface, &[]);
            (hidden, resumed)
        });
        assert_eq!(result, Ok(()));
        // The turn in progress at the pause may present once more.
        assert!(hidden <= 1, "{hidden}");
        assert!(resumed.is_some());
    }

    #[test]
    fn link_child_canvas_fails_with_its_text() {
        let (result, _, log) = play_with(LINK_TEST, |surface, _| {
            surface.push(Event::Text("child_canvas".into()));
            drain(surface, &[])
        });
        assert_eq!(result, Ok(()));
        assert!(
            log.iter().any(|line| line.starts_with("link.crashed: ")),
            "{log:?}"
        );
        assert_eq!(
            log.iter()
                .filter(|line| line.contains("only the first VM has the screen"))
                .count(),
            2,
            "{log:?}"
        );
    }

    #[test]
    fn link_dropped_peers_free_slots_and_close_children() {
        let (result, _, log) = play_with(LINK_TEST, |surface, _| {
            surface.push(Event::Text("drop_many".into()));
            drain(surface, &[])
        });
        assert_eq!(result, Ok(()));
        assert_eq!(log, ["dropped 20"]);

        let (result, _, log) = play_with(LINK_TEST, |surface, _| {
            surface.push(Event::Text("drop_closes_child".into()));
            drain(surface, &[])
        });
        assert_eq!(result, Ok(()));
        assert_eq!(log, ["child link.closed"]);
    }
}
