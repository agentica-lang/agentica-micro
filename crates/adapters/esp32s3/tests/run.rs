#![allow(clippy::expect_used, clippy::panic)]

use std::cell::RefCell;

use micro_esp32s3::{Board, GifError, Keys, Panel, PanelBox, Serial, gifs, run};
use micro_ports::{Clock, Console, StdinRead};
use micro_testkit::{Counting, FakeHost};

#[global_allocator]
static COUNTING: Counting = Counting;

macro_rules! fixture {
    ($path:literal) => {
        include_bytes!(concat!("../../../../fixtures/", $path)).as_slice()
    };
}

/// A program, its heap limit, exit code, stdout, and the diagnostic code
/// that stderr must name.
type Row = (
    &'static str,
    &'static [u8],
    Option<usize>,
    i32,
    &'static str,
    Option<&'static str>,
);

#[test]
fn the_board_runs_a_program_to_its_exit_code() {
    let rows: [Row; 4] = [
        (
            "hello",
            fixture!("qemu/hello.agcb"),
            None,
            0,
            "hello\n",
            None,
        ),
        ("exit", fixture!("qemu/exit.agcb"), None, 42, "", None),
        ("old", fixture!("cli/hello-043.agcb"), None, 2, "", None),
        (
            "heap",
            fixture!("cli/heap-growth.agcb"),
            Some(65_536),
            70,
            "before\n",
            Some("RUNTIME-HEAP-LIMIT"),
        ),
    ];
    let only = std::env::var("MICRO_CASE").ok();
    let mut ran = 0;
    for (name, bytes, limit, exit, stdout, code) in rows {
        if only.as_deref().is_some_and(|case| case != name) {
            continue;
        }
        ran += 1;
        let mut host = FakeHost::new();
        let got = Counting::with_limit(limit.unwrap_or(usize::MAX), || {
            run(bytes, &mut host, |host, until| host.wait_for(Some(until))).code
        });
        assert_eq!(got, exit, "{name}");
        if !stdout.is_empty() {
            assert_eq!(String::from_utf8_lossy(host.stdout()), stdout, "{name}");
        }
        let stderr = String::from_utf8_lossy(host.stderr());
        assert_eq!(
            code.is_some_and(|code| stderr.contains(code)),
            code.is_some(),
            "{name}: {stderr}"
        );
    }
    assert!(ran > 0, "no row named {only:?}");
}

#[derive(Default)]
struct Line(RefCell<Vec<u8>>, RefCell<usize>);

impl Serial for &Line {
    fn write(&mut self, bytes: &[u8]) {
        self.0.borrow_mut().extend_from_slice(bytes);
    }

    fn flush(&mut self) {
        *self.1.borrow_mut() += 1;
    }
}

#[test]
fn the_board_routes_output_and_reads_its_clock() {
    let (out, err) = (Line::default(), Line::default());
    let (mut o, mut e) = (&out, &err);
    for split in [false, true] {
        let mut board = Board::new(
            &mut o,
            if split { Some(&mut e) } else { None },
            None,
            None,
            || 7,
            || 99,
        );
        board.write_stdout(b"a").expect("stdout");
        board.write_stderr(b"b").expect("stderr");
        board.flush_stdout().expect("flush");
        assert_eq!(board.now_ns(), 7000);
        board.wait_until(7000);
    }
    assert_eq!(out.0.take(), b"aba");
    assert_eq!(err.0.take(), b"b");
}

#[test]
fn the_board_flushes_at_a_newline_and_before_a_wait() {
    let line = Line::default();
    let mut out = &line;
    let mut board = Board::new(&mut out, None, None, None, || 0, || 0);
    let mut flushes = Vec::new();
    for bytes in [&b"tick"[..], b"\n", b"no newline"] {
        board.write_stdout(bytes).expect("stdout");
        flushes.push(*line.1.borrow());
    }
    board.wait_until(0);
    flushes.push(*line.1.borrow());
    board.write_stderr(b"error\n").expect("stderr");
    flushes.push(*line.1.borrow());
    assert_eq!(flushes, [0, 1, 1, 2, 3]);
}

