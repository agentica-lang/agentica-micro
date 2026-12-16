//! The ESP32-S3 board (the AVM badge): the host the VM sees and the run of
//! the embedded program. The firmware (`firmware.rs`) supplies the hardware.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::{format, rc::Rc, vec::Vec};

use core::{cell::RefCell, num::NonZeroUsize};

use embedded_graphics::geometry::{OriginDimensions, Size};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::primitives::Rectangle;
use micro_ports::{
    Clock, Console, Host, HostCall, HostFunction, HostRegistry, HostReturn, HostType, HostValue,
    Memory, StdinRead, WriteError,
};
use micro_vm::{Code, Diagnostic, Exit, Run, Span, Status, TURN_STEPS, Vm, run_to_end};

/// The GIF decoder the firmware plays on the panel.
pub mod gif;

/// A serial line: takes all the bytes or drops them (no host listening).
pub trait Serial {
    fn write(&mut self, bytes: &[u8]);
    fn flush(&mut self);
    /// Called while the board waits for input, so a line with a screen
    /// can animate. The default line does nothing here.
    fn tick(&mut self) {}
    /// Whether the GIF player is running on the line: a key read
    /// while it plays stops it and is spent doing so.
    fn playing(&self) -> bool {
        false
    }
    /// Stops the GIF player and clears the screen.
    fn stop_playing(&mut self) {}
    /// Opens the embedded GIF for the `Screen` module: shows the
    /// first frame. `false` where the line has no screen player.
    fn gif_open(&mut self) -> bool {
        false
    }
    /// Shows the next GIF frame and returns its delay in
    /// milliseconds; `None` when no clip is playing.
    fn gif_next(&mut self) -> Option<u32> {
        None
    }
    /// Stops the GIF player and clears the screen.
    fn gif_close(&mut self) {}
    /// Puts the line in draw mode (`Screen.mode("draw")`);
    /// `false` where the line has no panel to draw on.
    fn enter_draw(&mut self) -> bool {
        false
    }
    /// Leaves draw mode (`Screen.mode("text")`): the panel
    /// clears and stdout is text again. While in draw mode
    /// stdout is dropped; drawing goes through this module.
    fn exit_draw(&mut self) {}
    /// Draws a line on the canvas for `Screen.line`; `false`
    /// where the line has no screen to draw on.
    fn draw_line(
        &mut self,
        _x1: i32,
        _y1: i32,
        _x2: i32,
        _y2: i32,
        _color: u32,
        _width: u32,
    ) -> bool {
        false
    }
    /// Draws a filled rectangle for `Screen.rect`.
    fn draw_rect(&mut self, _x: i32, _y: i32, _w: i32, _h: i32, _color: u32) -> bool {
        false
    }
    /// Draws text for `Screen.text` at the panel origin.
    fn draw_text(&mut self, _x: i32, _y: i32, _color: u32, _text: &str) -> bool {
        false
    }
    /// Presents the canvas for `Screen.present`.
    fn present_frame(&mut self) -> bool {
        false
    }
}

/// Where key bytes come from, one at a time (the badge keyboard). `None`
/// from a read means no key is down right now, not the end of input.
pub trait Keys {
    fn next_byte(&mut self) -> Option<u8>;
}

/// The badge panel size, landscape.
pub const PANEL_W: usize = 320;
pub const PANEL_H: usize = 240;

/// The inclusive box a present streams, and the box remembered
/// for the next one: the stream covers the union of what this
/// frame drew (`dirty`) and what the panel still shows from
/// the last frame (`presented`), but the remembered box is
/// only this frame's content, so the streamed area shrinks
/// back down as soon as a frame draws less. With neither, the
/// whole panel streams.
/// An inclusive panel box: `(x0, y0, x1, y1)`.
pub type PanelBox = (i32, i32, i32, i32);

