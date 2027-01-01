//! The calls between the page and the module. The page asks for `room`, puts
//! the program there, calls `start` and then `turn` until it is over. When
//! `frame_waits`, it calls `paint` at the next refresh of the screen. A Worker
//! calls `argument_came` and `start_child` in place of `start`.

use std::cell::{Cell, RefCell};
use std::num::NonZeroUsize;
use std::rc::Rc;

use micro_canvas::android_canvas::{self, Handler, NO_SCREEN};
use micro_canvas::canvas::{Calls, Canvas, Pictures};
use micro_canvas::event::Event;
use micro_canvas::fingers::Touch;
use micro_canvas::gpu::Quad;
use micro_canvas::letters::{Measure, Pen};
use micro_canvas::mesh::Mesh;
use micro_canvas::scene::{self, Instance, Scene, Uniforms};
use micro_hosted::heap::{self, RunLimit};
use micro_hosted::phone::{self, Phone};
use micro_hosted::sound::{self, MAX_BYTES, MAX_MS, MAX_MUSIC};
use micro_hosted::store::{self, Want};
use micro_link::{End, Functions, Halt, Links, Twin};
use micro_ports::{Clock, Console, HostCall, HostCancel, HostValue, Memory, StdinRead, WriteError};
use micro_vm::Vm;

use crate::painter::{Gpu, Painter, Run};
use crate::sound::{self as sounds, Sounds};
use crate::store::Store;
use crate::turns::{self, Modules, Next};
use crate::window::Window;
use crate::workers::{self, Way, Workers};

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
    /// Makes a clear image of `width` by `height` pixels, `texture`.
    safe fn keep(texture: u32, width: u32, height: u32);
    fn copy(texture: u32, x: u32, y: u32, width: u32, height: u32, pixels: *const [u8; 4]);
    safe fn forget(texture: u32);
    safe fn clear(red: f32, green: f32, blue: f32);
    fn draw(quads: *const Quad, quad_count: usize, runs: *const Run, run_count: usize);
    /// The vertices of a mesh, and from `index_start` on its indexes.
    fn keep_mesh(mesh: u32, data: *const u8, length: usize, index_start: usize);
    safe fn forget_mesh(mesh: u32);
    /// `length` is the bytes of the parts.
    fn draw_meshes(
        view: *const Uniforms,
        parts: *const Instance,
        length: usize,
        runs: *const scene::Run,
        run_count: usize,
    );
    /// Puts the left, the top, the width and the height of the pixels of a text
    /// in `sides`, and gives how far it goes.
    fn measure_text(text: *const u8, length: usize, size: f32, color: u32, sides: *mut i32) -> f32;
    /// The pixels of the one measured last, as `0xAARRGGBB`.
    fn text_pixels(out: *mut u32, count: usize);
    /// The calls of `Pictures`.
    fn picture_ready(name: *const u8, length: usize) -> bool;
    fn picture_forget(name: *const u8, length: usize);
    fn picture_bounds(name: *const u8, length: usize) -> i32;
    fn picture_pixels(name: *const u8, length: usize, out: *mut u32, count: usize) -> i32;
    /// A call of `Store`, which `store_answered` ends: its number, its `Op`, the
    /// name, the bytes to write, and the most that it may find.
    fn store(
        number: u32,
        op: i32,
        name: *const u8,
        name_length: usize,
        value: *const u8,
        length: usize,
        most: usize,
    );
    /// The calls of `phone::Ops`.
    fn open_url(url: *const u8, length: usize);
    fn share_text(text: *const u8, length: usize);
    fn clipboard_set(text: *const u8, length: usize);
    fn language(out: *mut u8, length: usize) -> i32;
    safe fn vibrate(ms: u32);
    /// The calls of `sound::Player` and `sounds::Page`. `sound_answered` ends the two with a number,
    /// which get the limits too.
    fn load_clip(number: u32, name: *const u8, length: usize, most: usize, most_ms: u32);
    fn play_music(
        number: u32,
        name: *const u8,
        length: usize,
        most: usize,
        volume: f32,
        repeat: bool,
    );
    safe fn play_clip(sound: i32, volume: f32, rate: f32) -> i32;
    safe fn stop_clip(stream: i32);
    safe fn unload_clip(sound: i32);
    safe fn music_volume(volume: f32);
    safe fn pause_music(paused: bool);
    safe fn stop_music();
}

