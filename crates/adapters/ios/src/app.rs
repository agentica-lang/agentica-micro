//! The calls between the app (`app/main.m`) and this library: those from it are
//! all on the main thread, those for the letters on that of the renderer, and
//! those for the pictures, `Phone` and `Sound` on that of the program. Those for a
//! track of music come on the queue of the sounds (`app/sound.m`).

use std::cell::RefCell;
use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use micro_canvas::canvas::Screen;
use micro_canvas::fingers::Touch;
use micro_canvas::gpu::Refused;
use micro_canvas::letters::{Measure, Pen};
use micro_hosted::{HostedHost, StdinReader, phone, sound};
use micro_ports::StdinRead;

use crate::letters::{Bounds, divide_by_alpha};
use crate::phone::link;
use crate::pictures::{Assets, Png};
use crate::run::{Device, NO_RENDERER, Program, run};
use crate::sound::{NOT_SOUND, Reader, Shape, Sounds, Track, Untaken};
use crate::store::Kept;
use crate::window::Window;

static SHOWN: OnceLock<Shown> = OnceLock::new();

/// What the app shows, from its start until iOS ends it.
struct Shown {
    window: Arc<Window>,
    layer: Layer,
    /// The pixels in a point.
    density: f32,
}

impl Shown {
    fn pixels(&self) -> (u32, u32) {
        let (width, height) = Screen::size(&*self.window);
        let pixels = |points: f32| (points * self.density).round() as u32;
        (pixels(width), pixels(height))
    }

    /// The renderer starts with the first layer and then draws, and with each
    /// other one it draws the last frame again.
    fn give_layer(&'static self) {
        let app = micro_vulkan::App {
            log,
            pen: || Some(Box::<Letters>::default()),
            refused: Refused::IsLeftOut,
        };
        let (width, height) = self.pixels();
        micro_vulkan::gpu_window(Box::new(self.layer), width, height, &*self.window, app);
    }
}

/// Each request waits 3 seconds at most, and the first start of Metal may take
/// longer.
const REQUESTS: u32 = 10;

#[derive(Clone, Copy)]
struct Layer(*mut c_void);

// SAFETY: the layer is never let go (`micro_ios_start`), and the count of an
// object of Objective-C is atomic. The renderer draws in it on its own thread
// while UIKit places it on the main one: Core Animation keeps its layers sound
// when several threads call them (`CATransaction.lock`). `drawableSize` is of the
// renderer alone: MoltenVK sets it with each swapchain, to the bounds that the
// layer has then. The main thread changes the bounds and tells of it after. Both
// set `contentsGravity`: MoltenVK with each swapchain, the main thread with each
// new size.
unsafe impl Send for Layer {}

// SAFETY: as above, and a shared one is only copied.
unsafe impl Sync for Layer {}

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