pub fn stream_box(
    dirty: Option<PanelBox>,
    presented: Option<PanelBox>,
) -> (PanelBox, Option<PanelBox>) {
    let stream = match (dirty, presented) {
        (Some(d), Some(p)) => (d.0.min(p.0), d.1.min(p.1), d.2.max(p.2), d.3.max(p.3)),
        (Some(d), None) => d,
        (None, Some(p)) => p,
        (None, None) => (0, 0, PANEL_W as i32 - 1, PANEL_H as i32 - 1),
    };
    (stream, dirty)
}

#[cfg(test)]
mod stream_box_tests {
    use super::stream_box;

    #[test]
    fn stream_box_cases() {
        let full = (0, 0, 319, 239);
        let small = (10, 10, 20, 20);
        let cases = [
            ((None, None), (full, None)),
            ((Some(small), None), (small, Some(small))),
            ((None, Some(small)), (small, None)),
            (
                (Some(small), Some((0, 0, 100, 100))),
                ((0, 0, 100, 100), Some(small)),
            ),
        ];
        for ((dirty, presented), expected) in cases {
            assert_eq!(stream_box(dirty, presented), expected);
        }
        // Shrinking: after a full first frame, a small second
        // frame streams the union once, then only itself.
        let (_, remembered) = stream_box(Some(full), None);
        let (stream, remembered) = stream_box(Some(small), remembered);
        assert_eq!(stream, full);
        let (stream, _) = stream_box(Some(small), remembered);
        assert_eq!(stream, small);
    }
}

/// An offscreen panel in RAM: drawing here is plain memory writes
/// (no SPI transactions), and the firmware blits it by rows. The
/// slice holds `PANEL_W * PANEL_H` pixels, row major.
pub struct Canvas<'a>(pub &'a mut [Rgb565]);

impl OriginDimensions for Canvas<'_> {
    fn size(&self) -> Size {
        Size::new(PANEL_W as u32, PANEL_H as u32)
    }
}

impl embedded_graphics::draw_target::DrawTarget for Canvas<'_> {
    type Color = Rgb565;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = embedded_graphics::Pixel<Self::Color>>,
    {
        for pixel in pixels {
            let point = pixel.0;
            if (0..PANEL_W as i32).contains(&point.x)
                && (0..PANEL_H as i32).contains(&point.y)
                && let Some(slot) = self
                    .0
                    .get_mut((point.y as usize) * PANEL_W + point.x as usize)
            {
                *slot = pixel.1;
            }
        }
        Ok(())
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Self::Color>,
    {
        let width = area.size.width as usize;
        if width == 0 {
            return Ok(());
        }
        // Only the area's pixels are consumed: fill_solid passes an
        // endless repeat iterator and expects the count to be taken
        // from the area, not from the iterator.
        let count = width.saturating_mul(area.size.height as usize);
        let right = area.top_left.x + width as i32;
        let (mut x, mut y) = (area.top_left.x, area.top_left.y);
        for color in colors.into_iter().take(count) {
            if (0..PANEL_W as i32).contains(&x)
                && (0..PANEL_H as i32).contains(&y)
                && let Some(slot) = self.0.get_mut((y as usize) * PANEL_W + x as usize)
            {
                *slot = color;
            }
            x += 1;
            if x >= right {
                x = area.top_left.x;
                y += 1;
            }
        }
        Ok(())
    }
}

/// The ports of the board: program output on `out`, errors on `err` (the
/// same line on the badge), the time in microseconds since boot, and the
/// free bytes of the heap. The state sits behind a shared cell so the
/// `Screen` module functions and the ports see the same board.
pub struct Board<'a> {
    inner: Rc<RefCell<Inner<'a>>>,
}

struct Inner<'a> {
    out: &'a mut dyn Serial,
    err: Option<&'a mut dyn Serial>,
    keys: Option<&'a mut dyn Keys>,
    now_us: fn() -> u64,
    free: fn() -> usize,
    /// Id of the open `Screen` clip, if any; ids are never reused.
    clip: Option<u64>,
    next_id: u64,
    /// Whether `Screen.mode("draw")` is in effect; drawing calls
    /// outside draw mode fail instead of drawing on the text canvas.
    draw: bool,
}