#[derive(Default)]
struct SpinLine {
    written: RefCell<Vec<u8>>,
    spinning: RefCell<bool>,
    stops: RefCell<usize>,
}

impl Serial for &SpinLine {
    fn write(&mut self, bytes: &[u8]) {
        self.written.borrow_mut().extend_from_slice(bytes);
    }

    fn flush(&mut self) {}
}

impl Panel for &SpinLine {
    fn playing(&self) -> bool {
        *self.spinning.borrow()
    }

    fn stop_playing(&mut self) {
        *self.spinning.borrow_mut() = false;
        *self.stops.borrow_mut() += 1;
    }
}

struct OneKey(Option<u8>);

impl Keys for OneKey {
    fn next_byte(&mut self) -> Option<u8> {
        self.0.take()
    }
}

#[test]
fn any_key_exits_the_spin_demo_into_the_hub_menu() {
    // Any key (even Enter, `q` or `3`) ends the demo: the board
    // stops it once, does not echo the key, spends it on a bare
    // newline (an empty line for the hub, which shows its menu),
    // and never passes the key on as a command.
    let one = StdinRead::Bytes(std::num::NonZeroUsize::new(1).expect("one"));
    for key in [b'q', b'3', b'x', b'\n', 8] {
        let out = SpinLine {
            spinning: RefCell::new(true),
            ..SpinLine::default()
        };
        let mut out_ref = &out;
        let mut panel_ref = &out;
        let mut keys = OneKey(Some(key));
        let mut board = Board::new(
            &mut out_ref,
            None,
            Some(&mut panel_ref),
            Some(&mut keys),
            || 0,
            || 0,
        );
        let mut buf = [0u8; 8];
        assert_eq!(board.read_stdin(&mut buf), one, "key {key}");
        assert_eq!(&buf[..1], b"\n", "key {key}");
        assert_eq!(*out.stops.borrow(), 1, "key {key}");
        assert!(!*out.spinning.borrow(), "key {key}");
        assert!(out.written.borrow().is_empty(), "key {key}");
    }
    // Without a demo running, a key is delivered and echoed as usual.
    let out = SpinLine::default();
    let mut out_ref = &out;
    let mut panel_ref = &out;
    let mut keys = OneKey(Some(b'a'));
    let mut board = Board::new(
        &mut out_ref,
        None,
        Some(&mut panel_ref),
        Some(&mut keys),
        || 0,
        || 0,
    );
    let mut buf = [0u8; 8];
    assert_eq!(board.read_stdin(&mut buf), one);
    assert_eq!(&buf[..1], b"a");
    assert_eq!(*out.written.borrow(), b"a".to_vec());
    assert_eq!(*out.stops.borrow(), 0);
}

#[derive(Default)]
struct ScreenLine {
    written: RefCell<Vec<u8>>,
    draw: bool,
    /// What `gif_open` answers: `None` plays.
    refuse: Option<GifError>,
    opened: RefCell<Vec<&'static [u8]>>,
    closes: RefCell<usize>,
    line: RefCell<Vec<(PanelBox, u32, u32)>>,
    rect: RefCell<Vec<(PanelBox, u32)>>,
}

impl Serial for &ScreenLine {
    fn write(&mut self, bytes: &[u8]) {
        self.written.borrow_mut().extend_from_slice(bytes);
    }

    fn flush(&mut self) {}
}

impl Panel for &ScreenLine {
    fn gif_open(&mut self, gif: &'static [u8]) -> Result<(), GifError> {
        self.opened.borrow_mut().push(gif);
        self.refuse.map_or(Ok(()), Err)
    }

    fn gif_next(&mut self) -> Option<u32> {
        Some(40)
    }

    fn gif_close(&mut self) {
        *self.closes.borrow_mut() += 1;
    }