const ARGUMENTS: &str = "unexpected arguments";
const NO_WIDGETS: &str = "a page has no widgets of Android: draw with `Canvas`";

fn say(stream: u32, text: &[u8]) {
    // SAFETY: the page only reads these bytes, before it returns.
    unsafe { write(stream, text.as_ptr(), text.len()) }
}

fn ask_store(number: u32, want: Want, name: &str, value: &[u8]) {
    let (at, length) = (name.as_ptr(), name.len());
    let op = want.op as i32;
    // SAFETY: the page only reads the name and the value, before it returns.
    unsafe {
        store(
            number,
            op,
            at,
            length,
            value.as_ptr(),
            value.len(),
            want.most(),
        );
    }
}

struct Device;

impl phone::Ops for Device {
    fn open_url(&self, url: &str) {
        // SAFETY: the page only reads the text, before it returns.
        unsafe { open_url(url.as_ptr(), url.len()) }
    }

    fn share_text(&self, text: &str) {
        // SAFETY: as in `open_url`.
        unsafe { share_text(text.as_ptr(), text.len()) }
    }

    fn clipboard_set(&self, text: &str) {
        // SAFETY: as in `open_url`.
        unsafe { clipboard_set(text.as_ptr(), text.len()) }
    }

    /// A page may only ask for it, and the user answers later.
    fn clipboard_get(&self, _: &mut [u8]) -> i32 {
        -1
    }

    fn language(&self, out: &mut [u8]) -> i32 {
        // SAFETY: the page writes so many bytes at most, before it returns.
        unsafe { language(out.as_mut_ptr(), out.len()) }
    }

    fn vibrate(&self, ms: i64) {
        vibrate(ms as u32);
    }

    fn sensors(&self, _: bool) {}

    fn release(&self) {}
}

impl sound::Player for Device {
    fn play(&self, sound: i32, volume: f32, rate: f32) -> i32 {
        play_clip(sound, volume, rate)
    }

    fn stop(&self, stream: i32) {
        stop_clip(stream);
    }

    fn unload(&self, sound: i32) {
        unload_clip(sound);
    }

    fn music_volume(&self, volume: f32) {
        music_volume(volume);
    }

    fn pause_music(&self, paused: bool) {
        pause_music(paused);
    }

    fn stop_music(&self) {
        stop_music();
    }

    /// The page ends it all when the program is over, also after a panic.
    fn release(&self) {}
}

impl sounds::Page for Device {
    fn ask_clip(&self, number: u32, name: &str) {
        let (at, length) = (name.as_ptr(), name.len());
        // SAFETY: the page only reads the name, before it returns.
        unsafe { load_clip(number, at, length, MAX_BYTES, MAX_MS as u32) }
    }

    fn ask_music(&self, number: u32, name: &str, volume: f32, repeat: bool) {
        let (at, length) = (name.as_ptr(), name.len());
        // SAFETY: as in `ask_clip`.
        unsafe { play_music(number, at, length, MAX_MUSIC, volume, repeat) }
    }
}

struct Graphics;

impl Pen for Graphics {
    fn measure(&self, text: &str, size: f32, color: u32) -> Option<Measure> {
        let mut sides = [0; 4];
        // SAFETY: the page reads the text and writes four numbers, before it
        // returns.
        let advance =
            unsafe { measure_text(text.as_ptr(), text.len(), size, color, sides.as_mut_ptr()) };
        let [left, top, width, height] = sides;
        Some(Measure {
            left,
            top,
            width: width as usize,
            height: height as usize,
            advance,
        })
    }

    fn pixels(&self, out: &mut [u32]) -> bool {
        // SAFETY: the page writes so many pixels at most, before it returns.
        unsafe { text_pixels(out.as_mut_ptr(), out.len()) }
        true
    }
}

struct Assets;