/// The resource type name of the `Screen` module's clip.
pub const CLIP: &str = "Screen.Clip";

const ARGUMENTS: &str = "unexpected arguments";

impl<'a> Board<'a> {
    pub fn new(
        out: &'a mut dyn Serial,
        err: Option<&'a mut dyn Serial>,
        keys: Option<&'a mut dyn Keys>,
        now_us: fn() -> u64,
        free: fn() -> usize,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                out,
                err,
                keys,
                now_us,
                free,
                clip: None,
                next_id: 1,
                draw: false,
            })),
        }
    }

    fn call(
        inner: &Rc<RefCell<Inner<'_>>>,
        op: impl FnOnce(&mut Inner<'_>) -> Result<HostCall, &'static str>,
    ) -> Result<HostCall, &'static str> {
        let mut inner = inner.try_borrow_mut().map_err(|_| "the board is busy")?;
        op(&mut inner)
    }
}

impl Clock for Board<'_> {
    fn now_ns(&self) -> u64 {
        (self.inner.borrow().now_us)().saturating_mul(1000)
    }
}

impl Memory for Board<'_> {
    fn available(&self) -> usize {
        (self.inner.borrow().free)()
    }
}

impl Console for Board<'_> {
    /// A line goes out at its newline: USB-Serial-JTAG sends only a full
    /// 64-byte FIFO or a flush.
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        let mut inner = self.inner.borrow_mut();
        inner.out.write(bytes);
        if bytes.contains(&b'\n') {
            inner.out.flush();
        }
        Ok(())
    }

    fn flush_stdout(&mut self) -> Result<(), WriteError> {
        self.inner.borrow_mut().out.flush();
        Ok(())
    }

    /// Without a line of its own, stderr shares stdout's and flushes the
    /// same way.
    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        let mut inner = self.inner.borrow_mut();
        match &mut inner.err {
            Some(err) => err.write(bytes),
            None => {
                inner.out.write(bytes);
                if bytes.contains(&b'\n') {
                    inner.out.flush();
                }
            }
        }
        Ok(())
    }

    /// Keys are echoed on `out` as they are read, so typing shows on
    /// the console and the screen before the line is submitted. With
    /// no key source the input is at its end; with one and no key
    /// down, the VM waits (`Pending`) instead of seeing an EOF.
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        let mut inner = self.inner.borrow_mut();
        if inner.keys.is_none() {
            return StdinRead::Eof;
        }
        let mut filled = 0;
        while filled < buf.len() {
            // Scoped so the key borrow ends before the line is
            // echoed on `out` below.
            let byte = inner.keys.as_mut().and_then(|keys| keys.next_byte());
            let Some(byte) = byte else {
                break;
            };
            // Any key ends the GIF playback at once and is spent
            // doing so: the screen stops and clears, the key is
            // neither echoed nor passed on (it must not act as a
            // hub command such as `q` or `3`), and a bare newline
            // is queued so a reader blocked on a line — the hub
            // at its menu prompt or in its demo loop — wakes with
            // an empty line and shows the menu.
            if inner.out.playing() {
                inner.out.stop_playing();
                if let Some(slot) = buf.get_mut(filled) {
                    *slot = b'\n';
                }
                filled += 1;
                break;
            }
            if let Some(slot) = buf.get_mut(filled) {
                *slot = byte;
            }
            filled += 1;
            if byte == 8 {
                inner.out.write(b"\x08 \x08");
            } else {
                inner.out.write(&[byte]);
            }
        }
        inner.out.flush();
        match NonZeroUsize::new(filled) {
            Some(count) => StdinRead::Bytes(count),
            None => {
                // No key this time: only now spend time animating, so
                // a frame draw never sits between two key polls and
                // swallows a tap.
                inner.out.tick();
                StdinRead::Pending
            }
        }
    }
}

impl Board<'_> {
    /// Flushes the output, then waits, spinning, until the clock reaches
    /// `until_ns`.
    pub fn wait_until(&mut self, until_ns: u64) {
        self.flush();
        while self.now_ns() < until_ns {
            core::hint::spin_loop();
        }
    }

    pub fn flush(&mut self) {
        let mut inner = self.inner.borrow_mut();
        inner.out.flush();
        if let Some(err) = &mut inner.err {
            err.flush();
        }
    }
}

