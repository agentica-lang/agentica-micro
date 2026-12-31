//! The calls from the app (`app/main.m`), all on the main thread.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

use micro_canvas::fingers::Touch;
use micro_hosted::{HostedHost, StdinReader};
use micro_ports::StdinRead;

use crate::run::{NO_RENDERER, run};
use crate::window::Window;

static WINDOW: OnceLock<Window> = OnceLock::new();

/// Each request waits 3 seconds at most, and the first start of Metal may take
/// longer.
const REQUESTS: u32 = 10;

struct Layer(*mut c_void);

// SAFETY: the layer is never let go (`micro_ios_start`), and the count of an
// object of Objective-C is atomic. The renderer draws in it on its own thread
// while UIKit places it on the main one: Core Animation keeps its layers sound
// when several threads call them (`CATransaction.lock`). `main.m` sets the size
// and the scale before this, and does not touch them again.
unsafe impl Send for Layer {}

// SAFETY: it is the same `CAMetalLayer` each time, and it is never let go.
unsafe impl micro_vulkan::Window for Layer {
    fn handle(&self) -> *mut c_void {
        self.0
    }
}

struct NoStdin;

impl StdinReader for NoStdin {
    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

fn log(line: &str) {
    eprintln!("{line}");
}

/// Runs the program in a layer of so many points, with `density` pixels in
/// each. The output goes to stdout, and the log to stderr.
///
/// # Safety
/// `program` has `length` bytes, and `layer` is a `CAMetalLayer` that lives as
/// long as the process.
#[unsafe(no_mangle)]
unsafe extern "C" fn micro_ios_start(
    program: *const u8,
    length: usize,
    layer: *mut c_void,
    width: f32,
    height: f32,
    density: f32,
) {
    if program.is_null() || length == 0 {
        return log("ios: the program is empty");
    }
    let window = Window::new((width, height), log);
    if WINDOW.set(window).is_err() {
        return log("ios: a program runs already");
    }
    let Some(window) = WINDOW.get() else { return };
    // SAFETY: as the contract says.
    let program = unsafe { std::slice::from_raw_parts(program, length) }.to_vec();
    let app = micro_vulkan::App { log, pen: || None };
    let pixels = |points: f32| (points * density).round() as u32;
    let layer = Box::new(Layer(layer));
    micro_vulkan::gpu_window(layer, pixels(width), pixels(height), window, app);
    std::thread::spawn(move || {
        let running = || {
            if !(0..REQUESTS).any(|_| micro_vulkan::set_enabled(true)) {
                return Err(NO_RENDERER.into());
            }
            let trial = std::env::var("MICRO_TRY").unwrap_or_default();
            if trial == "panic" {
                panic!("trial");
            }
            if trial.starts_with("gone") {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    micro_vulkan::set_enabled(false);
                });
            }
            let mut host = HostedHost::new(NoStdin);
            run(&program, &mut host, window, &micro_vulkan::wanted)
        };
        let end = catch_unwind(AssertUnwindSafe(running))
            .unwrap_or_else(|_| Err("the VM panicked: please report it".into()));
        window.end();
        // One that draws ends after the last frame. One that gave up goes on
        // looking for a window until its run is over.
        if !micro_vulkan::wanted() && std::env::var("MICRO_TRY").as_deref() != Ok("gone-no-reset") {
            micro_vulkan::reset();
        }
        match end {
            Ok(code) => log(&format!("ios: the program ended with code {code}")),
            Err(text) => log(&format!("ios: the program failed: {text}")),
        }
    });
}

/// `kind` is the place in `Touch`, and `pointer` a number that is of one
/// finger while it is down.
#[unsafe(no_mangle)]
extern "C" fn micro_ios_touch(kind: usize, pointer: i64, x: f32, y: f32) {
    const KINDS: [Touch; 4] = [Touch::Down, Touch::Move, Touch::Up, Touch::Taken];
    if let Some(window) = WINDOW.get() {
        window.touch(KINDS[kind], pointer, x, y);
    }
}