impl Pictures for Assets {
    fn ready(&self, name: &str) -> bool {
        // SAFETY: the page only reads the name, before it returns.
        unsafe { picture_ready(name.as_ptr(), name.len()) }
    }

    fn forget(&self, name: &str) {
        // SAFETY: as in `ready`.
        unsafe { picture_forget(name.as_ptr(), name.len()) }
    }

    fn bounds(&self, name: &str) -> i32 {
        // SAFETY: as in `ready`.
        unsafe { picture_bounds(name.as_ptr(), name.len()) }
    }

    fn pixels(&self, name: &str, out: &mut [u32]) -> i32 {
        // SAFETY: as in `ready`, and the page writes so many pixels at most.
        unsafe { picture_pixels(name.as_ptr(), name.len(), out.as_mut_ptr(), out.len()) }
    }
}

impl Gpu for Graphics {
    fn keep(&mut self, texture: u32, [width, height]: [u32; 2]) {
        keep(texture, width, height);
    }

    fn copy(
        &mut self,
        texture: u32,
        [x, y]: [u32; 2],
        [width, height]: [u32; 2],
        pixels: &[[u8; 4]],
    ) {
        // SAFETY: the page reads `width` times `height` pixels before it
        // returns, and the painter gives them all.
        unsafe { copy(texture, x, y, width, height, pixels.as_ptr()) }
    }

    fn drop(&mut self, texture: u32) {
        forget(texture);
    }

    fn clear(&mut self, [red, green, blue, _]: [f32; 4]) {
        clear(red, green, blue);
    }

    fn draw(&mut self, quads: &[Quad], runs: &[Run]) {
        let (quads, quad_count) = (quads.as_ptr(), quads.len());
        let (runs, run_count) = (runs.as_ptr(), runs.len());
        // SAFETY: the page only reads the two lists, before it returns.
        unsafe { draw(quads, quad_count, runs, run_count) }
    }

    fn keep_mesh(&mut self, number: u32, mesh: &Mesh) {
        let data = mesh.data();
        // SAFETY: the page only reads the bytes, before it returns.
        unsafe { keep_mesh(number, data.as_ptr(), data.len(), mesh.index_start()) }
    }

    fn drop_mesh(&mut self, number: u32) {
        forget_mesh(number);
    }