    fn enter_draw(&mut self) -> bool {
        self.draw
    }

    fn draw_line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u32, width: u32) -> bool {
        self.line
            .borrow_mut()
            .push(((x1, y1, x2, y2), color, width));
        true
    }

    fn draw_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) -> bool {
        self.rect.borrow_mut().push(((x, y, w, h), color));
        true
    }

    fn draw_text(&mut self, _x: i32, _y: i32, _color: u32, _text: &str) -> bool {
        true
    }

    fn present_frame(&mut self) -> bool {
        true
    }
}

#[test]
fn the_screen_module_lifecycle() {
    let rows: [(&str, bool, &str); 2] = [
        (
            "draw mode on a line with a panel",
            true,
            "mode-draw-ok\nmode-bogus-error\nload-nope-error\nload-ok\nload-again-error\nline-ok\nrect-ok\ntext-ok\npresent-ok\nnext-key\nnext-after-key-error\nclose-twice-ok\nload-close-ok\n",
        ),
        (
            "draw mode on a line without a panel",
            false,
            "mode-draw-error\nmode-bogus-error\nload-nope-error\nload-ok\nload-again-error\nline-error\nrect-error\ntext-error\npresent-error\nnext-key\nnext-after-key-error\nclose-twice-ok\nload-close-ok\n",
        ),
    ];
    let only = std::env::var("MICRO_CASE").ok();
    let mut ran = 0;
    for (name, draw, stdout) in rows {
        if only.as_deref().is_some_and(|case| case != name) {
            continue;
        }
        ran += 1;
        let line = ScreenLine {
            draw,
            ..ScreenLine::default()
        };
        let mut out_ref = &line;
        let mut panel_ref = &line;
        let mut keys = OneKey(Some(b'x'));
        let mut board = Board::new(
            &mut out_ref,
            None,
            Some(&mut panel_ref),
            Some(&mut keys),
            || 0,
            || 1_000_000_000,
        );
        let outcome = Counting::with_limit(usize::MAX, || {
            micro_esp32s3::run_with_screen(
                fixture!("esp32s3/screen_probe.agcb"),
                &mut board,
                |_, _| {},
            )
        });
        assert_eq!(
            outcome.code,
            0,
            "{name}: {}",
            String::from_utf8_lossy(&line.written.borrow())
        );
        assert_eq!(
            String::from_utf8_lossy(&line.written.borrow()),
            stdout,
            "{name}"
        );
        // A key stops playback host-side, and closing the
        // reopened clip closes the player again: twice total.
        // The double close in between is a no-op.
        assert_eq!(*line.closes.borrow(), 2, "{name}");
        // Only the known name reaches the panel, with its own bytes.
        let demo = gifs::find("demo").expect("the demo gif");
        let opened = line.opened.borrow();
        assert_eq!(opened.len(), 2, "{name}");
        assert!(opened.iter().all(|gif| std::ptr::eq(*gif, demo)), "{name}");
        // Out-of-range draws are clamped, not rejected; outside
        // draw mode they fail before reaching the line at all.
        if draw {
            assert_eq!(
                *line.line.borrow(),
                vec![((-512, 1024, 3, 4), 0xFFFF, 16)],
                "{name}"
            );
            assert_eq!(
                *line.rect.borrow(),
                vec![((0, 0, 1024, 0), 0xFFFF)],
                "{name}"
            );
        } else {
            assert!(line.line.borrow().is_empty(), "{name}");
            assert!(line.rect.borrow().is_empty(), "{name}");
        }
    }
    assert!(ran > 0, "no row named {only:?}");
}

