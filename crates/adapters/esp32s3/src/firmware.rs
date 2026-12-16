//! The entry point on the chip: the heap, the console, the clock, and the
//! run of the embedded program.
mod heap;

use core::fmt::Write as _;

use esp_hal::time::Instant;
use micro_esp32s3::{Board, Canvas, Serial, run_with_screen};

esp_bootloader_esp_idf::esp_app_desc!();

const PROGRAM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/program.agcb"));

/// The animation the hub's `4` option plays, decoded on the fly.
const GIF: &[u8] = include_bytes!("../../../../assets/rick-roll-rick-ashley.gif");

#[cfg(not(feature = "qemu"))]
mod console {
    use alloc::boxed::Box;
    use alloc::vec;

    use super::{Canvas, GIF};
    use micro_esp32s3::gif::Gif;

    use embedded_graphics::Drawable as _;
    use embedded_graphics::mono_font::{
        MonoTextStyle,
        ascii::{FONT_6X10, FONT_8X13},
    };
    use embedded_graphics::pixelcolor::{Rgb565, RgbColor as _};
    use embedded_graphics::prelude::{DrawTarget as _, Point, Size};
    use embedded_graphics::primitives::{
        Circle, Line, Primitive as _, PrimitiveStyle, Rectangle, Triangle,
    };
    use embedded_graphics::text::Text;
    use embedded_hal::delay::DelayNs as _;
    use embedded_hal::spi::{ErrorType, Operation, SpiBus, SpiDevice};
    use esp_hal::Blocking;
    use esp_hal::delay::Delay;
    use esp_hal::gpio::{DriveMode, Input, InputConfig, Level, Output, OutputConfig, Pull};
    use esp_hal::peripherals::Peripherals;
    use esp_hal::spi::master::{Config as SpiConfig, Spi, SpiDma};
    use esp_hal::time::Rate;
    use esp_hal::usb::usb_serial_jtag::{Config, UsbSerialJtag};
    use mipidsi::models::ST7789;
    use mipidsi::options::{ColorInversion, Orientation, Rotation};
    use mipidsi::{Builder, interface::SpiInterface};

    /// The console: USB serial plus, when the panel init works, the badge
    /// screen (ST7789 on SPI2: SCK GPIO5, MOSI GPIO8, MISO GPIO9, CS GPIO7,
    /// D/C GPIO4, RST GPIO6, backlight GPIO3 active low), so what the
    /// program prints appears on both.
    pub struct Out {
        usb: Usb,
        screen: Option<Screen>,
    }

    /// The USB serial port of the chip (D+ GPIO20, D- GPIO19). With no
    /// host listening, a write times out and its bytes are dropped.
    pub struct Usb(UsbSerialJtag<'static, Blocking>);

    pub fn open(p: Peripherals) -> Option<(Out, Option<Usb>, Option<Keyboard>)> {
        let Peripherals {
            USB_DEVICE,
            GPIO20,
            GPIO19,
            SPI2,
            DMA_CH0,
            GPIO3,
            GPIO4,
            GPIO5,
            GPIO6,
            GPIO7,
            GPIO8,
            GPIO9,
            GPIO15,
            GPIO16,
            GPIO17,
            GPIO18,
            GPIO21,
            GPIO33,
            GPIO34,
            GPIO35,
            GPIO36,
            GPIO37,
            GPIO38,
            GPIO39,
            GPIO40,
            GPIO41,
            GPIO42,
            GPIO45,
            GPIO46,
            GPIO47,
            GPIO48,
            ..
        } = p;
        let usb = UsbSerialJtag::new(USB_DEVICE, GPIO20, GPIO19, Config::default());
        let screen = Screen::open(DisplayPins {
            spi2: SPI2,
            dma: DMA_CH0,
            bl: GPIO3,
            dc: GPIO4,
            sck: GPIO5,
            rst: GPIO6,
            cs: GPIO7,
            mosi: GPIO8,
            miso: GPIO9,
        });
        let keyboard = Some(Keyboard {
            rows: [
                row(GPIO38),
                row(GPIO39),
                row(GPIO40),
                row(GPIO41),
                row(GPIO42),
                row(GPIO45),
            ],
            cols: [
                col(GPIO37),
                col(GPIO36),
                col(GPIO35),
                col(GPIO48),
                col(GPIO34),
                col(GPIO33),
                col(GPIO47),
                col(GPIO46),
                col(GPIO21),
                col(GPIO18),
                col(GPIO17),
                col(GPIO16),
                col(GPIO15),
            ],
            candidate: None,
            since_us: 0,
            down: None,
        });
        Some((
            Out {
                usb: Usb(usb.ok()?),
                screen,
            },
            None,
            keyboard,
        ))
    }

    impl Out {
        /// Sends a pending frame-rate report to USB, if one is due.
        /// Flushing drains it too, because a program drawing from
        /// Agentica never sits in `tick` waiting for a key.
        fn drain_report(&mut self) {
            use micro_esp32s3::Serial as _;

            let report = self.screen.as_mut().and_then(|screen| screen.report.take());
            if let Some((fps, frame, blit)) = report {
                let text = alloc::format!("gfx fps={fps} frame={frame}ms blit={blit}ms\n");
                self.usb.write(text.as_bytes());
                self.usb.flush();
            }
        }
    }

    impl micro_esp32s3::Serial for Out {
        fn write(&mut self, bytes: &[u8]) {
            // Draw commands for the panel are not console text: keep
            // them off the USB line (only the reports go there).
            let drawing = self.screen.as_ref().is_some_and(|screen| screen.draw);
            if !drawing {
                self.usb.write(bytes);
            }
            if let Some(screen) = &mut self.screen {
                screen.write(bytes);
            }
        }

        fn flush(&mut self) {
            self.usb.flush();
            if let Some(screen) = &mut self.screen {
                screen.flush();
            }
            self.drain_report();
        }

        fn tick(&mut self) {
            if let Some(screen) = &mut self.screen {
                screen.tick();
            }
            self.drain_report();
        }

        fn spinning(&self) -> bool {
            self.screen
                .as_ref()
                .is_some_and(|screen| screen.spinning || screen.gif.is_some())
        }

        fn stop_spin(&mut self) {
            if let Some(screen) = &mut self.screen {
                screen.stop();
            }
        }

        fn gif_open(&mut self) -> bool {
            self.screen.as_mut().is_some_and(|screen| screen.open_gif())
        }

        fn gif_next(&mut self) -> Option<u32> {
            self.screen
                .as_mut()
                .and_then(|screen| screen.next_gif_frame())
        }

        fn gif_close(&mut self) {
            if let Some(screen) = &mut self.screen {
                screen.close_gif();
            }
        }

        fn enter_draw(&mut self) {
            if let Some(screen) = &mut self.screen {
                screen.set_draw_mode(true);
            }
        }

        fn exit_draw(&mut self) {
            if let Some(screen) = &mut self.screen {
                screen.set_draw_mode(false);
            }
        }

        fn draw_line(
            &mut self,
            x1: i32,
            y1: i32,
            x2: i32,
            y2: i32,
            color: u32,
            width: u32,
        ) -> bool {
            self.screen
                .as_mut()
                .is_some_and(|screen| screen.draw_line(x1, y1, x2, y2, color, width))
        }

        fn draw_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) -> bool {
            self.screen
                .as_mut()
                .is_some_and(|screen| screen.draw_rect(x, y, w, h, color))
        }

        fn draw_text(&mut self, x: i32, y: i32, color: u32, text: &str) -> bool {
            self.screen
                .as_mut()
                .is_some_and(|screen| screen.draw_text(x, y, color, text))
        }

        fn present_frame(&mut self) -> bool {
            self.screen
                .as_mut()
                .is_some_and(|screen| screen.present_frame())
        }
    }

