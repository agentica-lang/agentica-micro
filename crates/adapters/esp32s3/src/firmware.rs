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
    use esp_hal::Blocking;
    use esp_hal::peripherals::Peripherals;
    use esp_hal::usb::usb_serial_jtag::{Config, UsbSerialJtag};

    /// The USB serial port of the chip (D+ GPIO20, D- GPIO19). With no
    /// host listening, a write times out and its bytes are dropped.
    pub struct Usb(UsbSerialJtag<'static, Blocking>);

    pub fn open(p: Peripherals) -> Option<(Usb, Option<Usb>)> {
        let usb = UsbSerialJtag::new(p.USB_DEVICE, p.GPIO20, p.GPIO19, Config::default());
        Some((Usb(usb.ok()?), None))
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