unsafe extern "C" {
    /// Fills `bounds`, or answers false.
    fn micro_ios_measure(text: *const u8, length: usize, size: f32, bounds: *mut Bounds) -> bool;

    /// Writes a text of an opaque color over `width * height` clear pixels,
    /// whose first one is at `left` and `top` from its start on the baseline.
    fn micro_ios_write(
        text: *const u8,
        length: usize,
        size: f32,
        color: u32,
        left: i32,
        top: i32,
        width: usize,
        height: usize,
        pixels: *mut u32,
    ) -> bool;

    /// Puts the PNG of `width * height` pixels in `pixels`, with the alpha in
    /// the colors, or answers false when nothing of it decodes. It is a file, or
    /// with no name there the `length` bytes of `png`.
    fn micro_ios_picture(
        file: *const c_char,
        png: *const u8,
        length: usize,
        width: usize,
        height: usize,
        pixels: *mut u32,
    ) -> bool;

    /// The calls of `phone::Ops`.
    fn micro_ios_open_url(url: *const u8, length: usize);
    fn micro_ios_share_text(text: *const u8, length: usize);
    fn micro_ios_clipboard_set(text: *const u8, length: usize);
    fn micro_ios_clipboard_get(out: *mut u8, length: usize) -> i32;
    fn micro_ios_language(out: *mut u8, length: usize) -> i32;
    safe fn micro_ios_vibrate();

    /// The calls of `sound::Ops`. A clip is copied before it returns, and 0 is
    /// none: for another one `micro_ios_clip_taken` comes once. The app owns a track from then on.
    fn micro_ios_clip(samples: *const f32, frames: usize, channels: usize, rate: f64) -> i32;
    safe fn micro_ios_play(clip: i32, volume: f32, rate: f32) -> i32;
    safe fn micro_ios_stop(stream: i32);
    safe fn micro_ios_unload(clip: i32);
    fn micro_ios_music(track: *mut c_void, volume: f32);
    safe fn micro_ios_music_volume(volume: f32);
    safe fn micro_ios_pause_music(paused: bool);
    safe fn micro_ios_stop_music();
    safe fn micro_ios_sound_over();

    /// A file that iOS decodes, or null. Its samples have all channels together.
    fn micro_ios_file_open(
        name: *const c_char,
        rate: *mut f64,
        channels: *mut usize,
    ) -> *mut c_void;
    fn micro_ios_file_read(file: *mut c_void, samples: *mut f32, frames: usize) -> usize;
    fn micro_ios_file_rewind(file: *mut c_void) -> bool;
    fn micro_ios_file_close(file: *mut c_void);
}

/// An `AVAudioFile`.
struct Decoded {
    file: *mut c_void,
    rate: f64,
    channels: usize,
}

// SAFETY: the file is of no thread, and only this has it.
unsafe impl Send for Decoded {}

impl Drop for Decoded {
    fn drop(&mut self) {
        // SAFETY: it is open, and nobody uses it after.
        unsafe { micro_ios_file_close(self.file) }
    }
}

impl Reader for Decoded {
    fn shape(&self) -> Shape {
        Shape {
            rate: self.rate,
            channels: self.channels,
        }
    }

    fn read(&mut self, out: &mut [f32]) -> usize {
        // SAFETY: the file is open, and `out` has so many frames.
        unsafe { micro_ios_file_read(self.file, out.as_mut_ptr(), out.len() / self.channels) }
    }

    fn rewind(&mut self) -> bool {
        // SAFETY: the file is open.
        unsafe { micro_ios_file_rewind(self.file) }
    }
}

fn open_sound(file: &Path) -> Option<Box<dyn Reader>> {
    let name = CString::new(file.as_os_str().as_bytes()).ok()?;
    let (mut rate, mut channels) = (0.0, 0);
    // SAFETY: the name and the two numbers live longer than the call.
    let file = unsafe { micro_ios_file_open(name.as_ptr(), &raw mut rate, &raw mut channels) };
    if file.is_null() {
        return None;
    }
    Some(Box::new(Decoded {
        file,
        rate,
        channels,
    }))
}

/// A track that the program asked for, which is open once it starts.
struct Asked {
    file: PathBuf,
    repeat: bool,
    track: Option<Track>,
}

/// Opens the track, or says why not.
///
/// # Safety
/// `asked` is a track that `micro_ios_music` was given and is not closed, which
/// nobody else uses meanwhile, and the numbers can be written.
#[unsafe(no_mangle)]
unsafe extern "C" fn micro_ios_track_open(
    asked: *mut Asked,
    rate: *mut f64,
    channels: *mut usize,
) -> bool {
    // SAFETY: as the contract says.
    let asked = unsafe { &mut *asked };
    match Track::open(&asked.file, open_sound) {
        Ok((track, shape)) => {
            asked.track = Some(track);
            // SAFETY: as the contract says.
            unsafe {
                rate.write(shape.rate);
                channels.write(shape.channels);
            }
            true
        }
        Err(_) => {
            let file = asked.file.display();
            log(&format!("ios: no music, as this does not play: {file}"));
            false
        }
    }
}