    impl micro_esp32s3::Serial for Usb {
        fn write(&mut self, mut bytes: &[u8]) {
            while let Some(rest) = self.0.write(bytes).ok().and_then(|n| bytes.get(n..)) {
                if rest.is_empty() {
                    break;
                }
                bytes = rest;
            }
        }

        fn flush(&mut self) {
            let _ = self.0.flush();
        }
    }

    /// Stdout drawn on the panel character by character (so typed keys
    /// show at once), top to bottom, cleared when full. A backspace
    /// byte erases the cell before the cursor.
    struct Screen {
        dev: Dev,
        dc: Output<'static>,
        staging: &'static mut [u8],
        bl: Output<'static>,
        canvas: Option<&'static mut [Rgb565]>,
        x: i32,
        y: i32,
        spinning: bool,
        angle: u32,
        last_frame_us: u64,
        fps_frames: u64,
        fps_window_us: u64,
        fps: u32,
        t_clear_us: u64,
        t_draw_us: u64,
        t_shapes_us: u64,
        t_text_us: u64,
        t_blit_us: u64,
        report: Option<(u32, u64, u64)>,
        /// Agentica-draw mode (entered with byte 13): stdout lines
        /// are panel commands executed on the canvas, not text.
        draw: bool,
        line: [u8; 96],
        line_len: usize,
        last_flush_us: u64,
        /// Inclusive bbox of everything drawn since the last
        /// present, for dirty-rectangle streaming.
        dirty: Option<(i32, i32, i32, i32)>,
        /// The rectangle the last present streamed. The canvas is
        /// cleared whole each frame, so the panel still shows the
        /// previous frame outside the new box: each present must
        /// cover the union of both, or stale pixels linger until
        /// the shape's box sweeps over them again.
        presented: Option<(i32, i32, i32, i32)>,
        /// The embedded GIF player, while a `Screen` clip is
        /// open; any key stops it, like the spin demo.
        gif: Option<Gif<'static>>,
    }

    /// The display pins, taken from `Peripherals` in `open`.
    struct DisplayPins {
        spi2: esp_hal::peripherals::SPI2<'static>,
        dma: esp_hal::peripherals::DMA_CH0<'static>,
        bl: esp_hal::peripherals::GPIO3<'static>,
        dc: esp_hal::peripherals::GPIO4<'static>,
        sck: esp_hal::peripherals::GPIO5<'static>,
        rst: esp_hal::peripherals::GPIO6<'static>,
        cs: esp_hal::peripherals::GPIO7<'static>,
        mosi: esp_hal::peripherals::GPIO8<'static>,
        miso: esp_hal::peripherals::GPIO9<'static>,
    }

    impl Screen {
        fn open(pins: DisplayPins) -> Option<Screen> {
            let DisplayPins {
                spi2,
                dma,
                bl: gpio3,
                dc: gpio4,
                sck: gpio5,
                rst: gpio6,
                cs: gpio7,
                mosi: gpio8,
                miso: gpio9,
            } = pins;
            let spi = Spi::new(
                spi2,
                SpiConfig::default().with_frequency(Rate::from_mhz(80)),
            )
            .ok()?
            .with_sck(gpio5)
            .with_mosi(gpio8)
            .with_miso(gpio9)
            // GDMA feeds the SPI from copy buffers: mipidsi flushes of
            // its 4 KiB buffer (and small command writes) become DMA
            // transfers instead of CPU-pushed bytes.
            .with_dma(dma)
            .with_buffers(
                esp_hal::dma_rx_buffer!(4096).ok()?,
                esp_hal::dma_tx_buffer!(16384).ok()?,
            );
            let dev = Dev {
                spi,
                cs: Output::new(gpio7, Level::High, OutputConfig::default()),
            };
            // mipidsi keeps this buffer while it owns the interface;
            // releasing the interface below abandons it (4 KiB,
            // once, at boot).
            let buffer = Box::leak(Box::new([0u8; 4096]));
            let di = SpiInterface::new(
                dev,
                Output::new(gpio4, Level::Low, OutputConfig::default()),
                buffer,
            );
            let mut delay = Delay::new();
            let mut display = Builder::new(ST7789, di)
                .reset_pin(Output::new(gpio6, Level::High, OutputConfig::default()))
                .display_size(240, 320)
                .orientation(Orientation::new().rotate(Rotation::Deg270))
                .invert_colors(ColorInversion::Inverted)
                .init(&mut delay)
                .ok()?;
            display.clear(Rgb565::BLACK).ok()?;
            let bl = Output::new(gpio3, Level::Low, OutputConfig::default());
            // Hand the SPI device and DC pin back: from here the
            // panel is driven directly (see `present_rect`), which
            // is far cheaper per frame than mipidsi's per-pixel path.
            let (iface, _model, _rst) = display.release();
            let (dev, dc) = iface.release();
            Some(Screen {
                dev,
                dc,
                staging: Box::leak(Box::new([0u8; 8192])),
                bl,
                canvas: None,
                x: 8,
                y: 8,
                spinning: false,
                angle: 0,
                last_frame_us: 0,
                fps_frames: 0,
                fps_window_us: 0,
                fps: 0,
                t_clear_us: 0,
                t_draw_us: 0,
                t_shapes_us: 0,
                t_text_us: 0,
                t_blit_us: 0,
                report: None,
                draw: false,
                line: [0; 96],
                line_len: 0,
                last_flush_us: 0,
                dirty: None,
                presented: None,
                gif: None,
            })
        }