    fn draw_meshes(&mut self, view: &Uniforms, parts: &[Instance], runs: &[scene::Run]) {
        let (length, run_count) = (size_of_val(parts), runs.len());
        // SAFETY: the page only reads the three, before it returns.
        unsafe { draw_meshes(view, parts.as_ptr(), length, runs.as_ptr(), run_count) }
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
    links: &'static Links<Workers>,
    modules: Modules<'static, Window>,
    /// From the load on, so that the program has all of it.
    _limit: RunLimit,
}

thread_local! {
    static BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static PROGRAM: RefCell<Option<Program>> = const { RefCell::new(None) };
    static WINDOW: Cell<Option<&'static Window>> = const { Cell::new(None) };
    static PAINTER: RefCell<Painter> = RefCell::default();
    static CODE: Cell<i32> = const { Cell::new(0) };
}

/// Where the page puts the `length` bytes of the program, and later of a text.
#[unsafe(no_mangle)]
extern "C" fn room(length: usize) -> *mut u8 {
    heap::host_io(|| {
        BYTES.with_borrow_mut(|bytes| {
            *bytes = vec![0; length];
            bytes.as_mut_ptr()
        })
    })
}

/// Loads the program for a window of these sides, in the pixels of CSS, with
/// `density` of the screen in each. A page runs one program, so its bytes and
/// what it calls stay for good.
#[unsafe(no_mangle)]
extern "C" fn start(width: f32, height: f32, density: f32) {
    hear_panics();
    let window: &Window = Box::leak(Box::new(Window::new([width, height], density)));
    WINDOW.set(Some(window));
    load(
        Workers::First,
        None,
        Canvas::new(window, &Page, Some(&Assets)),
    );
}

/// An argument for `start_child` is in `room`.
#[unsafe(no_mangle)]
extern "C" fn argument_came() {
    let text = String::from_utf8_lossy(&BYTES.take()).into_owned();
    ARGS.with_borrow_mut(|args| args.push(text));
}

/// Loads the program as a VM that another one started, with `bytes` of room
/// each way. It has modules for the screen, the store, the phone and the sound
/// that it cannot call.
#[unsafe(no_mangle)]
extern "C" fn start_child(bytes: usize) {
    hear_panics();
    match workers::parent(bytes) {
        Ok(parent) => {
            let window: &Window = Box::leak(Box::new(Window::new([0.0; 2], 1.0)));
            let canvas = Canvas::new(window, &Page, None);
            load(Workers::Child, Some(parent), canvas);
        }
        Err(error) => panic!("{error}"),
    }
}

fn hear_panics() {
    std::panic::set_hook(Box::new(|info| say(STDERR, format!("{info}\n").as_bytes())));
}

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn load(workers: Workers, parent: Option<Rc<Twin<Way>>>, canvas: Canvas<'static, Window>) {
    let first = matches!(workers, Workers::First);
    let links = leak(Links::new(workers, parent));
    let link: &Functions<'_> = leak(links.functions());
    let canvas = leak(canvas);
    let shows = || WINDOW.get().is_some_and(Window::shows_meshes);
    let showed = || WINDOW.get().is_some_and(Window::showed_meshes);
    let scene = leak(Scene::new(canvas, leak(shows), leak(showed)));
    let store = leak(Store::new(&ask_store));
    let phone = leak(Phone::new(&Device));
    let sounds = leak(Sounds::new(&Device));
    let (calls, scenes, kept, phones, played) = if first {
        (
            canvas.calls(),
            scene.calls(),
            store.calls(),
            phone.calls(),
            sounds.calls(),
        )
    } else {
        (
            Calls::without_screen(),
            scene::Calls::without_scene(),
            store::Calls::without_store(),
            phone::Calls::without_phone(),
            sound::Calls::without_sound(),
        )
    };
    let calls = leak(calls);
    let widget: Handler<'_> = &|_| Err(NO_WIDGETS);
    let keyboard: Handler<'_> = &|_| Ok(HostCall::Done(HostValue::Void));
    // The page draws all with the GPU, which has the meshes too.
    let vulkan: Handler<'_> = &|args| {
        let [HostValue::Bool(on)] = args[..] else {
            return Err(ARGUMENTS);
        };
        if let Some(window) = WINDOW.get() {
            window.show_meshes(on);
        }
        Ok(HostCall::Done(HostValue::Bool(on)))
    };
    let of_android = android_canvas::functions(if first {
        [widget, widget, widget, keyboard, vulkan]
    } else {
        [&|_| Err(NO_SCREEN); 5]
    });
    let table = [
        &calls.functions()[..],
        &of_android[..],
        &leak(scenes).functions()[..],
        &leak(kept).functions()[..],
        &leak(phones).functions()[..],
        &leak(played).functions()[..],
        &link.table()[..],
    ]
    .concat();
    let registry = link.registry(table.leak());
    let of_link = registry.cancel_hook();
    let cancel = leak(move |cancel: HostCancel| {
        let (ticket, outcome) = (cancel.ticket, None);
        calls.cancel()(HostCancel { ticket, outcome });
        store.cancel(ticket);
        sounds.cancel(ticket);
        if let Some(hook) = of_link {
            hook(cancel);
        }
    });
    let loaded = Vm::load_with_registry(BYTES.take().leak(), registry.on_cancel(cancel));
    let loaded = loaded.map_err(|error| format!("invalid bytecode: {error}"));
    let ready = loaded.and_then(|mut vm| match vm.set_args(&ARGS.take()) {
        Ok(()) => Ok(vm),
        Err(diagnostic) => Err(vm.diagnostic_text(&diagnostic).into_owned()),
    });
    match ready {
        Ok(vm) => PROGRAM.set(Some(Program {
            vm,
            links,
            modules: Modules {
                canvas,
                scene,
                store,
                sounds,
            },
            _limit: RunLimit::thread(MAX_HEAP),
        })),
        Err(error) => {
            say(STDERR, format!("{error}\n").as_bytes());
            links.leave(End::Crashed, &error);
            CODE.set(2);
        }
    }
}