/// # Safety
/// As for `micro_ios_track_open`, and `samples` has `frames` of each channel.
#[unsafe(no_mangle)]
unsafe extern "C" fn micro_ios_track_fill(
    asked: *mut Asked,
    samples: *mut f32,
    frames: usize,
) -> usize {
    // SAFETY: as the contract says.
    let asked = unsafe { &mut *asked };
    let Some(track) = &mut asked.track else {
        return 0;
    };
    // SAFETY: as the contract says, and the app has set each sample once.
    let out = unsafe { std::slice::from_raw_parts_mut(samples, frames * track.channels()) };
    track.fill(out, asked.repeat)
}

/// # Safety
/// As for `micro_ios_track_open`, and nobody uses it after.
#[unsafe(no_mangle)]
unsafe extern "C" fn micro_ios_track_close(asked: *mut Asked) {
    // SAFETY: it comes from the `Box` of `play_music`.
    drop(unsafe { Box::from_raw(asked) });
}

static UNTAKEN: LazyLock<Untaken> = LazyLock::new(Untaken::default);

/// Longer than an engine takes to start.
const BEHIND: Duration = Duration::from_secs(3);

/// The queue of the sounds has a clip of `micro_ios_clip`.
#[unsafe(no_mangle)]
extern "C" fn micro_ios_clip_taken() {
    UNTAKEN.take();
}

struct Speaker {
    sounds: Sounds,
}

impl sound::Player for Speaker {
    fn play(&self, clip: i32, volume: f32, rate: f32) -> i32 {
        micro_ios_play(clip, volume, rate)
    }

    fn stop(&self, stream: i32) {
        micro_ios_stop(stream);
    }

    fn unload(&self, clip: i32) {
        micro_ios_unload(clip);
    }

    fn music_volume(&self, volume: f32) {
        micro_ios_music_volume(volume);
    }

    fn pause_music(&self, paused: bool) {
        micro_ios_pause_music(paused);
    }

    fn stop_music(&self) {
        micro_ios_stop_music();
    }

    fn release(&self) {
        micro_ios_sound_over();
    }
}

impl sound::Ops for Speaker {
    fn load(&self, name: &str) -> i32 {
        let clip = match self.sounds.clip(name) {
            Ok(clip) => clip,
            Err(refused) => return refused,
        };
        let Shape { rate, channels } = clip.shape;
        let frames = clip.samples.len() / channels;
        if !UNTAKEN.add(BEHIND) {
            log("ios: many clips wait for the sounds, which are behind");
        }
        // SAFETY: the samples are so many, and live longer than the call.
        match unsafe { micro_ios_clip(clip.samples.as_ptr(), frames, channels, rate) } {
            0 => {
                UNTAKEN.take();
                NOT_SOUND
            }
            number => number,
        }
    }

    fn play_music(&self, name: &str, volume: f32, repeat: bool) -> i32 {
        let file = match self.sounds.music(name) {
            Ok(file) => file,
            Err(refused) => return refused,
        };
        let asked = Box::new(Asked {
            file,
            repeat,
            track: None,
        });
        // SAFETY: the app owns it until `micro_ios_track_close`.
        unsafe { micro_ios_music(Box::into_raw(asked).cast(), volume) }
        0
    }
}

struct UiKit;

impl phone::Ops for UiKit {
    fn open_url(&self, url: &str) {
        if let Some(url) = link(url) {
            // SAFETY: the app copies the text before it returns.
            unsafe { micro_ios_open_url(url.as_ptr(), url.len()) }
        }
    }

    fn share_text(&self, text: &str) {
        // SAFETY: as in `open_url`.
        unsafe { micro_ios_share_text(text.as_ptr(), text.len()) }
    }

    fn clipboard_set(&self, text: &str) {
        // SAFETY: as in `open_url`.
        unsafe { micro_ios_clipboard_set(text.as_ptr(), text.len()) }
    }