        fn ensure_canvas(&mut self) {
            if self.canvas.is_none() {
                self.canvas = Some(Box::leak(vec![Rgb565::BLACK; 320 * 240].into_boxed_slice()));
            }
        }

        fn fill_canvas(&mut self, color: Rgb565) {
            self.ensure_canvas();
            if let Some(slice) = &mut self.canvas {
                slice.fill(color);
            }
        }

        /// One DCS command with its arguments (DC low for the
        /// command byte, high for the arguments).
        fn command(&mut self, cmd: u8, args: &[u8]) {
            self.dc.set_low();
            let _ = self.dev.write(&[cmd]);
            self.dc.set_high();
            let _ = self.dev.write(args);
        }

        /// Streams a canvas rectangle to the panel: sets the
        /// ST7789 address window (CASET/RASET/RAMWR with the panel
        /// landscape coordinates mipidsi passed for Deg270), then
        /// converts pixels to big-endian bytes in staging chunks
        /// and writes them (DC high) through the DMA SPI.
        fn present_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
            let x0 = x.max(0);
            let y0 = y.max(0);
            let x1 = (x.saturating_add(w).saturating_sub(1)).min(319);
            let y1 = (y.saturating_add(h).saturating_sub(1)).min(239);
            if x1 < x0 || y1 < y0 {
                return;
            }
            let (Ok(x0u), Ok(y0u), Ok(x1u), Ok(y1u)) = (
                u16::try_from(x0),
                u16::try_from(y0),
                u16::try_from(x1),
                u16::try_from(y1),
            ) else {
                return;
            };
            self.command(
                0x2A,
                &[(x0u >> 8) as u8, x0u as u8, (x1u >> 8) as u8, x1u as u8],
            );
            self.command(
                0x2B,
                &[(y0u >> 8) as u8, y0u as u8, (y1u >> 8) as u8, y1u as u8],
            );
            self.command(0x2C, &[]);
            self.dc.set_high();
            let Some(canvas) = &self.canvas else {
                return;
            };
            let width = (x1u - x0u + 1) as usize;
            // Rgb565 wraps its u16 storage directly; go through the
            // raw words (per-pixel trait conversion measured ~39 ms).
            let raw: &[u16] = unsafe { &*(*canvas as *const [Rgb565] as *const [u16]) };
            let staging = &mut self.staging[..];
            for row in y0u..=y1u {
                let start = row as usize * 320 + x0u as usize;
                let mut line = raw.get(start..start + width).unwrap_or_default();
                while !line.is_empty() {
                    let n = (staging.len() / 2).min(line.len());
                    if n == 0 {
                        break;
                    }
                    for (dst, src) in staging
                        .as_chunks_mut::<2>()
                        .0
                        .iter_mut()
                        .zip(line[..n].iter())
                    {
                        let bytes = src.to_be_bytes();
                        dst[0] = bytes[0];
                        dst[1] = bytes[1];
                    }
                    let _ = self.dev.write(&staging[..n * 2]);
                    line = &line[n..];
                }
            }
        }

