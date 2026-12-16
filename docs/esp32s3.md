# ESP32-S3 badge

Short pointer for the badge target. The full reference lives
on the site: the "ESP32-S3 badge" section of
`site/content/microcontrollers/esp32s3.md`. The module declaration a
program imports, `boards/esp32s3/screen.agc`, is the source of
truth for the `Screen` calls.

## Build and flash

Needs espup's `esp` toolchain (see the crate's
`rust-toolchain.toml`), espflash (for the app image and its
size gate) and esptool to flash. Pin their versions and
source `~/export-esp.sh` as in the site's Tools steps; the
toolchain file names only the `esp` channel:

```sh
just esp32s3   # fmt check, clippy, host tests, Xtensa build
```

Back up the badge and run the site's "Before you flash"
checks first. Then flash:

```sh
PORT=$(ls /dev/serial/by-id/usb-Espressif_USB_JTAG_serial_debug_unit_*)
esptool --chip esp32s3 --port $PORT write-flash 0x10000 \
  crates/adapters/esp32s3/target/app.bin
```

Build-time knobs: `MICRO_ESP32S3_PROGRAM` (the `.agcb` to
embed; `build.rs` copies it, default the hub fixture) and
`MICRO_ESP32S3_HEAP_BYTES` (internal heap size, parsed in
`firmware/heap.rs`, default 272 KiB; large allocations route
to PSRAM — see design.md section 5).

When the embedded program ends, the firmware prints an
`exit` line and resets the chip. Under the `qemu` feature it
prints the line and spins instead; stdin is at end-of-input
and `Screen` has no panel.