    fn clipboard_get(&self, out: &mut [u8]) -> i32 {
        // SAFETY: the app writes so many bytes at most, before it returns.
        unsafe { micro_ios_clipboard_get(out.as_mut_ptr(), out.len()) }
    }

    fn language(&self, out: &mut [u8]) -> i32 {
        // SAFETY: as in `clipboard_get`.
        unsafe { micro_ios_language(out.as_mut_ptr(), out.len()) }
    }

    fn vibrate(&self, ms: i64) {
        if ms > 0 {
            micro_ios_vibrate();
        }
    }

    fn sensors(&self, _: bool) {}

    fn release(&self) {}
}

fn decode(png: Png<'_>, width: usize, height: usize, out: &mut [u32]) -> bool {
    assert_eq!(width * height, out.len());
    let (file, png) = match png {
        Png::File(file) => match CString::new(file.as_os_str().as_bytes()) {
            Ok(file) => (Some(file), &[][..]),
            Err(_) => return false,
        },
        Png::Bytes(png) => (None, png),
    };
    let name = file.as_ref().map_or(ptr::null(), |file| file.as_ptr());
    // SAFETY: the name and the bytes live longer than the call, and `out` has that
    // many pixels and is not used meanwhile.
    let decoded = unsafe {
        micro_ios_picture(
            name,
            png.as_ptr(),
            png.len(),
            width,
            height,
            out.as_mut_ptr(),
        )
    };
    divide_by_alpha(out);
    decoded
}

/// Core Text. The app keeps nothing between two calls, so the text measured
/// last is here.
#[derive(Default)]
struct Letters {
    last: RefCell<Option<(String, f32, u32, Measure)>>,
}

impl Pen for Letters {
    fn measure(&self, text: &str, size: f32, color: u32) -> Option<Measure> {
        let mut bounds = Bounds::default();
        // SAFETY: the text and `bounds` live longer than the call.
        let measured =
            unsafe { micro_ios_measure(text.as_ptr(), text.len(), size, &raw mut bounds) };
        let measure = if measured {
            bounds.measure()?
        } else {
            return None;
        };
        *self.last.borrow_mut() = Some((text.to_owned(), size, color, measure));
        Some(measure)
    }

    fn pixels(&self, out: &mut [u32]) -> bool {
        let last = self.last.borrow();
        let Some((text, size, color, measure)) = last.as_ref() else {
            return false;
        };
        let (width, height) = (measure.width, measure.height);
        if width.checked_mul(height) != Some(out.len()) {
            return false;
        }
        out.fill(0);
        // SAFETY: the text lives longer than the call, and `out` has that many
        // pixels and is not used meanwhile.
        let written = unsafe {
            micro_ios_write(
                text.as_ptr(),
                text.len(),
                *size,
                *color,
                measure.left,
                measure.top,
                width,
                height,
                out.as_mut_ptr(),
            )
        };
        divide_by_alpha(out);
        written
    }
}

fn log(line: &str) {
    eprintln!("{line}");
}