        fn put(&mut self, text: &str) {
            let style = MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE);
            self.ensure_canvas();
            if let Some(slice) = &mut self.canvas {
                let mut canvas = Canvas(slice);
                let _ = Text::new(text, Point::new(self.x, self.y), style).draw(&mut canvas);
            }
            // Glyph box for FONT_6X10 (baseline 7): rows y-7..y+2,
            // streamed with a row of margin on each side.
            self.present_rect(self.x, self.y.saturating_sub(8), 6, 13);
            self.bl.set_low();
        }

        fn newline(&mut self) {
            self.x = 8;
            self.y = self.y.saturating_add(14);
            if self.y > 232 {
                self.fill_canvas(Rgb565::BLACK);
                self.present_rect(0, 0, 320, 240);
                self.y = 8;
            }
        }

        /// Ends the spin demo: blank panel, text cursor at the top.
        fn stop(&mut self) {
            self.spinning = false;
            self.gif = None;
            self.fill_canvas(Rgb565::BLACK);
            self.present_rect(0, 0, 320, 240);
            self.x = 8;
            self.y = 8;
            self.bl.set_low();
        }

        /// Switches draw mode (the `Screen.mode` module call;
        /// bytes 13/27 on the line do the same): on, stdout
        /// lines are panel commands on a black canvas; off, the
        /// panel clears and stdout is text again.
        fn set_draw_mode(&mut self, on: bool) {
            if on {
                if self.draw {
                    return;
                }
                self.draw = true;
                self.line_len = 0;
                self.fps_frames = 0;
                self.fps_window_us = 0;
                self.fps = 0;
                self.last_flush_us = 0;
                self.ensure_canvas();
                if let Some(slice) = &mut self.canvas {
                    slice.fill(Rgb565::BLACK);
                }
                self.present_rect(0, 0, 320, 240);
                self.dirty = None;
                self.presented = None;
                self.bl.set_low();
            } else {
                if !self.draw {
                    return;
                }
                self.draw = false;
                self.gif = None;
                self.dirty = None;
                self.presented = None;
                self.fill_canvas(Rgb565::BLACK);
                self.present_rect(0, 0, 320, 240);
                self.x = 8;
                self.y = 8;
                self.bl.set_low();
            }
        }

        /// Opens the embedded GIF for the `Screen` module and
        /// shows its first frame.
        fn open_gif(&mut self) -> bool {
            self.ensure_canvas();
            let Some(mut gif) = Gif::new(GIF) else {
                return false;
            };
            if gif.next_frame().is_none() {
                return false;
            }
            let was = self.gif.replace(gif);
            drop(was);
            self.draw_gif();
            self.present();
            true
        }

        /// Shows the next GIF frame and returns its delay in
        /// milliseconds (20 ms floor so a zero-delay file cannot
        /// spin the panel as fast as it can blit).
        fn next_gif_frame(&mut self) -> Option<u32> {
            let delay = self.gif.as_mut().and_then(Gif::next_frame)?;
            self.draw_gif();
            self.present();
            Some((u32::from(delay) * 10).max(20))
        }

        /// Stops the GIF player and blanks the panel.
        fn close_gif(&mut self) {
            self.stop();
        }

        /// Draws the decoded GIF frame onto the canvas, scaled to
        /// fit the panel with its aspect kept, and marks its box
        /// dirty for `present`.
        fn draw_gif(&mut self) {
            self.ensure_canvas();
            let Some(gif) = &self.gif else {
                return;
            };
            let (iw, ih) = (gif.size().0 as i32, gif.size().1 as i32);
            if iw <= 0 || ih <= 0 {
                return;
            }
            let (mut dw, mut dh) = (320, ih * 320 / iw);
            if dh > 240 {
                dh = 240;
                dw = iw * 240 / ih;
            }
            let (ox, oy) = ((320 - dw) / 2, (240 - dh) / 2);
            if let Some(slice) = &mut self.canvas {
                slice.fill(Rgb565::BLACK);
                // Fixed-point source steps: two divisions per
                // pixel measured most of the draw time.
                let ystep = (ih << 16) / dh.max(1);
                let xstep = (iw << 16) / dw.max(1);
                let mut yacc = 0i32;
                for dy in 0..dh {
                    let sy = (yacc >> 16) as usize;
                    yacc += ystep;
                    let row = (oy + dy) as usize * 320;
                    let mut xacc = 0i32;
                    for dx in 0..dw {
                        let sx = (xacc >> 16) as usize;
                        xacc += xstep;
                        let packed = gif.pixels()[sy * iw as usize + sx];
                        if let Some(slot) = slice.get_mut(row + (ox + dx) as usize) {
                            *slot = color(i32::from(packed));
                        }
                    }
                }
            }
            self.dirty = Some((ox, oy, ox + dw - 1, oy + dh - 1));
        }

        /// Advances the spin demo when its frame is due (called while
        /// the board waits for a key). A form feed on stdout starts
        /// it; any key ends it (see `Board::read_stdin`).
        fn tick(&mut self) {
            if !self.spinning {
                return;
            }
            let now = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            if now.saturating_sub(self.last_frame_us) < 33_000 {
                return;
            }
            self.last_frame_us = now;
            self.frame();
            self.angle = self.angle.wrapping_add(5);
            self.fps_frames += 1;
            if self.fps_window_us == 0 {
                self.fps_window_us = now;
            } else if now.saturating_sub(self.fps_window_us) >= 2_000_000 {
                let elapsed = now.saturating_sub(self.fps_window_us);
                self.fps = (self.fps_frames * 1_000_000 / elapsed) as u32;
                self.fps_frames = 0;
                self.fps_window_us = now;
                self.report = Some((
                    self.fps,
                    (self.t_clear_us + self.t_draw_us + self.t_blit_us) / 1000,
                    self.t_blit_us / 1000,
                ));
            }
        }

        fn frame(&mut self) {
            let t0 = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            if self.canvas.is_none() {
                self.canvas = Some(Box::leak(vec![Rgb565::BLACK; 320 * 240].into_boxed_slice()));
            }
            let Some(slice) = &mut self.canvas else {
                return;
            };
            // A straight fill beats the per-pixel `clear` through
            // `fill_contiguous` by a lot on this chip.
            slice.fill(Rgb565::BLACK);
            let mut canvas = Canvas(slice);
            let t_clear = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            let corner = |deg: u32, radius: f32| {
                let rad = (deg % 360) as f32 * (core::f32::consts::PI / 180.0);
                Point::new(
                    160 + (libm::cosf(rad) * radius) as i32,
                    116 + (libm::sinf(rad) * radius) as i32,
                )
            };
            let square: [Point; 4] = core::array::from_fn(|i| {
                corner(self.angle.wrapping_add(45 + (i as u32) * 90), 78.0)
            });
            for i in 0..4 {
                let line = Line::new(square[i], square[(i + 1) % 4])
                    .into_styled(PrimitiveStyle::with_stroke(Rgb565::CYAN, 1));
                let _ = line.draw(&mut canvas);
            }
            let tri: [Point; 3] = core::array::from_fn(|i| {
                corner(
                    self.angle
                        .wrapping_mul(2)
                        .wrapping_add((i as u32) * 120)
                        .wrapping_neg(),
                    40.0,
                )
            });
            let tri = Triangle::new(tri[0], tri[1], tri[2])
                .into_styled(PrimitiveStyle::with_stroke(Rgb565::MAGENTA, 1));
            let _ = tri.draw(&mut canvas);
            let dot = Circle::new(Point::new(156, 112), 8)
                .into_styled(PrimitiveStyle::with_fill(Rgb565::WHITE));
            let _ = dot.draw(&mut canvas);
            let t_shapes = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            let style = MonoTextStyle::new(&FONT_6X10, Rgb565::YELLOW);
            let _ = Text::new("any key exits", Point::new(8, 222), style).draw(&mut canvas);
            let bg = Rectangle::new(Point::new(4, 12), Size::new(64, 20))
                .into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK));
            let _ = bg.draw(&mut canvas);
            let mut fps_text = *b"FPS 000";
            let mut value = self.fps;
            for slot in fps_text.iter_mut().skip(4).rev() {
                *slot = b'0' + (value % 10) as u8;
                value /= 10;
            }
            if self.fps < 100 {
                fps_text[4] = b' ';
            }
            if self.fps < 10 {
                fps_text[5] = b' ';
            }
            if let Ok(text) = core::str::from_utf8(&fps_text) {
                let big = MonoTextStyle::new(&FONT_8X13, Rgb565::YELLOW);
                let _ = Text::new(text, Point::new(8, 18), big).draw(&mut canvas);
            }
            let mut timing = *b"C000 D000 B000";
            let (mut c, mut d, mut b) = (
                self.t_clear_us / 1000,
                self.t_draw_us / 1000,
                self.t_blit_us / 1000,
            );
            for slot in timing.iter_mut().rev().take(3) {
                *slot = b'0' + (b % 10) as u8;
                b /= 10;
            }
            for slot in timing.iter_mut().take(10).skip(6).rev() {
                *slot = b'0' + (d % 10) as u8;
                d /= 10;
            }
            for slot in timing.iter_mut().take(4).skip(1).rev() {
                *slot = b'0' + (c % 10) as u8;
                c /= 10;
            }
            if let Ok(text) = core::str::from_utf8(&timing) {
                let _ = Text::new(text, Point::new(8, 200), style).draw(&mut canvas);
            }
            let t1 = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            self.t_clear_us = t_clear.saturating_sub(t0);
            self.t_draw_us = t1.saturating_sub(t_clear);
            self.t_shapes_us = t_shapes.saturating_sub(t_clear);
            self.t_text_us = t1.saturating_sub(t_shapes);
            // One blit for the whole panel (see `present_rect`).
            if self.canvas.is_none() {
                return;
            }
            self.present_rect(0, 0, 320, 240);
            self.t_blit_us = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros()
                .saturating_sub(t1);
            self.bl.set_low();
        }

        /// Folds an inclusive drawn extent into the dirty box.
        fn mark_dirty(&mut self, extent: (i32, i32, i32, i32)) {
            let d = self.dirty.get_or_insert(extent);
            *d = (
                d.0.min(extent.0),
                d.1.min(extent.1),
                d.2.max(extent.2),
                d.3.max(extent.3),
            );
        }

        /// Draws a line on the canvas (`Screen.line`, and the
        /// `L` text command): coordinates clamp to a generous box
        /// around the panel so extents cannot overflow.
        fn draw_line(
            &mut self,
            x1: i32,
            y1: i32,
            x2: i32,
            y2: i32,
            packed: u32,
            width: u32,
        ) -> bool {
            let (x1, y1, x2, y2) = (
                x1.clamp(-512, 1024),
                y1.clamp(-512, 1024),
                x2.clamp(-512, 1024),
                y2.clamp(-512, 1024),
            );
            let width = width.clamp(1, 16);
            self.ensure_canvas();
            let Some(slice) = &mut self.canvas else {
                return false;
            };
            let mut canvas = Canvas(slice);
            let line = Line::new(Point::new(x1, y1), Point::new(x2, y2))
                .into_styled(PrimitiveStyle::with_stroke(color(packed as i32), width));
            let _ = line.draw(&mut canvas);
            let w = width as i32;
            self.mark_dirty((
                x1.min(x2).saturating_sub(w),
                y1.min(y2).saturating_sub(w),
                x1.max(x2).saturating_add(w),
                y1.max(y2).saturating_add(w),
            ));
            true
        }

        /// Draws a filled rectangle (`Screen.rect`, and `R`).
        fn draw_rect(&mut self, x: i32, y: i32, w: i32, h: i32, packed: u32) -> bool {
            let (x, y) = (x.clamp(-512, 1024), y.clamp(-512, 1024));
            let (w, h) = (w.clamp(0, 1024), h.clamp(0, 1024));
            self.ensure_canvas();
            let Some(slice) = &mut self.canvas else {
                return false;
            };
            let mut canvas = Canvas(slice);
            let rect = Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32))
                .into_styled(PrimitiveStyle::with_fill(color(packed as i32)));
            let _ = rect.draw(&mut canvas);
            self.mark_dirty((
                x,
                y,
                x.saturating_add(w).saturating_sub(1),
                y.saturating_add(h).saturating_sub(1),
            ));
            true
        }

        /// Draws text (`Screen.text`, and `T`) at the panel
        /// origin; the dirty box reaches above the baseline
        /// origin like the text command always did.
        fn draw_text(&mut self, x: i32, y: i32, packed: u32, text: &str) -> bool {
            let (x, y) = (x.clamp(-512, 1024), y.clamp(-512, 1024));
            self.ensure_canvas();
            let Some(slice) = &mut self.canvas else {
                return false;
            };
            let mut canvas = Canvas(slice);
            let style = MonoTextStyle::new(&FONT_6X10, color(packed as i32));
            let _ = Text::new(text, Point::new(x, y), style).draw(&mut canvas);
            self.mark_dirty((
                x,
                y.saturating_sub(8),
                x.saturating_add(6 * text.len() as i32).saturating_sub(1),
                y.saturating_add(3),
            ));
            true
        }

        /// Executes one Agentica draw command line on the canvas:
        /// `L x1 y1 x2 y2 color [width]`, `R x y w h color`,
        /// `G x1 y1 x2 y2 x3 y3 color width` (triangle),
        /// `C x y d color` (filled circle), `T x y color text`,
        /// and `F` (present the frame). Colors are packed RGB565,
        /// as the canvas stores them.
        fn exec(&mut self, line: &[u8]) {
            let Some((&cmd, rest)) = line.split_first() else {
                return;
            };
            if cmd == b'F' {
                self.present();
                return;
            }
            let vals = |bytes: &[u8]| -> ([i32; 8], usize) {
                let mut out = [0i32; 8];
                let mut count = 0;
                let mut at = 0;
                while count < out.len() {
                    let (value, used) = next_int(&bytes[at..]);
                    if used == 0 {
                        break;
                    }
                    out[count] = value;
                    count += 1;
                    at += used;
                }
                (out, count)
            };
            // Inclusive extent of what this command drew, folded
            // into the dirty box after the canvas borrow ends.
            let mut extent: Option<(i32, i32, i32, i32)> = None;
            match cmd {
                b'L' => {
                    let (v, n) = vals(rest);
                    if n >= 5 {
                        let width = if n >= 6 { v[5] } else { 1 };
                        self.draw_line(
                            v[0],
                            v[1],
                            v[2],
                            v[3],
                            v[4].clamp(0, 0xFFFF) as u32,
                            width.clamp(1, 16) as u32,
                        );
                    }
                }
                b'G' => {
                    let (v, n) = vals(rest);
                    if n >= 8 {
                        let cl = |value: i32| value.clamp(-512, 1024);
                        let (x0, y0, x1, y1, x2, y2) =
                            (cl(v[0]), cl(v[1]), cl(v[2]), cl(v[3]), cl(v[4]), cl(v[5]));
                        let w = v[7].clamp(1, 16);
                        self.ensure_canvas();
                        if let Some(slice) = &mut self.canvas {
                            let mut canvas = Canvas(slice);
                            let tri = Triangle::new(
                                Point::new(x0, y0),
                                Point::new(x1, y1),
                                Point::new(x2, y2),
                            )
                            .into_styled(PrimitiveStyle::with_stroke(color(v[6]), w as u32));
                            let _ = tri.draw(&mut canvas);
                        }
                        extent = Some((
                            x0.min(x1).min(x2).saturating_sub(w),
                            y0.min(y1).min(y2).saturating_sub(w),
                            x0.max(x1).max(x2).saturating_add(w),
                            y0.max(y1).max(y2).saturating_add(w),
                        ));
                    }
                }
                b'C' => {
                    let (v, n) = vals(rest);
                    if n >= 4 {
                        let (x, y) = (v[0].clamp(-512, 1024), v[1].clamp(-512, 1024));
                        let d = v[2].clamp(0, 512);
                        self.ensure_canvas();
                        if let Some(slice) = &mut self.canvas {
                            let mut canvas = Canvas(slice);
                            let dot = Circle::new(Point::new(x, y), d as u32)
                                .into_styled(PrimitiveStyle::with_fill(color(v[3])));
                            let _ = dot.draw(&mut canvas);
                        }
                        extent = Some((
                            x,
                            y,
                            x.saturating_add(d).saturating_sub(1),
                            y.saturating_add(d).saturating_sub(1),
                        ));
                    }
                }
                b'R' => {
                    let (v, n) = vals(rest);
                    if n >= 5 {
                        self.draw_rect(v[0], v[1], v[2], v[3], v[4].clamp(0, 0xFFFF) as u32);
                    }
                }
                b'T' => {
                    let (v, n) = vals(rest);
                    if n >= 3 {
                        // The text is what follows the third number.
                        let mut at = 0;
                        for _ in 0..3 {
                            at += next_int(&rest[at..]).1;
                        }
                        while at < rest.len() && rest.get(at) == Some(&b' ') {
                            at += 1;
                        }
                        if let Ok(text) = core::str::from_utf8(rest.get(at..).unwrap_or_default()) {
                            self.draw_text(v[0], v[1], v[2].clamp(0, 0xFFFF) as u32, text);
                        }
                    }
                }
                _ => {}
            }
            if let Some(extent) = extent {
                self.mark_dirty(extent);
            }
        }

        /// Presents the dirty rectangle (the `F` command; the FPS
        /// overlay joins the box), clears the canvas for the next
        /// frame, and keeps the frame-rate counts whose 2 s window
        /// fills the USB `gfx` report.
        fn present(&mut self) {
            // FPS counter, top-left, drawn here because only the
            // firmware counts the presents; leading zeros blanked.
            if let Some(slice) = &mut self.canvas {
                let mut canvas = Canvas(slice);
                let bg = Rectangle::new(Point::new(4, 12), Size::new(64, 20))
                    .into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK));
                let _ = bg.draw(&mut canvas);
                let mut fps_text = *b"FPS 000";
                let mut value = self.fps;
                for slot in fps_text.iter_mut().skip(4).rev() {
                    *slot = b'0' + (value % 10) as u8;
                    value /= 10;
                }
                if self.fps < 100 {
                    fps_text[4] = b' ';
                }
                if self.fps < 10 {
                    fps_text[5] = b' ';
                }
                if let Ok(text) = core::str::from_utf8(&fps_text) {
                    let big = MonoTextStyle::new(&FONT_8X13, Rgb565::YELLOW);
                    let _ = Text::new(text, Point::new(8, 18), big).draw(&mut canvas);
                }
            }
            if self.canvas.is_none() {
                return;
            }
            // FONT_8X13 glyphs at y=18 start at row 8 (baseline 10):
            // the box must reach above the overlay's background rect.
            let d = self.dirty.get_or_insert((4, 6, 67, 31));
            *d = (d.0.min(4), d.1.min(6), d.2.max(67), d.3.max(31));
            if let Some((px0, py0, px1, py1)) = self.presented {
                let d = self.dirty.get_or_insert((px0, py0, px1, py1));
                *d = (d.0.min(px0), d.1.min(py0), d.2.max(px1), d.3.max(py1));
            }
            let (x, y, w, h) = self.dirty.map_or((0, 0, 320, 240), |(x0, y0, x1, y1)| {
                (x0, y0, x1 - x0 + 1, y1 - y0 + 1)
            });
            let before = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            self.present_rect(x, y, w, h);
            self.presented = self.dirty;
            self.dirty = None;
            let now = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            let blit = now.saturating_sub(before);
            let period = if self.last_flush_us > 0 {
                now.saturating_sub(self.last_flush_us)
            } else {
                blit
            };
            self.last_flush_us = now;
            self.fps_frames += 1;
            if self.fps_window_us == 0 {
                self.fps_window_us = now;
            } else if now.saturating_sub(self.fps_window_us) >= 2_000_000 {
                let elapsed = now.saturating_sub(self.fps_window_us);
                self.fps = (self.fps_frames * 1_000_000 / elapsed) as u32;
                self.fps_frames = 0;
                self.fps_window_us = now;
                self.report = Some((self.fps, period / 1000, blit / 1000));
            }
            if let Some(slice) = &mut self.canvas {
                slice.fill(Rgb565::BLACK);
            }
            self.bl.set_low();
        }
    }

    /// An RGB565 color from its packed integer value.
    fn color(value: i32) -> Rgb565 {
        let packed = value.clamp(0, 0xFFFF) as u32;
        Rgb565::new(
            ((packed >> 11) & 0x1F) as u8,
            ((packed >> 5) & 0x3F) as u8,
            (packed & 0x1F) as u8,
        )
    }

    /// The next space-separated integer in `bytes`, and the count of
    /// bytes it occupied (leading spaces included). `(0, 0)` at the
    /// end or on a non-number.
    fn next_int(bytes: &[u8]) -> (i32, usize) {
        let mut at = 0;
        while bytes.get(at) == Some(&b' ') {
            at += 1;
        }
        let negative = bytes.get(at) == Some(&b'-');
        if negative {
            at += 1;
        }
        let mut value: i32 = 0;
        let mut digits = 0;
        while let Some(&digit) = bytes.get(at) {
            if !digit.is_ascii_digit() {
                break;
            }
            value = value
                .saturating_mul(10)
                .saturating_add(i32::from(digit - b'0'));
            at += 1;
            digits += 1;
        }
        if digits == 0 {
            return (0, 0);
        }
        (if negative { -value } else { value }, at)
    }

    impl micro_esp32s3::Serial for Screen {
        fn write(&mut self, bytes: &[u8]) {
            for byte in bytes {
                match byte {
                    // CR enters Agentica-draw mode: stdout lines are
                    // panel commands (see `exec`), ESC leaves it.
                    13 if !self.draw => self.set_draw_mode(true),
                    _ if self.draw => match byte {
                        27 => self.set_draw_mode(false),
                        b'\n' => {
                            let mut buf = [0u8; 96];
                            let len = self.line_len.min(buf.len());
                            if let Some(dst) = buf.get_mut(..len) {
                                dst.copy_from_slice(&self.line[..len]);
                            }
                            self.line_len = 0;
                            self.exec(&buf[..len]);
                        }
                        _ => {
                            if self.line_len < self.line.len() {
                                if let Some(slot) = self.line.get_mut(self.line_len) {
                                    *slot = *byte;
                                }
                                self.line_len += 1;
                            }
                        }
                    },
                    // Form feed starts the spin demo.
                    12 => {
                        self.spinning = true;
                        self.angle = 0;
                        self.last_frame_us = 0;
                        self.fps_frames = 0;
                        self.fps_window_us = 0;
                        self.fps = 0;
                        self.fill_canvas(Rgb565::BLACK);
                        self.present_rect(0, 0, 320, 240);
                        self.x = 8;
                        self.y = 8;
                        self.bl.set_low();
                    }
                    _ if self.spinning => {}
                    b'\n' => self.newline(),
                    b'\r' | 0 => {}
                    // A space glyph draws no pixels, so erasing paints
                    // the cell black instead of drawing one. The box is
                    // taller than the glyph and starts above the text
                    // origin, so it covers the glyph wherever the font
                    // baseline puts it.
                    8 => {
                        if self.x > 8 {
                            self.x -= 6;
                            let top = Point::new(self.x, self.y.saturating_sub(8));
                            self.ensure_canvas();
                            if let Some(slice) = &mut self.canvas {
                                let mut canvas = Canvas(slice);
                                let cell = Rectangle::new(top, Size::new(6, 13))
                                    .into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK));
                                let _ = cell.draw(&mut canvas);
                            }
                            self.present_rect(top.x, top.y, 6, 13);
                        }
                    }
                    32..=126 => {
                        if self.x > 306 {
                            self.newline();
                        }
                        let one = [*byte];
                        if let Ok(text) = core::str::from_utf8(&one) {
                            self.put(text);
                        }
                        self.x += 6;
                    }
                    _ => {}
                }
            }
        }

        fn flush(&mut self) {}

        fn gif_open(&mut self) -> bool {
            self.open_gif()
        }

        fn gif_next(&mut self) -> Option<u32> {
            self.next_gif_frame()
        }

        fn gif_close(&mut self) {
            self.close_gif();
        }

        fn enter_draw(&mut self) {
            self.set_draw_mode(true);
        }

        fn exit_draw(&mut self) {
            self.set_draw_mode(false);
        }

        fn draw_line(
            &mut self,
            x1: i32,
            y1: i32,
            x2: i32,
            y2: i32,
            color: u32,
            width: u32,
        ) -> bool {
            self.draw_line(x1, y1, x2, y2, color, width)
        }

        fn draw_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) -> bool {
            self.draw_rect(x, y, w, h, color)
        }

        fn draw_text(&mut self, x: i32, y: i32, color: u32, text: &str) -> bool {
            self.draw_text(x, y, color, text)
        }

        fn present_frame(&mut self) -> bool {
            self.ensure_canvas();
            self.present();
            true
        }
    }

    /// A keyboard row: open-drain output, released high, with pull-up
    /// (ROW5/GPIO45 boots pulled down, so the pull-up is not optional).
    fn row(pin: impl esp_hal::gpio::OutputPin + 'static) -> Output<'static> {
        Output::new(
            pin,
            Level::High,
            OutputConfig::default()
                .with_drive_mode(DriveMode::OpenDrain)
                .with_pull(Pull::Up),
        )
    }

    /// A keyboard column: input held high by its pull-up.
    fn col(pin: impl esp_hal::gpio::InputPin + 'static) -> Input<'static> {
        Input::new(pin, InputConfig::default().with_pull(Pull::Up))
    }

    /// Unshifted and shifted byte per (row, column); 0 means the key
    /// produces no byte (modifiers, arrows, the shape keys). Row 0,
    /// column 1 is Esc in the layout but emits backspace here: on the
    /// bench unit the Bksp column (GPIO16, also `-`, `[`, `'`) never
    /// reads low, so Esc is the erase key that works.
    ///
    const UNSHIFTED: [[u8; 13]; 6] = [
        [0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 8],
        *b"`1234567890-=",
        *b"\tqwertyuiop[]",
        [
            0, b'a', b's', b'd', b'f', b'g', b'h', b'j', b'k', b'l', b';', b'\'', b'\n',
        ],
        [
            0, b'z', b'x', b'c', b'v', b'b', b'n', b'm', b',', b'.', b'/', 0, 0,
        ],
        [0, 0, 0, b'\\', b' ', b' ', b' ', b' ', 0, 0, 0, 0, 0],
    ];
    const SHIFTED: [[u8; 13]; 6] = [
        [0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 8],
        *b"~!@#$%^&*()_+",
        *b"\tQWERTYUIOP{}",
        [
            0, b'A', b'S', b'D', b'F', b'G', b'H', b'J', b'K', b'L', b':', b'"', b'\n',
        ],
        [
            0, b'Z', b'X', b'C', b'V', b'B', b'N', b'M', b'<', b'>', b'?', 0, 0,
        ],
        [0, 0, 0, b'|', b' ', b' ', b' ', b' ', 0, 0, 0, 0, 0],
    ];

    /// The matrix scanner. A reading must hold steady for 15 ms before
    /// it counts as a press; the key must be released before the next
    /// press counts (no auto-repeat). Readings with more than a key
    /// plus a shift held are dropped, which also rejects ghosts.
    pub struct Keyboard {
        rows: [Output<'static>; 6],
        cols: [Input<'static>; 13],
        candidate: Option<(usize, usize)>,
        since_us: u64,
        down: Option<(usize, usize)>,
    }

    impl Keyboard {
        fn scan(&mut self) -> Option<(usize, usize, bool)> {
            let mut found = None;
            let mut held = 0usize;
            let mut shifted = false;
            for row in self.rows.iter_mut() {
                row.set_high();
            }
            for (r, row) in self.rows.iter_mut().enumerate() {
                row.set_low();
                let _ = self.cols.first().map(|col| col.is_low());
                for (c, col) in self.cols.iter().enumerate() {
                    if col.is_low() {
                        held += 1;
                        if (r, c) == (4, 0) || (r, c) == (4, 12) {
                            shifted = true;
                        } else if found.is_none() {
                            found = Some((r, c));
                        }
                    }
                }
                row.set_high();
            }
            if held <= 2 {
                found.map(|(r, c)| (r, c, shifted))
            } else {
                None
            }
        }
    }

    impl micro_esp32s3::Keys for Keyboard {
        fn next_byte(&mut self) -> Option<u8> {
            let now = esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_micros();
            let reading = self.scan().map(|(r, c, _)| (r, c));
            if reading.is_none() {
                self.candidate = None;
                self.down = None;
                return None;
            }
            if reading != self.candidate {
                self.candidate = reading;
                self.since_us = now;
                return None;
            }
            if self.down.is_some() || now.saturating_sub(self.since_us) < 15_000 {
                return None;
            }
            let (r, c, shifted) = self.scan()?;
            self.down = Some((r, c));
            let byte = if shifted {
                SHIFTED[r][c]
            } else {
                UNSHIFTED[r][c]
            };
            if byte == 0 { None } else { Some(byte) }
        }
    }

    type DevError = esp_hal::spi::Error;

    /// One SPI device with its chip select, as `mipidsi` expects:
    /// CS low for the transaction, high afterwards.
    pub struct Dev {
        spi: SpiDma<'static, Blocking>,
        cs: Output<'static>,
    }

    impl ErrorType for Dev {
        type Error = DevError;
    }

    impl SpiDevice<u8> for Dev {
        fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), DevError> {
            self.cs.set_low();
            let mut result = Ok(());
            for operation in operations {
                let step = match operation {
                    Operation::Read(buf) => self.spi.read(buf),
                    Operation::Write(buf) => self.spi.write(buf),
                    Operation::Transfer(read, write) => {
                        SpiBus::transfer(&mut self.spi, read, write)
                    }
                    Operation::TransferInPlace(buf) => self.spi.transfer_in_place(buf),
                    Operation::DelayNs(ns) => {
                        Delay::new().delay_ns(*ns);
                        Ok(())
                    }
                };
                if let Err(error) = step {
                    result = Err(error);
                    break;
                }
            }
            self.cs.set_high();
            result
        }
    }
}

#[cfg(feature = "qemu")]
mod console {
    use esp_hal::Blocking;
    use esp_hal::peripherals::Peripherals;
    use esp_hal::uart::{Config, Uart};

    /// UART0 (TX GPIO43) for stdout and UART1 (TX GPIO17) for stderr, as
    /// QEMU's first and second serial lines.
    pub struct Line(Uart<'static, Blocking>);

    /// No keyboard under QEMU: the third element is the empty key source.
    pub struct NoKeys;

    impl micro_esp32s3::Keys for NoKeys {
        fn next_byte(&mut self) -> Option<u8> {
            None
        }
    }

    pub fn open(p: Peripherals) -> Option<(Line, Option<Line>, Option<NoKeys>)> {
        let out = Uart::new(p.UART0, Config::default())
            .ok()?
            .with_tx(p.GPIO43);
        let err = Uart::new(p.UART1, Config::default())
            .ok()?
            .with_tx(p.GPIO17);
        Some((Line(out), Some(Line(err)), None))
    }

    impl micro_esp32s3::Serial for Line {
        fn write(&mut self, mut bytes: &[u8]) {
            while let Some(rest) = self.0.write(bytes).ok().and_then(|n| bytes.get(n..)) {
                if rest.is_empty() {
                    break;
                }
                bytes = rest;
            }
        }

        fn flush(&mut self) {
            let _ = self.0.flush();
        }
    }
}

fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

/// Writes formatted text to a serial line.
struct Text<'a>(&'a mut dyn Serial);

impl core::fmt::Write for Text<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.0.write(s.as_bytes());
        Ok(())
    }
}

