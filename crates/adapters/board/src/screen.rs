//! The `Screen` host module of a board with a panel (the declaration
//! in `boards/esp32s3/screen.agc`): the panel operations behind the
//! `Panel` trait, the resource type of a clip, and the one function
//! table both the real adapter and the hosted stub register, so the
//! two cannot drift apart.

use alloc::vec::Vec;

use micro_ports::{HostCall, HostFunction, HostReturn, HostType, HostValue};

/// The resource type name of a `Screen` clip.
pub const CLIP: &str = "Screen.Clip";

/// Why a panel did not open a GIF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GifError {
    /// No screen to play on (no panel, or no room for its canvas).
    NoScreen,
    /// The bytes do not decode to a first frame.
    Undecodable,
}

/// A board panel: a GIF player and a drawing canvas. Every method
/// defaults to "no panel here", so a console line with no screen
/// behind it simply declines.
pub trait Panel {
    /// Whether the GIF player is running: a key read while it
    /// plays stops it and is spent doing so.
    fn playing(&self) -> bool {
        false
    }
    /// Stops the GIF player and clears the screen.
    fn stop_playing(&mut self) {}
    /// Opens a GIF the firmware embeds: shows its first frame.
    fn gif_open(&mut self, _gif: &'static [u8]) -> Result<(), GifError> {
        Err(GifError::NoScreen)
    }
    /// Shows the next GIF frame and returns its delay in
    /// milliseconds; `None` when no clip is playing.
    fn gif_next(&mut self) -> Option<u32> {
        None
    }
    /// Stops the GIF player and clears the screen.
    fn gif_close(&mut self) {}
    /// Puts the panel in draw mode (`Screen.mode("draw")`).
    fn enter_draw(&mut self) -> bool {
        false
    }
    /// Leaves draw mode (`Screen.mode("text")`).
    fn exit_draw(&mut self) {}
    /// Draws a line on the canvas for `Screen.line`.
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

type Call<'a> = &'a dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>;

/// The `Screen` function table over nine call handlers, in the
/// declaration's order. The handlers own the state; this table is
/// the one place the signatures live.
#[allow(clippy::too_many_arguments)]
pub fn functions<'a>(
    load_gif: Call<'a>,
    next: Call<'a>,
    close: Call<'a>,
    mode: Call<'a>,
    line: Call<'a>,
    rect: Call<'a>,
    text: Call<'a>,
    present: Call<'a>,
    key: Call<'a>,
) -> [HostFunction<'a>; 9] {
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
    [
        HostFunction {
            key: "Screen.load_gif",
            params: &ONE_STRING,
            returns: HostReturn::Result(HostType::Resource(CLIP)),
            call: load_gif,
        },
        HostFunction {
            key: "Screen.next",
            params: &ONE_CLIP,
            returns: HostReturn::Result(HostType::Int),
            call: next,
        },
        HostFunction {
            key: "Screen.close",
            params: &ONE_CLIP,
            returns: HostReturn::Value(HostType::Void),
            call: close,
        },
        HostFunction {
            key: "Screen.mode",
            params: &ONE_STRING,
            returns: HostReturn::Result(HostType::Void),
            call: mode,
        },
        HostFunction {
            key: "Screen.line",
            params: &SIX_INTS,
            returns: HostReturn::Result(HostType::Void),
            call: line,
        },
        HostFunction {
            key: "Screen.rect",
            params: &FIVE_INTS,
            returns: HostReturn::Result(HostType::Void),
            call: rect,
        },
        HostFunction {
            key: "Screen.text",
            params: &TEXT_ARGS,
            returns: HostReturn::Result(HostType::Void),
            call: text,
        },
        HostFunction {
            key: "Screen.present",
            params: &[],
            returns: HostReturn::Result(HostType::Void),
            call: present,
        },
        HostFunction {
            key: "Screen.key",
            params: &[],
            returns: HostReturn::Value(HostType::Int),
            call: key,
        },
    ]
}