/// What the other VM `peer` told is in `room`. Whether the program hears of it.
#[unsafe(no_mangle)]
extern "C" fn heard(peer: usize, told: usize) -> bool {
    heap::host_io(|| workers::hear(peer, told, &BYTES.take()))
}

/// The page is done with the call `number` of `Store`: what it found is in
/// `room`, and `found` is as the answer of `Ops::call`.
#[unsafe(no_mangle)]
extern "C" fn store_answered(number: u32, found: i32) {
    PROGRAM.with_borrow(|program| {
        if let Some(Program { modules, .. }) = program {
            heap::host_io(|| modules.store.answered(number, found, BYTES.take()));
        }
    });
}

/// The page is done with the call `number` of `Sound`, with the answer of
/// `sound::Ops`.
#[unsafe(no_mangle)]
extern "C" fn sound_answered(number: u32, answer: i32) {
    PROGRAM.with_borrow(|program| {
        if let Some(Program { modules, .. }) = program {
            modules.sounds.answered(number, answer);
        }
    });
}

/// The first VM is over, so this one is too.
#[unsafe(no_mangle)]
extern "C" fn stop() {
    if let Some(Program { vm, links, .. }) = PROGRAM.take() {
        heap::host_io(|| links.finish(&vm, &Err(Halt::Stopped)));
    }
}

/// Runs the program for `slice` milliseconds at most. The answer is in how many
/// to call again, or -1 when it is over.
#[unsafe(no_mangle)]
extern "C" fn turn(slice: f64) -> f64 {
    PROGRAM.with_borrow_mut(|program| {
        let Some(Program {
            vm, links, modules, ..
        }) = program
        else {
            return -1.0;
        };
        let slice_ns = (slice * 1e6) as u64;
        match turns::run(links, vm, &mut Page, modules, slice_ns) {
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

/// A pointer of the browser, in the pixels of CSS. Whether the program hears of
/// it.
#[unsafe(no_mangle)]
extern "C" fn touch(kind: usize, pointer: i32, x: f32, y: f32) -> bool {
    const KINDS: [Touch; 4] = [Touch::Down, Touch::Move, Touch::Up, Touch::Taken];
    let touch = |window: &Window| window.touch(KINDS[kind], pointer, x, y);
    heap::host_io(|| WINDOW.get().is_some_and(touch))
}

/// The program stands still from now on: the page is hidden, or holds it.
#[unsafe(no_mangle)]
extern "C" fn hide() {
    if let Some(window) = WINDOW.get() {
        heap::host_io(|| window.hide());
    }
}

#[unsafe(no_mangle)]
extern "C" fn key(kind: usize) {
    const KINDS: [Event; 3] = [Event::Back, Event::Backspace(1), Event::Enter];
    if let Some(window) = WINDOW.get() {
        heap::host_io(|| window.push(KINDS[kind].clone()));
    }
}

/// What was typed or pasted is in `room`.
#[unsafe(no_mangle)]
extern "C" fn typed() {
    heap::host_io(|| {
        let text = BYTES.take();
        let push = |window: &Window| window.push_text(&String::from_utf8_lossy(&text));
        if !WINDOW.get().is_none_or(push) {
            Graphics.warn("the end of a long text was dropped");
        }
    });
}

#[unsafe(no_mangle)]
extern "C" fn frame_waits() -> bool {
    WINDOW.get().is_some_and(Window::waits)
}

/// The page has a new GPU: the images of the last one are gone.
#[unsafe(no_mangle)]
extern "C" fn start_again() {
    PAINTER.with_borrow_mut(Painter::start_again);
}

/// Draws the frame that waits, or the last one again: also when the program is
/// over.
#[unsafe(no_mangle)]
extern "C" fn paint() {
    let Some(window) = WINDOW.get() else { return };
    let paint = |painter: &mut Painter| {
        window.show(|frame, area| painter.paint(&mut Graphics, frame, area));
    };
    heap::host_io(|| PAINTER.with_borrow_mut(paint));
}