/// How a run ended, with what the board measures.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub steps: u64,
    /// Free heap bytes once the program is loaded.
    pub free_after_load: usize,
}

/// Loads and runs `bytes` to its end and writes a failure's diagnostic to
/// stderr. `wait` waits until a time in nanoseconds.
pub fn run<H: Host>(bytes: &[u8], host: &mut H, mut wait: impl FnMut(&mut H, u64)) -> Outcome {
    let mut vm = match Vm::load(bytes) {
        Ok(vm) => vm,
        Err(error) => {
            let text = format!("agentica-micro run: invalid bytecode: {error}");
            let _ = host.write_stderr_line(text.as_bytes());
            return Outcome {
                code: 2,
                steps: 0,
                free_after_load: host.available(),
            };
        }
    };
    let free_after_load = host.available();
    let exit = run_to_end(&mut vm, host, TURN_STEPS, |host, w| {
        if let Some(until) = w.until_ns {
            wait(host, until);
        }
    })
    .unwrap_or_else(|_| Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
    if let Exit::Failed(d) = &exit {
        let _ = host.write_stderr(vm.diagnostic_text(d).as_bytes());
    }
    let _ = host.flush_stdout();
    Outcome {
        code: exit.process_code(),
        steps: vm.steps(),
        free_after_load,
    }
}

fn clip_arg(inner: &Inner<'_>, args: &[HostValue]) -> Result<u64, &'static str> {
    let [HostValue::Resource(id)] = args else {
        return Err(ARGUMENTS);
    };
    if inner.clip != Some(*id) {
        return Err("the clip is closed");
    }
    Ok(*id)
}

fn screen_open(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    if !args.is_empty() {
        return Err(ARGUMENTS);
    }
    if inner.clip.is_some() {
        return Err("the clip is already open");
    }
    if !inner.out.gif_open() {
        return Err("no gif on this board");
    }
    let id = inner.next_id;
    inner.next_id = id.saturating_add(1);
    inner.clip = Some(id);
    Ok(HostCall::Done(HostValue::Resource(id)))
}

/// Shows the next frame and returns its delay in milliseconds,
/// or -1 when any key is down or the GIF has ended. A key stops
/// the playback here: the clip is closed and the screen cleared,
/// so a later `next` on it fails rather than resuming.
fn screen_next(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    clip_arg(inner, args)?;
    // The frame's display time starts now, not when the decode
    // finishes: the caller sleeps the returned delay, so hand
    // back what is left of it after the work below.
    let start = (inner.now_us)();
    let keyed = inner
        .keys
        .as_mut()
        .is_some_and(|keys| keys.next_byte().is_some());
    if keyed {
        inner.out.gif_close();
        inner.clip = None;
        return Ok(HostCall::Done(HostValue::Int(-1)));
    }
    match inner.out.gif_next() {
        Some(ms) => {
            let spent = (inner.now_us)().saturating_sub(start) / 1000;
            let left = ms.saturating_sub(spent.min(u64::from(u32::MAX)) as u32);
            Ok(HostCall::Done(HostValue::Int(i64::from(left))))
        }
        None => {
            // The GIF ended or stopped: close the player so the
            // clip does not linger half-open.
            inner.out.gif_close();
            inner.clip = None;
            Ok(HostCall::Done(HostValue::Int(-1)))
        }
    }
}

fn arg_int(args: &[HostValue], at: usize) -> Result<i64, &'static str> {
    match args.get(at) {
        Some(HostValue::Int(value)) => Ok(*value),
        _ => Err(ARGUMENTS),
    }
}

/// A panel coordinate, clamped so extents stay far from overflow.
fn coord(args: &[HostValue], at: usize) -> Result<i32, &'static str> {
    Ok(arg_int(args, at)?.clamp(-512, 1024) as i32)
}

