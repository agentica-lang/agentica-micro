#![allow(clippy::expect_used, clippy::panic)]

use std::cell::RefCell;

use micro_esp32s3::{Board, Keys, Serial, run};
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
        let mut board = Board {
            out: &mut o,
            err: if split { Some(&mut e) } else { None },
            keys: None,
            now_us: || 7,
            free: || 99,
        };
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
    let mut board = Board {
        out: &mut out,
        err: None,
        keys: None,
        now_us: || 0,
        free: || 0,
    };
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

    fn spinning(&self) -> bool {
        *self.spinning.borrow()
    }

    fn stop_spin(&mut self) {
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
        let mut keys = OneKey(Some(key));
        let mut board = Board {
            out: &mut out_ref,
            err: None,
            keys: Some(&mut keys),
            now_us: || 0,
            free: || 0,
        };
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
    let mut keys = OneKey(Some(b'a'));
    let mut board = Board {
        out: &mut out_ref,
        err: None,
        keys: Some(&mut keys),
        now_us: || 0,
        free: || 0,
    };
    let mut buf = [0u8; 8];
    assert_eq!(board.read_stdin(&mut buf), one);
    assert_eq!(&buf[..1], b"a");
    assert_eq!(*out.written.borrow(), b"a".to_vec());
    assert_eq!(*out.stops.borrow(), 0);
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
