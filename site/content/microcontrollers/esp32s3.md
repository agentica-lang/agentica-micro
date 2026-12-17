---
title: ESP32-S3 badge
weight: 3
description: Build, flash and run the firmware on the AVM badge (ESP32-S3).
---

The first board is the AVM badge (Goatmire Badge rev. v0.2): an ESP32-S3 at 240 MHz with 512 KiB of SRAM, 2 MB of PSRAM, 4 MB of flash, a USB-C port that is the chip's USB serial console, an ST7789 panel (320x240, SPI2, streamed by DMA with a dirty rectangle) and a 6x13 matrix keyboard. The adapter is `crates/adapters/esp32s3`, a workspace of its own on `esp-hal` 1.3.0. It embeds one `.agcb` (the hub program by default, see below), gives the VM a 272 KiB static heap by default, reads the clock from the system timer, and spins until each deadline. Allocations of at least 32 KiB (the panel canvas and the GIF buffers, and any large VM allocation) route to PSRAM when present, counted separately, so the internal heap is left mainly to the VM and small firmware buffers. It writes program output and errors to the USB serial console. That console sends only full 64-byte blocks, so the board flushes at each newline and before each wait. Last comes an `agentica-micro: exit ...` line with the step count, the heap size, the free bytes after load and the elapsed time; then the chip resets and runs the embedded program again. A panic prints `agentica-micro: panic at FILE:LINE` and halts the chip.

## Tools

The build needs Espressif's Xtensa toolchain (espup 0.19.0, toolchain 1.100.0.0) and espflash 4.7.0. The backup, flash and restore steps use esptool 5.7.0. The crate's `rust-toolchain.toml` names the `esp` channel but cannot pin its version, so install these versions.

```sh
cargo install espup --version 0.19.0 --locked
espup install --toolchain-version 1.100.0.0 --targets esp32s3
. ~/export-esp.sh
cargo install espflash --version 4.7.0 --locked
pip install esptool==5.7.0
```

## Build

`just esp32s3` checks, tests and builds the badge image, `crates/adapters/esp32s3/target/app.bin`, and prints its size. With espflash installed, it fails when the image does not fit the badge's factory partition (1,920 KiB). Set `MICRO_ESP32S3_PROGRAM` to the `.agcb` to embed (the default is the hub program, `fixtures/esp32s3/hub.agcb`) and `MICRO_ESP32S3_HEAP_BYTES` to the heap size:

```sh
MICRO_ESP32S3_PROGRAM=hello.agcb just esp32s3
```

With the hub program and its embedded GIF the image is about 750 KB.

## What runs on it: the hub

The default embedded program (`fixtures/esp32s3/hub.agc`) opens with a shield splash (up to 5 s, any key skips), then a focused menu, four entries per page: badge info (a drawn page, any key returns), echo test (loops until the line is `q`), a spin demo drawn frame by frame (any key exits) and a GIF demo (any key exits back to the menu). A fifth entry, quit, ends the program so the firmware restarts into the splash. Where drawing fails (the hosted runner), the same program falls back to a plain text menu over stdin and stdout. Under QEMU there is no keyboard and stdin is at end-of-input, so the text menu prints and its first read fails.

## The Screen module

`import {Screen} from "boards/esp32s3/screen"`. Colors are packed
RGB565 (`0` black, `65535` white). Coordinates clamp to -512..1024,
sizes to 0..1024, line width to 1..16, colors to 0..65535; off-panel
drawing is clipped.

The firmware embeds every GIF of `fixtures/esp32s3/gifs/` at build
time, so each one adds its bytes to the image (the build prints the
count and the total). A GIF is named by its file stem: `demo.gif` is
`"demo"`. Every file there must be `NAME.gif`, a plain file with a
GIF87a or GIF89a header, and NAME has only `a-z`, `0-9`, `_` and `-`;
anything else fails the build. Add a GIF to that folder and rebuild
to play it. Play one by name:

```agentica
case Screen.load_gif("demo")
  ok(clip) ->
    delay = Screen.next(clip).unwrap!
    while delay >= 0
      Task.sleep(delay)
      delay = Screen.next(clip).unwrap!
    end
    Screen.close(clip)
  error(_) -> puts("no gif here")
end
```

