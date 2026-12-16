//! The ESP32-S3 board (the AVM badge): the host the VM sees and the run of
//! the embedded program. The firmware (`firmware.rs`) supplies the hardware.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::format;

use core::num::NonZeroUsize;

use embedded_graphics::geometry::{OriginDimensions, Size};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::primitives::Rectangle;
use micro_ports::{Clock, Console, Host, Memory, StdinRead, WriteError};
use micro_vm::{Code, Diagnostic, Exit, Span, TURN_STEPS, Vm, run_to_end};

/// The GIF decoder the firmware plays on the panel.
pub mod gif;

/// A serial line: takes all the bytes or drops them (no host listening).
pub trait Serial {
    fn write(&mut self, bytes: &[u8]);
    fn flush(&mut self);
    /// Called while the board waits for input, so a line with a screen
    /// can animate. The default line does nothing here.
    fn tick(&mut self) {}
    /// Whether a spin demo (started by a form feed on the line) runs.
    fn spinning(&self) -> bool {
        false
    }
    /// Ends the spin demo and clears the screen.
    fn stop_spin(&mut self) {}
}

/// Where key bytes come from, one at a time (the badge keyboard). `None`
/// from a read means no key is down right now, not the end of input.
pub trait Keys {
    fn next_byte(&mut self) -> Option<u8>;
}

/// The badge panel size, landscape.
pub const PANEL_W: usize = 320;
pub const PANEL_H: usize = 240;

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
            if (0..PANEL_W as i32).contains(&point.x) && (0..PANEL_H as i32).contains(&point.y) {
                self.0[(point.y as usize) * PANEL_W + point.x as usize] = pixel.1;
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
            if (0..PANEL_W as i32).contains(&x) && (0..PANEL_H as i32).contains(&y) {
                self.0[(y as usize) * PANEL_W + x as usize] = color;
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
/// free bytes of the heap.
pub struct Board<'a> {
    pub out: &'a mut dyn Serial,
    pub err: Option<&'a mut dyn Serial>,
    pub keys: Option<&'a mut dyn Keys>,
    pub now_us: fn() -> u64,
    pub free: fn() -> usize,
}

impl Clock for Board<'_> {
    fn now_ns(&self) -> u64 {
        (self.now_us)().saturating_mul(1000)
    }
}

impl Memory for Board<'_> {
    fn available(&self) -> usize {
        (self.free)()
    }
}

impl Console for Board<'_> {
    /// A line goes out at its newline: USB-Serial-JTAG sends only a full
    /// 64-byte FIFO or a flush.
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.out.write(bytes);
        if bytes.contains(&b'\n') {
            self.out.flush();
        }
        Ok(())
    }

    fn flush_stdout(&mut self) -> Result<(), WriteError> {
        self.out.flush();
        Ok(())
    }

    /// Without a line of its own, stderr shares stdout's and flushes the
    /// same way.
    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        match &mut self.err {
            Some(err) => err.write(bytes),
            None => self.write_stdout(bytes)?,
        }
        Ok(())
    }

    /// Keys are echoed on `out` as they are read, so typing shows on
    /// the console and the screen before the line is submitted. With
    /// no key source the input is at its end; with one and no key
    /// down, the VM waits (`Pending`) instead of seeing an EOF.
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        let Some(keys) = &mut self.keys else {
            return StdinRead::Eof;
        };
        let mut filled = 0;
        while filled < buf.len() {
            let Some(byte) = keys.next_byte() else {
                break;
            };
            // Any key ends the spin demo at once and is spent doing
            // so: the screen stops and clears, the key is neither
            // echoed nor passed on (it must not act as a hub command
            // such as `q` or `3`), and a bare newline is queued so a
            // reader blocked on a line — the hub at its menu prompt
            // or in its demo loop — wakes with an empty line and
            // shows the menu.
            if self.out.spinning() {
                self.out.stop_spin();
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
                self.out.write(b"\x08 \x08");
            } else {
                self.out.write(&[byte]);
            }
        }
        self.out.flush();
        match NonZeroUsize::new(filled) {
            Some(count) => StdinRead::Bytes(count),
            None => {
                // No key this time: only now spend time animating, so
                // a frame draw never sits between two key polls and
                // swallows a tap.
                self.out.tick();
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
        self.out.flush();
        if let Some(err) = &mut self.err {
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