#[esp_hal::main]
fn main() -> ! {
    heap::init();
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let Some((mut out, mut err, mut keyboard)) = console::open(peripherals) else {
        panic!("no console");
    };
    let start = now_us();
    out.write(b"agentica-micro: start\n");
    if let Some(err) = &mut err {
        err.write(b"agentica-micro: start\n");
    }
    let mut board = Board::new(
        &mut out,
        err.as_mut().map(|err| err as &mut dyn Serial),
        keyboard
            .as_mut()
            .map(|keys| keys as &mut dyn micro_esp32s3::Keys),
        now_us,
        heap::available,
    );
    let outcome = run_with_screen(PROGRAM, &mut board, |board, until| board.wait_until(until));
    drop(board);
    let line: &mut dyn Serial = match &mut err {
        Some(err) => err,
        None => &mut out,
    };
    let _ = writeln!(
        Text(line),
        "agentica-micro: exit {} steps={} heap={}B free_after_load={}B us={}",
        outcome.code,
        outcome.steps,
        heap::HEAP_BYTES,
        outcome.free_after_load,
        now_us().saturating_sub(start)
    );
    out.flush();
    if let Some(err) = &mut err {
        err.flush();
    }
    // Back to the start: on the badge the program ending (for example
    // `q` in the hub) restarts the chip into it again, instead of
    // sitting in a spin loop. The exit line above is already out.
    esp_hal::system::software_reset();
}

/// Prints where the panic came from on a console opened again, then halts.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // SAFETY: this handler never returns, so the drivers made at boot never
    // touch these peripherals again.
    let peripherals = unsafe { esp_hal::peripherals::Peripherals::steal() };
    if let Some((mut out, mut err, _keys)) = console::open(peripherals) {
        let line: &mut dyn Serial = match &mut err {
            Some(err) => err,
            None => &mut out,
        };
        match info.location() {
            Some(at) => {
                let _ = writeln!(
                    Text(line),
                    "agentica-micro: panic at {}:{}",
                    at.file(),
                    at.line()
                );
            }
            None => line.write(b"agentica-micro: panic\n"),
        }
        line.flush();
    }
    loop {
        core::hint::spin_loop();
    }
}