`next` returns the showing frame's delay in ms, or -1 when a key
stops the playback (the clip closes then) or the GIF ends.

Draw in draw mode (`present` shows the canvas and clears it):

```agentica
Screen.mode("draw").unwrap!
Screen.rect(0, 0, 320, 240, 0).unwrap!
Screen.line(10, 220, 310, 20, 2047, 2).unwrap!
Screen.text(16, 40, 65504, "HELLO").unwrap!
Screen.present().unwrap!
Screen.mode("text").unwrap!
```

Poll the keyboard without waiting (the key is spent):

```agentica
key = Screen.key()   # a key byte, or -1 when none is down
```

`line`, `rect`, `text` and `present` work in draw mode only.

| Call | What it does |
| --- | --- |
| `load_gif(name) -> Result[Clip]` | First frame of the named GIF. One clip at a time. |
| `next(clip) -> Result[Int]` | Next frame; delay in ms, or -1. |
| `close(clip) -> Void` | Stops playback, clears panel. Always succeeds. |
| `mode("draw" \| "text") -> Result[Void]` | Cleared canvas, or text again. |
| `line(x1, y1, x2, y2, color, width) -> Result[Void]` | Canvas line. |
| `rect(x, y, w, h, color) -> Result[Void]` | Filled rectangle. |
| `text(x, y, color, text) -> Result[Void]` | 6x10 font. |
| `present() -> Result[Void]` | Shows the drawn box, clears the canvas. |
| `key() -> Int` | A key byte, or -1. |

Failures are host errors handled with `case`: drawing outside draw
mode, `next` on a closed clip, a second `load_gif`, an unknown mode, a
call with no panel. `load_gif` with a name the firmware does not embed
fails with "no gif named that", and with a GIF that does not decode
with "cannot play that gif". The hosted runner's stub fails
`load_gif` (any name), `next` and the draws with "no screen here";
under QEMU `load_gif` fails with "no screen to play on" for a known
name and the draws with "draw mode is off". In both, `close` and
`mode("text")` succeed and `key()` returns -1.

The GIF decoder (`crates/adapters/esp32s3/src/gif.rs`) handles
palettes, transparency, interlacing and the four disposal modes,
loops at the trailer, and ends the stream instead of panicking on
malformed input; the embedded animation is generated in this
repository (see `fixtures/esp32s3/NOTICE.txt`).
## Keyboard

The scanner debounces each press for 15 ms and requires a release before the next press counts. Ordinary keys report their ASCII byte, except Esc, which reports 8 (backspace) on this board; the arrows report 28 (left), 29 (right), 30 (up) and 31 (down). Keys also reach the program as stdin, echoed as they are read — except while the GIF plays: then a key stops playback, is spent, and the reader gets a bare newline instead.

## Before you flash

The badge ships with its own firmware: the AtomVM virtual machine in the factory partition and the badge app in data partitions after it. Flashing this image replaces AtomVM, so the badge app does not run until you restore it. The NVS partition, at `0x9000` (24 KiB), holds the owner's profile, collected badges and Wi-Fi credentials. The steps below never write it.

Write only the app image at `0x10000`. Never use `cargo run` (it refuses), `espflash flash`, or a merged image from `espflash save-image --merge`: they write a bootloader at `0x0` and a partition table at `0x8000`, which deletes the badge app's partitions. Never erase the flash.

The badge shows up as a serial port. Its stable name is under `/dev/serial/by-id/`:

```sh
PORT=$(ls /dev/serial/by-id/usb-Espressif_USB_JTAG_serial_debug_unit_*)
```

esptool resets the chip over the USB serial port by itself, and the backup below shows that this works. If your board has BOOT and RESET buttons and esptool cannot connect, hold BOOT, press RESET, and release BOOT.

## Back up the badge

Read the whole flash twice and compare. The first read leaves the chip in its bootloader, so the badge app cannot write NVS between the two reads:

```sh
esptool --chip esp32s3 --port $PORT --after no-reset read-flash 0 ALL badge-full.bin
esptool --chip esp32s3 --port $PORT --before no-reset read-flash 0 ALL badge-check.bin
cmp badge-full.bin badge-check.bin
stat -c %s badge-full.bin
```

