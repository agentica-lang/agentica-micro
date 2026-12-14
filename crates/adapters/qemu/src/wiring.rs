//! The `micro-board` wiring of QEMU's MPS2-AN385: the CMSDK APB UARTs, and
//! the two FPGA user LEDs as output pins (QEMU leaves the CMSDK GPIO blocks
//! unimplemented).

use micro_board::Wiring;

const UARTS: [usize; 5] = [
    0x4000_4000,
    0x4000_5000,
    0x4000_6000,
    0x4000_7000,
    0x4000_9000,
];
const DATA: usize = 0x00;
const STATE: usize = 0x04;
const CTRL: usize = 0x08;
const BAUDDIV: usize = 0x10;
const TX_FULL: u32 = 1;
const RX_FULL: u32 = 2;
const TX_RX_ENABLE: u32 = 3;
const CLOCK_HZ: u32 = 25_000_000;
const MIN_BAUDDIV: u32 = 16;

const LEDS: usize = 0x4002_8000;
const PINS: u32 = 2;

fn read(address: usize) -> u32 {
    // SAFETY: every address is a 32-bit register of the MPS2-AN385 memory map.
    unsafe { core::ptr::read_volatile(address as *const u32) }
}

fn write(address: usize, value: u32) {
    // SAFETY: as in `read`.
    unsafe { core::ptr::write_volatile(address as *mut u32, value) }
}

fn uart(number: u32) -> Option<usize> {
    UARTS.get(usize::try_from(number).ok()?).copied()
}

pub struct QemuWiring;

impl Wiring for QemuWiring {
    fn open_uart(&mut self, number: u32, baud: u32) -> Result<(), &'static str> {
        let base = uart(number).ok_or("no such port")?;
        let divider = CLOCK_HZ / baud.max(1);
        if divider < MIN_BAUDDIV {
            return Err("the baud rate is out of range");
        }
        write(base + BAUDDIV, divider);
        write(base + CTRL, TX_RX_ENABLE);
        // QEMU asks its serial backend for input again only on a DATA read.
        read(base + DATA);
        Ok(())
    }

    fn close_uart(&mut self, number: u32) {
        if let Some(base) = uart(number) {
            write(base + CTRL, 0);
        }
    }

    fn send(&mut self, number: u32, byte: u8) -> bool {
        let Some(base) = uart(number) else {
            return false;
        };
        if read(base + STATE) & TX_FULL != 0 {
            return false;
        }
        write(base + DATA, u32::from(byte));
        true
    }

    fn receive(&mut self, number: u32) -> Option<u8> {
        let base = uart(number)?;
        if read(base + STATE) & RX_FULL == 0 {
            return None;
        }
        Some(read(base + DATA) as u8)
    }

    fn pin_count(&self) -> u32 {
        PINS
    }

    fn direct(&mut self, _pin: u32, output: bool) -> Result<(), &'static str> {
        if output {
            Ok(())
        } else {
            Err("the pin is output only")
        }
    }

    fn set_level(&mut self, pin: u32, high: bool) {
        let bit = 1 << pin;
        let leds = read(LEDS);
        write(LEDS, if high { leds | bit } else { leds & !bit });
    }

    fn level(&self, pin: u32) -> bool {
        read(LEDS) & (1 << pin) != 0
    }

    fn reset_pin(&mut self, pin: u32) {
        self.set_level(pin, false);
    }
}