#[test]
fn load_gif_names_why_a_gif_does_not_play() {
    let rows: [(&str, Option<GifError>, &str); 3] = [
        ("plays", None, "demo: loaded\nnope: no gif named that\n"),
        (
            "no screen",
            Some(GifError::NoScreen),
            "demo: no screen to play on\nnope: no gif named that\n",
        ),
        (
            "undecodable",
            Some(GifError::Undecodable),
            "demo: cannot play that gif\nnope: no gif named that\n",
        ),
    ];
    let only = std::env::var("MICRO_CASE").ok();
    let mut ran = 0;
    for (name, refuse, stdout) in rows {
        if only.as_deref().is_some_and(|case| case != name) {
            continue;
        }
        ran += 1;
        let line = ScreenLine {
            refuse,
            ..ScreenLine::default()
        };
        let mut out_ref = &line;
        let mut panel_ref = &line;
        let mut board = Board::new(
            &mut out_ref,
            None,
            Some(&mut panel_ref),
            None,
            || 0,
            || 1_000_000_000,
        );
        let outcome = Counting::with_limit(usize::MAX, || {
            micro_esp32s3::run_with_screen(fixture!("esp32s3/gifs.agcb"), &mut board, |_, _| {})
        });
        assert_eq!(outcome.code, 0, "{name}");
        assert_eq!(
            String::from_utf8_lossy(&line.written.borrow()),
            stdout,
            "{name}"
        );
    }
    assert!(ran > 0, "no row named {only:?}");
}

struct SliceKeys<'a>(&'a [u8], usize);

impl Keys for SliceKeys<'_> {
    fn next_byte(&mut self) -> Option<u8> {
        let byte = *self.0.get(self.1)?;
        self.1 += 1;
        Some(byte)
    }
}

#[test]
fn the_hub_falls_back_to_the_text_menu_without_a_screen() {
    // The hosted stub shapes: `Screen.mode("draw")` and
    // `Screen.load_gif` fail, so the hub's `main` takes the text
    // menu; `5` quits it.
    let line = ScreenLine::default();
    let mut out_ref = &line;
    let mut panel_ref = &line;
    let mut keys = SliceKeys(b"5\n", 0);
    let mut board = Board::new(
        &mut out_ref,
        None,
        Some(&mut panel_ref),
        Some(&mut keys),
        || 0,
        || 1_000_000_000,
    );
    let outcome = Counting::with_limit(usize::MAX, || {
        micro_esp32s3::run_with_screen(fixture!("esp32s3/hub.agcb"), &mut board, |_, _| {})
    });
    assert_eq!(outcome.code, 0);
    let written = line.written.borrow();
    let stdout = String::from_utf8_lossy(&written);
    assert!(stdout.contains("== AGENTICA MICRO HUB =="), "{stdout}");
    assert!(stdout.contains("bye"), "{stdout}");
}

#[test]
fn the_canvas_clears_fills_and_clips() {
    // Regression: fill_solid hands fill_contiguous an endless repeat
    // iterator; the canvas must take only the area's pixel count or
    // clear() never returns (it hung the spin demo on the badge).
    use embedded_graphics::pixelcolor::Rgb565;
    use embedded_graphics::prelude::*;
    use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
    use micro_esp32s3::{Canvas, PANEL_H, PANEL_W};

    let mut buf = vec![Rgb565::WHITE; PANEL_W * PANEL_H];
    let mut canvas = Canvas(&mut buf);
    canvas.clear(Rgb565::BLACK).expect("clear");
    let dot =
        Circle::new(Point::new(156, 112), 8).into_styled(PrimitiveStyle::with_fill(Rgb565::WHITE));
    dot.draw(&mut canvas).expect("circle");
    let part = Rectangle::new(Point::new(-4, -4), Size::new(12, 12))
        .into_styled(PrimitiveStyle::with_fill(Rgb565::WHITE));
    part.draw(&mut canvas).expect("clipped rect");
    assert_eq!(buf[160 * PANEL_W + 160], Rgb565::BLACK);
    assert_eq!(buf[116 * PANEL_W + 160], Rgb565::WHITE);
    assert_eq!(buf[0], Rgb565::WHITE);
    assert_eq!(buf[8 * PANEL_W + 8], Rgb565::BLACK);
}