Each read prints `Detected flash size: 4MB`, and `stat` prints 4194304. If not, stop: this is not the badge these steps are for. `cmp` must print nothing. If it reports a difference, `cmp -l badge-full.bin badge-check.bin | head` lists the byte positions, counted from 1. Positions from 36,865 to 61,440 only (`0x9000` to `0xf000`) are NVS that the badge wrote between the reads: run both reads again. Any other difference: stop, and check the cable and the port. Keep `badge-full.bin` somewhere safe.

## Check before you write

These checks only read. Stop at the first one that fails, and do not flash.

1. The partition table, at `0x8000`, is the badge's. The sum must be `0043600bbb3a138775fd00e8982bd83d000b0a2ee852c84282d7540e046494c4`; the table lists `nvs`, `phy_init`, `factory` (at `0x10000`, size `0x1e0000`), `boot.avm`, `updater.avm` and `main.avm`.

   ```sh
   dd if=badge-full.bin of=badge-table.bin bs=4096 skip=8 count=1
   head -c 3072 badge-table.bin | sha256sum
   espflash partition-table --to-csv badge-table.bin
   ```

2. The factory slice of the backup, which the restore writes back, is a valid app image: `image-info` must report a valid checksum and a valid validation hash.

   ```sh
   dd if=badge-full.bin of=badge-factory.bin bs=4096 skip=16 count=480
   esptool --chip esp32s3 image-info badge-factory.bin
   ```

3. Secure boot and flash encryption are off: the report must have the lines `Secure Boot: Disabled` and `Flash Encryption: Disabled`. With either on, the chip would refuse or garble a plain image.

   ```sh
   esptool --chip esp32s3 --port $PORT get-security-info
   ```

## Flash

The badge keeps its own bootloader and partition table. Only the factory app partition, at `0x10000`, gets the new image:

```sh
esptool --chip esp32s3 --port $PORT write-flash 0x10000 crates/adapters/esp32s3/target/app.bin
espflash monitor --port $PORT
```

The monitor shows the program's output after the reset.

## Restore the original firmware

Write the factory partition back from the backup, read it again and compare. `cmp` must print nothing:

```sh
esptool --chip esp32s3 --port $PORT write-flash 0x10000 badge-factory.bin
esptool --chip esp32s3 --port $PORT read-flash 0x10000 0x1e0000 badge-factory-check.bin
cmp badge-factory.bin badge-factory-check.bin
espflash monitor --port $PORT
```

The monitor shows the AtomVM banner, then `Badge: starting`.

If anything else went wrong, write back everything except NVS: the bootloader and partition table (`0x0` to `0x9000`) and the rest from `0xf000`. The `keep` options write the bootloader exactly as it was read:

```sh
dd if=badge-full.bin of=badge-head.bin bs=4096 count=9
dd if=badge-full.bin of=badge-tail.bin bs=4096 skip=15
esptool --chip esp32s3 --port $PORT write-flash --flash-mode keep --flash-freq keep --flash-size keep 0x0 badge-head.bin 0xf000 badge-tail.bin
```

Only if NVS itself is damaged, write it back from the backup as a last resort:

```sh
dd if=badge-full.bin of=badge-nvs.bin bs=4096 skip=9 count=6
esptool --chip esp32s3 --port $PORT write-flash 0x9000 badge-nvs.bin
```

If the backup is lost, NVS cannot be recovered. To bring the badge app back, run `mix badge.base --vm-only` in the badge's own repository: it writes its AtomVM build at `0x10000` and its `boot.avm`.

## QEMU

Espressif's QEMU fork runs the image on `-machine esp32s3`. It has no USB serial device for that chip, so `--features qemu` moves the console to UART0 (stdout) and UART1 (stderr). On the badge those UART0 pins drive the IR LED, which is why the badge build does not use them. `just esp32s3-qemu-run PROGRAM [HEAP]` builds a merged flash image, runs it, and exits with the program's code. `ESP_QEMU` names the `qemu-system-xtensa` binary. `just esp32s3-qemu-check` runs the goldens of `arithmetic`, `strings`, `lists`, `maps`, `closures`, `results`, `task-basic`, `channel-fifo` and `json-round-trip`, and `heap-growth` with a 65,536-byte heap (`checks/esp32s3_qemu_test.agc`, run by the pinned Agentica release as for `just qemu-check`). Under QEMU, the heap left after load is 234,060 to 256,942 bytes of 262,144.