fn packed(args: &[HostValue], at: usize) -> Result<u32, &'static str> {
    Ok(arg_int(args, at)?.clamp(0, 0xFFFF) as u32)
}

fn screen_line(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    if args.len() != 6 {
        return Err(ARGUMENTS);
    }
    if !inner.draw {
        return Err("draw mode is off");
    }
    let drawn = inner.out.draw_line(
        coord(args, 0)?,
        coord(args, 1)?,
        coord(args, 2)?,
        coord(args, 3)?,
        packed(args, 4)?,
        arg_int(args, 5)?.clamp(1, 16) as u32,
    );
    if drawn {
        Ok(HostCall::Done(HostValue::Void))
    } else {
        Err("no screen here")
    }
}

fn screen_rect(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    if args.len() != 5 {
        return Err(ARGUMENTS);
    }
    if !inner.draw {
        return Err("draw mode is off");
    }
    let drawn = inner.out.draw_rect(
        coord(args, 0)?,
        coord(args, 1)?,
        arg_int(args, 2)?.clamp(0, 1024) as i32,
        arg_int(args, 3)?.clamp(0, 1024) as i32,
        packed(args, 4)?,
    );
    if drawn {
        Ok(HostCall::Done(HostValue::Void))
    } else {
        Err("no screen here")
    }
}

fn screen_text(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    let [
        HostValue::Int(x),
        HostValue::Int(y),
        HostValue::Int(color),
        HostValue::String(text),
    ] = args
    else {
        return Err(ARGUMENTS);
    };
    if !inner.draw {
        return Err("draw mode is off");
    }
    let drawn = inner.out.draw_text(
        (*x).clamp(-512, 1024) as i32,
        (*y).clamp(-512, 1024) as i32,
        (*color).clamp(0, 0xFFFF) as u32,
        text,
    );
    if drawn {
        Ok(HostCall::Done(HostValue::Void))
    } else {
        Err("no screen here")
    }
}

fn screen_present(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    if !args.is_empty() {
        return Err(ARGUMENTS);
    }
    if inner.out.present_frame() {
        Ok(HostCall::Done(HostValue::Void))
    } else {
        Err("no screen here")
    }
}

/// One keyboard byte if a key is down right now, else -1.
fn screen_key(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    if !args.is_empty() {
        return Err(ARGUMENTS);
    }
    let byte = inner
        .keys
        .as_mut()
        .and_then(|keys| keys.next_byte())
        .map_or(-1, i64::from);
    Ok(HostCall::Done(HostValue::Int(byte)))
}

fn screen_mode(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    let [HostValue::String(mode)] = args else {
        return Err(ARGUMENTS);
    };
    match mode.as_str() {
        "draw" => {
            if !inner.out.enter_draw() {
                return Err("no screen here");
            }
            // Draw mode takes the panel over: a playing GIF stops.
            if inner.clip.is_some() {
                inner.out.gif_close();
                inner.clip = None;
            }
            inner.draw = true;
        }
        "text" => {
            inner.out.exit_draw();
            inner.draw = false;
        }
        _ => return Err("unknown mode"),
    }
    Ok(HostCall::Done(HostValue::Void))
}

