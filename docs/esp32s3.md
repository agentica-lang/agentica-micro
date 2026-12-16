# ESP32-S3 badge

Short pointer for the badge target. The full reference (screen
module, keyboard, GIF player, memory) lives on the site: the
"ESP32-S3 badge" section of `site/content/microcontrollers.md`.
The module declaration a program imports,
`boards/esp32s3/screen.agc`, is the source of truth for the
`Screen` calls.

## Build and flash

Needs espup's `esp` toolchain (see the crate's
`rust-toolchain.toml`), espflash (for the app image and its
size gate) and esptool to flash:

```sh
just esp32s3   # fmt check, clippy, host tests, Xtensa build,
               # app image + size gate (0x1e0000 bytes)
esptool --chip esp32s3 --port <port> write-flash 0x10000 \
  crates/adapters/esp32s3/target/app.bin
```

Build-time knobs (`build.rs`):

- `MICRO_ESP32S3_PROGRAM`: the `.agcb` to embed (default:
  `fixtures/esp32s3/hub.agcb`);
- `MICRO_ESP32S3_HEAP_BYTES`: internal heap size (default
  272 KiB; allocations >= 32 KiB route to PSRAM, counted
  separately — see design.md section 5).

When the embedded program ends, the firmware prints an
`exit` line and resets the chip. Under the `qemu` feature
there is no panel, keyboard or reset: UART lines only, stdin
is at end-of-input, and `Screen` behaves as the hosted stubs
(open/next/draw/present fail; close and `mode("text")`
succeed; `key()` returns -1), so the hub's text menu prints
and its first read fails.
