//! The calls between the page and the module. The page asks for `room`, puts
//! the program there, calls `start` and then `turn` until it is over. When
//! `frame_waits`, it calls `paint` at the next refresh of the screen.

use std::cell::{Cell, RefCell};
use std::num::NonZeroUsize;

use micro_canvas::canvas::Canvas;
use micro_canvas::gpu::Quad;
use micro_hosted::heap::{self, RunLimit};
use micro_ports::{Clock, Console, HostRegistry, Memory, StdinRead, WriteError};
use micro_vm::Vm;

use crate::painter::{Gpu, Painter, Run};
use crate::turns::{self, Next};
use crate::window::Window;

const MAX_HEAP: Option<NonZeroUsize> = NonZeroUsize::new(256 * 1024 * 1024);

const STDOUT: u32 = 1;
const STDERR: u32 = 2;

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// Milliseconds since the page was opened.
    safe fn now() -> f64;
    /// Milliseconds since the Unix epoch.
    safe fn wall() -> f64;
    fn write(stream: u32, text: *const u8, length: usize);
    fn warn(text: *const u8, length: usize);
    /// Keeps an image of `width` by `height` pixels as `texture`.
    fn keep(texture: u32, width: u32, height: u32, pixels: *const [u8; 4]);
    safe fn forget(texture: u32);
    fn draw(
        red: f32,
        green: f32,
        blue: f32,
        quads: *const Quad,
        quad_count: usize,
        runs: *const Run,
        run_count: usize,
    );
}

fn say(stream: u32, text: &[u8]) {
    // SAFETY: the page only reads these bytes, before it returns.
    unsafe { write(stream, text.as_ptr(), text.len()) }
}

struct WebGl;

impl Gpu for WebGl {
    fn keep(&mut self, texture: u32, [width, height]: [u32; 2], pixels: &[[u8; 4]]) {
        // SAFETY: the page reads `width` times `height` pixels before it
        // returns, and an image has them all.
        unsafe { keep(texture, width, height, pixels.as_ptr()) }
    }

    fn drop(&mut self, texture: u32) {
        forget(texture);
    }

    fn draw(&mut self, [red, green, blue, _]: [f32; 4], quads: &[Quad], runs: &[Run]) {
        let (quads, quad_count) = (quads.as_ptr(), quads.len());
        let (runs, run_count) = (runs.as_ptr(), runs.len());
        // SAFETY: the page only reads the two lists, before it returns.
        unsafe { draw(red, green, blue, quads, quad_count, runs, run_count) }
    }

    fn warn(&mut self, what: &str) {
        // SAFETY: the page only reads these bytes, before it returns.
        unsafe { warn(what.as_ptr(), what.len()) }
    }
}

struct Page;

impl Clock for Page {
    fn now_ns(&self) -> u64 {
        (now() * 1e6) as u64
    }

    fn wall_ms(&self) -> Option<i64> {
        Some(wall() as i64)
    }
}

impl Memory for Page {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl Console for Page {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        say(STDOUT, bytes);
        Ok(())
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        say(STDERR, bytes);
        Ok(())
    }

    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

struct Program {
    vm: Vm<'static>,
    canvas: &'static Canvas<'static, Window>,
    /// From the load on, so that the program has all of it.
    _limit: RunLimit,
}

thread_local! {
    static BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static PROGRAM: RefCell<Option<Program>> = const { RefCell::new(None) };
    static WINDOW: Cell<Option<&'static Window>> = const { Cell::new(None) };
    static PAINTER: RefCell<Painter> = RefCell::default();
    static CODE: Cell<i32> = const { Cell::new(0) };
}

/// Where the page puts the `length` bytes of the program.
#[unsafe(no_mangle)]
extern "C" fn room(length: usize) -> *mut u8 {
    BYTES.with_borrow_mut(|bytes| {
        *bytes = vec![0; length];
        bytes.as_mut_ptr()
    })
}

/// Loads the program for a window of these sides, in the pixels of CSS, with
/// `density` of the screen in each. A page runs one program, so its bytes and
/// what it calls stay for good.
#[unsafe(no_mangle)]
extern "C" fn start(width: f32, height: f32, density: f32) {
    std::panic::set_hook(Box::new(|info| say(STDERR, format!("{info}\n").as_bytes())));
    let window: &Window = Box::leak(Box::new(Window::new([width, height], density)));
    WINDOW.set(Some(window));
    let canvas: &Canvas<'_, _> = Box::leak(Box::new(Canvas::new(window, &Page, None)));
    let calls = Box::leak(Box::new(canvas.calls()));
    let functions = Box::leak(Box::new(calls.functions()));
    let registry = HostRegistry::new(functions).on_cancel(calls.cancel());
    match Vm::load_with_registry(BYTES.take().leak(), registry) {
        Ok(vm) => PROGRAM.set(Some(Program {
            vm,
            canvas,
            _limit: RunLimit::new(MAX_HEAP),
        })),
        Err(error) => {
            say(STDERR, format!("invalid bytecode: {error}\n").as_bytes());
            CODE.set(2);
        }
    }
}

/// Runs the program for `slice` milliseconds at most. The answer is in how many
/// to call again, or -1 when it is over.
#[unsafe(no_mangle)]
extern "C" fn turn(slice: f64) -> f64 {
    PROGRAM.with_borrow_mut(|program| {
        let Some(Program { vm, canvas, .. }) = program else {
            return -1.0;
        };
        match turns::run(vm, &mut Page, canvas, (slice * 1e6) as u64) {
            Next::After(left) => left as f64 / 1e6,
            Next::Over(code) => {
                CODE.set(code);
                *program = None;
                -1.0
            }
        }
    })
}

#[unsafe(no_mangle)]
extern "C" fn exit_code() -> i32 {
    CODE.get()
}

#[unsafe(no_mangle)]
extern "C" fn resize(width: f32, height: f32, density: f32) {
    if let Some(window) = WINDOW.get() {
        window.resize([width, height], density);
    }
}

#[unsafe(no_mangle)]
extern "C" fn frame_waits() -> bool {
    WINDOW.get().is_some_and(Window::waits)
}

/// Draws the frame that waits, or the last one again: also when the program is
/// over.
#[unsafe(no_mangle)]
extern "C" fn paint() {
    let Some(window) = WINDOW.get() else { return };
    let paint = |painter: &mut Painter| {
        window.show(|frame, area| painter.paint(&mut WebGl, frame, area));
    };
    heap::host_io(|| PAINTER.with_borrow_mut(paint));
}