/// Closes a clip. Infallible and idempotent, as declared: the
/// playback may already have stopped (a key, the GIF ending, or
/// entering draw mode), and closing again is not an error.
fn screen_close(inner: &mut Inner<'_>, args: &[HostValue]) -> Result<HostCall, &'static str> {
    let [HostValue::Resource(id)] = args else {
        return Err(ARGUMENTS);
    };
    if inner.clip == Some(*id) {
        inner.out.gif_close();
        inner.clip = None;
    }
    Ok(HostCall::Done(HostValue::Void))
}

/// Loads and runs `bytes` with the `Screen` module registered, to
/// its end; `wait` waits until a time in nanoseconds.
pub fn run_with_screen(
    bytes: &[u8],
    board: &mut Board<'_>,
    mut wait: impl FnMut(&mut Board<'_>, u64),
) -> Outcome {
    static ONE_CLIP: [HostType; 1] = [HostType::Resource(CLIP)];
    static ONE_STRING: [HostType; 1] = [HostType::String];
    static SIX_INTS: [HostType; 6] = [HostType::Int; 6];
    static FIVE_INTS: [HostType; 5] = [HostType::Int; 5];
    static TEXT_ARGS: [HostType; 4] = [
        HostType::Int,
        HostType::Int,
        HostType::Int,
        HostType::String,
    ];
    let open = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_open(i, &args))
    };
    let next = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_next(i, &args))
    };
    let close = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_close(i, &args))
    };
    let mode = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_mode(i, &args))
    };
    let line = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_line(i, &args))
    };
    let rect = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_rect(i, &args))
    };
    let text = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_text(i, &args))
    };
    let present = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_present(i, &args))
    };
    let key = {
        let inner = board.inner.clone();
        move |args: Vec<HostValue>| Board::call(&inner, |i| screen_key(i, &args))
    };
    let functions = [
        HostFunction {
            key: "Screen.open",
            params: &[],
            returns: HostReturn::Result(HostType::Resource(CLIP)),
            call: &open,
        },
        HostFunction {
            key: "Screen.next",
            params: &ONE_CLIP,
            returns: HostReturn::Result(HostType::Int),
            call: &next,
        },
        HostFunction {
            key: "Screen.close",
            params: &ONE_CLIP,
            returns: HostReturn::Value(HostType::Void),
            call: &close,
        },
        HostFunction {
            key: "Screen.mode",
            params: &ONE_STRING,
            returns: HostReturn::Result(HostType::Void),
            call: &mode,
        },
        HostFunction {
            key: "Screen.line",
            params: &SIX_INTS,
            returns: HostReturn::Result(HostType::Void),
            call: &line,
        },
        HostFunction {
            key: "Screen.rect",
            params: &FIVE_INTS,
            returns: HostReturn::Result(HostType::Void),
            call: &rect,
        },
        HostFunction {
            key: "Screen.text",
            params: &TEXT_ARGS,
            returns: HostReturn::Result(HostType::Void),
            call: &text,
        },
        HostFunction {
            key: "Screen.present",
            params: &[],
            returns: HostReturn::Result(HostType::Void),
            call: &present,
        },
        HostFunction {
            key: "Screen.key",
            params: &[],
            returns: HostReturn::Value(HostType::Int),
            call: &key,
        },
    ];
    let mut vm = match Vm::load_with_registry(bytes, HostRegistry::new(&functions)) {
        Ok(vm) => vm,
        Err(error) => {
            let text = format!("agentica-micro run: invalid bytecode: {error}");
            let _ = board.write_stderr_line(text.as_bytes());
            return Outcome {
                code: 2,
                steps: 0,
                free_after_load: board.available(),
            };
        }
    };
    let free_after_load = board.available();
    // Drive the VM turn by turn (as `run_to_end` does) so a clip
    // the program lets go of without closing is stopped here:
    // after every turn, drain the releases and close a Clip
    // whose last copy is gone.
    let exit = loop {
        let status = vm.run(board, TURN_STEPS);
        for release in vm.take_releases() {
            if release.name == CLIP {
                let _ = Board::call(&board.inner, |i| {
                    if i.clip == Some(release.id) {
                        i.out.gif_close();
                        i.clip = None;
                    }
                    Ok(HostCall::Done(HostValue::Void))
                });
            }
        }
        match status {
            Status::Yielded => {}
            Status::Waiting(w) if w.until_ns.is_none() && !w.stdin => {
                break Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0)));
            }
            Status::Waiting(w) => {
                if let Some(until) = w.until_ns {
                    wait(board, until);
                }
            }
            Status::Finished(exit) => break exit,
        }
    };
    if let Exit::Failed(d) = &exit {
        let _ = board.write_stderr(vm.diagnostic_text(d).as_bytes());
    }
    let _ = board.flush_stdout();
    Outcome {
        code: exit.process_code(),
        steps: vm.steps(),
        free_after_load,
    }
}
