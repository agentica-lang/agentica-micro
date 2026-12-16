//! The entry point on the chip: the heap, the console, the clock, and the
//! run of the embedded program.
mod heap;

use core::fmt::Write as _;

use esp_hal::time::Instant;
use micro_esp32s3::{Board, Serial, run};

esp_bootloader_esp_idf::esp_app_desc!();

const PROGRAM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/program.agcb"));

#[cfg(not(feature = "qemu"))]
mod console {
    use alloc::boxed::Box;

    use embedded_graphics::Drawable as _;
    use embedded_graphics::mono_font::{MonoTextStyle, ascii::FONT_6X10};
    use embedded_graphics::pixelcolor::{Rgb565, RgbColor as _};
    use embedded_graphics::prelude::{DrawTarget as _, Point};
    use embedded_graphics::text::Text;
    use embedded_hal::delay::DelayNs as _;
    use embedded_hal::spi::{ErrorType, Operation, SpiBus, SpiDevice};
    use esp_hal::Blocking;
    use esp_hal::delay::Delay;
    use esp_hal::gpio::{Level, Output, OutputConfig};
    use esp_hal::peripherals::Peripherals;
    use esp_hal::spi::master::{Config as SpiConfig, Spi};
    use esp_hal::time::Rate;
    use esp_hal::usb::usb_serial_jtag::{Config, UsbSerialJtag};
    use mipidsi::models::ST7789;
    use mipidsi::options::{ColorInversion, Orientation, Rotation};
    use mipidsi::{Builder, interface::SpiInterface};

    type Display =
        mipidsi::Display<SpiInterface<'static, Dev, Output<'static>>, ST7789, Output<'static>>;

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

    pub fn open(p: Peripherals) -> Option<(Out, Option<Usb>)> {
        let Peripherals {
            USB_DEVICE,
            GPIO20,
            GPIO19,
            SPI2,
            GPIO3,
            GPIO4,
            GPIO5,
            GPIO6,
            GPIO7,
            GPIO8,
            GPIO9,
            ..
        } = p;
        let usb = UsbSerialJtag::new(USB_DEVICE, GPIO20, GPIO19, Config::default());
        let screen = Screen::open(DisplayPins {
            spi2: SPI2,
            bl: GPIO3,
            dc: GPIO4,
            sck: GPIO5,
            rst: GPIO6,
            cs: GPIO7,
            mosi: GPIO8,
            miso: GPIO9,
        });
        Some((
            Out {
                usb: Usb(usb.ok()?),
                screen,
            },
            None,
        ))
    }

    impl micro_esp32s3::Serial for Out {
        fn write(&mut self, bytes: &[u8]) {
            self.usb.write(bytes);
            if let Some(screen) = &mut self.screen {
                screen.write(bytes);
            }
        }

        fn flush(&mut self) {
            self.usb.flush();
            if let Some(screen) = &mut self.screen {
                screen.flush();
            }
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

    /// Lines of stdout drawn on the panel, top to bottom, cleared when full.
    struct Screen {
        display: Display,
        bl: Output<'static>,
        line: [u8; 96],
        len: usize,
        y: i32,
    }

    /// The display pins, taken from `Peripherals` in `open`.
    struct DisplayPins {
        spi2: esp_hal::peripherals::SPI2<'static>,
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
                SpiConfig::default().with_frequency(Rate::from_mhz(40)),
            )
            .ok()?
            .with_sck(gpio5)
            .with_mosi(gpio8)
            .with_miso(gpio9);
            let dev = Dev {
                spi,
                cs: Output::new(gpio7, Level::High, OutputConfig::default()),
            };
            let buffer = Box::leak(Box::new([0u8; 512]));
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
            Some(Screen {
                display,
                bl,
                line: [0; 96],
                len: 0,
                y: 8,
            })
        }

        fn draw_line(&mut self) {
            if self.len == 0 {
                self.y = self.y.saturating_add(14);
            } else {
                let style = MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE);
                if let Ok(text) = core::str::from_utf8(&self.line[..self.len]) {
                    let _ = Text::new(text, Point::new(8, self.y), style).draw(&mut self.display);
                }
                self.len = 0;
                self.y = self.y.saturating_add(14);
            }
            if self.y > 232 {
                let _ = self.display.clear(Rgb565::BLACK);
                self.y = 8;
            }
            self.bl.set_low();
        }
    }

    impl micro_esp32s3::Serial for Screen {
        fn write(&mut self, bytes: &[u8]) {
            for byte in bytes {
                match byte {
                    b'\n' => self.draw_line(),
                    b'\r' => {}
                    // 48 characters at 6 px each fit the 320 px panel;
                    // longer lines wrap onto the next row.
                    _ => {
                        if self.len >= 48 {
                            self.draw_line();
                        }
                        self.line[self.len] = *byte;
                        self.len += 1;
                    }
                }
            }
        }

        fn flush(&mut self) {
            if self.len > 0 {
                self.draw_line();
            }
        }
    }

    type DevError = esp_hal::spi::Error;

    /// One SPI device with its chip select, as `mipidsi` expects:
    /// CS low for the transaction, high afterwards.
    pub struct Dev {
        spi: Spi<'static, Blocking>,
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

    pub fn open(p: Peripherals) -> Option<(Line, Option<Line>)> {
        let out = Uart::new(p.UART0, Config::default())
            .ok()?
            .with_tx(p.GPIO43);
        let err = Uart::new(p.UART1, Config::default())
            .ok()?
            .with_tx(p.GPIO17);
        Some((Line(out), Some(Line(err))))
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
    let Some((mut out, mut err)) = console::open(peripherals) else {
        panic!("no console");
    };
    let start = now_us();
    out.write(b"agentica-micro: start\n");
    if let Some(err) = &mut err {
        err.write(b"agentica-micro: start\n");
    }
    let mut board = Board {
        out: &mut out,
        err: err.as_mut().map(|err| err as &mut dyn Serial),
        now_us,
        free: heap::available,
    };
    let outcome = run(PROGRAM, &mut board, |board, until| board.wait_until(until));
    let line: &mut dyn Serial = match &mut board.err {
        Some(err) => &mut **err,
        None => &mut *board.out,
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
    board.flush();
    loop {
        core::hint::spin_loop();
    }
}

/// Prints where the panic came from on a console opened again, then halts.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // SAFETY: this handler never returns, so the drivers made at boot never
    // touch these peripherals again.
    let peripherals = unsafe { esp_hal::peripherals::Peripherals::steal() };
    if let Some((mut out, mut err)) = console::open(peripherals) {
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