/// Runs the program in a layer of so many points, with `density` pixels in
/// each. Its pictures are in the folder `assets`, which may not be there, and
/// what it keeps goes in the folder `kept`. The output goes to stdout, and the
/// log to stderr.
///
/// # Safety
/// `program` has `length` bytes, `assets` and `kept` are strings of C, and
/// `layer` is a `CAMetalLayer` that lives as long as the process.
#[unsafe(no_mangle)]
unsafe extern "C" fn micro_ios_start(
    program: *const u8,
    length: usize,
    assets: *const c_char,
    kept: *const c_char,
    layer: *mut c_void,
    width: f32,
    height: f32,
    density: f32,
) {
    if program.is_null() || length == 0 {
        return log("ios: the program is empty");
    }
    let shown = Shown {
        window: Arc::new(Window::new((width, height), log)),
        layer: Layer(layer),
        density,
    };
    if SHOWN.set(shown).is_err() {
        return log("ios: a program runs already");
    }
    let Some(shown) = SHOWN.get() else { return };
    let window = &shown.window;
    // SAFETY: as the contract says.
    let program = unsafe { std::slice::from_raw_parts(program, length) }.to_vec();
    let [assets, folder] = [assets, kept].map(|path| {
        // SAFETY: as the contract says.
        PathBuf::from(OsStr::from_bytes(
            unsafe { CStr::from_ptr(path) }.to_bytes(),
        ))
    });
    let kept = Kept {
        folder,
        assets: assets.clone(),
    };
    let speaker = Speaker {
        sounds: Sounds {
            folder: assets.clone(),
            open: open_sound,
        },
    };
    let assets = Assets {
        folder: assets,
        decode,
    };
    shown.give_layer();
    std::thread::spawn(move || {
        let running = || {
            // A hidden app has no layer to turn it on with.
            let mut asks = (0..REQUESTS).inspect(|_| window.wait_visible());
            if !asks.any(|_| micro_vulkan::set_enabled(true)) {
                return Err(NO_RENDERER.into());
            }
            let program = Program {
                bytes: program,
                window: window.clone(),
                host: Box::new(|| HostedHost::new(NoStdin).by_lines()),
                log: Box::new(log),
            };
            let device = Device {
                pictures: &assets,
                store: &kept,
                phone: &UiKit,
                sound: &speaker,
                draws: &micro_vulkan::wanted,
            };
            run(program, &device)
        };
        let end = catch_unwind(AssertUnwindSafe(running))
            .unwrap_or_else(|_| Err("the VM panicked: please report it".into()));
        window.end();
        match end {
            Ok(code) => log(&format!("ios: the program ended with code {code}")),
            Err(text) => log(&format!("ios: the program failed: {text}")),
        }
        // The renderer ends after the last frame. One that gives up, on that
        // frame too, looks for a window until its run is over.
        while micro_vulkan::wanted() {
            std::thread::sleep(Duration::from_secs(1));
        }
        micro_vulkan::reset();
    });
}

/// The layer has another size, in points. The renderer then makes new images and
/// draws the last frame in them. With no layer it does so when it gets one.
#[unsafe(no_mangle)]
extern "C" fn micro_ios_resize(width: f32, height: f32) {
    let Some(shown) = SHOWN.get() else { return };
    if shown.window.resize((width, height)) {
        let (width, height) = shown.pixels();
        micro_vulkan::gpu_resize(width, height);
    }
}

/// The app goes to the background, or comes back. There iOS refuses the work of
/// the GPU, and MoltenVK then loses its device, so the renderer has no layer
/// meanwhile. This waits until the GPU is done, 2 seconds at most.
#[unsafe(no_mangle)]
extern "C" fn micro_ios_hide(hidden: bool) {
    let Some(shown) = SHOWN.get() else { return };
    let window = &shown.window;
    // The app is active also as it starts, and after a look at the notifications.
    if window.hidden() == hidden {
        return;
    }
    if hidden {
        window.hide(true);
        let done = micro_vulkan::gpu_gone();
        let still = if done {
            ""
        } else {
            ", and the GPU is not done"
        };
        return log(&format!("ios: hidden{still}"));
    }
    // A program that is over left its picture in the layer, and its renderer
    // has ended or gave up.
    if micro_vulkan::wanted() || !window.over() {
        shown.give_layer();
    }
    // Its program goes on after that, or it may ask for the renderer too soon.
    window.hide(false);
    log("ios: visible again");
}

/// `kind` is the place in `Touch`, and `pointer` a number that is of one
/// finger while it is down.
#[unsafe(no_mangle)]
extern "C" fn micro_ios_touch(kind: usize, pointer: i64, x: f32, y: f32) {
    const KINDS: [Touch; 4] = [Touch::Down, Touch::Move, Touch::Up, Touch::Taken];
    if let Some(shown) = SHOWN.get() {
        shown.window.touch(KINDS[kind], pointer, x, y);
    }
}
