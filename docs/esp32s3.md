# ESP32-S3 badge guide

How the badge target works: what the firmware is, how a program
uses the screen and the keyboard, and how to build and flash it.
The crate-level design (ports, memory model, versions) is in
[design.md](design.md); this page is the board in practice.

## The hardware

The target is the Goatmire Badge (ESP32-S3, 240 MHz, 4 MB flash,
2 MB PSRAM) with:

- an ST7789 panel, 320x240 landscape, on SPI2 (SCK 5, MOSI 8,
  MISO 9, CS 7, D/C 4, RST 6, backlight 3, active low);
- a 6x13 matrix keyboard (rows 38, 39, 40, 41, 42, 45; columns
  37, 36, 35, 48, 34, 33, 47, 46, 21, 18, 17, 16, 15);
- USB Serial/JTAG on D+ 20 and D- 19 as the console.

## Shape

The pure core (`micro-vm`) never touches hardware. The esp32s3
adapter (`crates/adapters/esp32s3`) splits in two: `lib.rs`
compiles and runs on the host (it is what the tests drive), and
`firmware.rs` is the on-chip code behind two small traits from
the library: `Serial` for the console line and `Panel` for the
screen. The `Panel` trait and the `Screen` function table live
in `micro-board` (`crates/adapters/board/src/screen.rs`), so
the hosted stub registers the exact same signatures.

```mermaid
flowchart TD
    P["Program (.agcb)<br/>hub.agc by default"] --> VM["micro-vm core"]
    VM --> B["Board (lib.rs)<br/>ports + Screen state"]
    B --> S["Serial: write / flush / tick"]
    B --> PA["Panel: gif, draw, present"]
    S --> O["Out: USB line + panel text"]
    PA --> OH["PanelOut: shared screen state"]
    O --> HW["ST7789 panel (SPI/DMA)<br/>USB Serial/JTAG"]
    OH --> HW
    K["Keyboard matrix scan"] --> B
```

The firmware embeds one program: `fixtures/esp32s3/hub.agcb`
unless `MICRO_ESP32S3_PROGRAM` points at another `.agcb` file
at build time (`build.rs` copies it next to the build output).
When the program ends, the firmware prints an `exit` line and
resets the chip, so the badge restarts into the program again.
Under the `qemu` feature there is no reset, no panel and no
keyboard: UART0/UART1 are the lines and every `Panel` call
declines.

## Build and flash

Needs espup's `esp` toolchain (see the crate's
`rust-toolchain.toml`).

```sh
just esp32s3   # fmt check, clippy, host tests, Xtensa build,
               # app image + size gate (0x1e0000 bytes)
```

`just esp32s3` leaves the image at
`crates/adapters/esp32s3/target/app.bin` when `espflash` is on
`PATH`. Flash it at the factory partition offset `0x10000`:

```sh
esptool --chip esp32s3 --port <port> write-flash 0x10000 \
  crates/adapters/esp32s3/target/app.bin
```

Useful build-time knobs, both read by `build.rs`:
`MICRO_ESP32S3_PROGRAM` (the `.agcb` to embed) and
`MICRO_ESP32S3_HEAP_BYTES` (internal heap size, 272 KiB by
default).

## The Screen module

The declaration a program imports is
`boards/esp32s3/screen.agc`. Colors are packed RGB565 integers:
`((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)`. Coordinates
clamp to -512..1024 and drawing off-panel is clipped; sizes
clamp to 0..1024, line width to 1..16, colors to 0..65535.

| Call | Returns | Notes |
|---|---|---|
| `open()` | `Result[Clip]` | Shows the embedded GIF's first frame. One clip at a time. |
| `next(clip)` | `Result[Int]` | Delay in ms of the frame now showing, or -1 (key down, or GIF ended). A key stops playback and closes the clip. |
| `close(clip)` | `Void` | Stops playback, clears the panel. Infallible and idempotent: closing a stopped clip is not an error. |
| `mode("draw")` | `Result[Void]` | Cleared canvas; stdout is dropped on the panel. Fails with no panel. Stops a playing GIF. |
| `mode("text")` | `Result[Void]` | Clears the panel; stdout is text again. |
| `line(x1,y1,x2,y2,color,width)` | `Result[Void]` | Draws on the canvas. Draw mode only. |
| `rect(x,y,w,h,color)` | `Result[Void]` | Filled rectangle. Draw mode only. |
| `text(x,y,color,text)` | `Result[Void]` | 6x10 font at the panel position. Draw mode only. |
| `present()` | `Result[Void]` | Streams the drawn box to the panel, then clears the canvas. Draw mode only. |
| `key()` | `Int` | One keyboard poll: byte of a key going down, or -1. Never waits. |

Failure is a host error the program can handle with `case`:
drawing or presenting outside draw mode, `next` on a closed
clip, a second `open`, an unknown mode name, or any call that
needs a panel where there is none. `present` streams the union
of the box drawn this frame and the box still shown from the
last one, then remembers only this frame's box, so the
streamed area shrinks back as frames draw less.

The first `next` after `open` returns the first frame's delay
(20 ms floor) without advancing: the frame is already on the
panel, and losing its delay would flash it for one frame.

## Keyboard

The scanner (in `firmware.rs`) debounces each press for 15 ms
and requires a release before the next press counts; no
auto-repeat. Two keys at once (key plus shift) are accepted;
more is dropped as a ghost.

Keys reach the program two ways:

- **stdin.** Reading a line echoes each key on the console as
  it is read. While the GIF player runs, a key instead stops
  playback, is spent (not echoed, not delivered), and hands
  the reader a bare newline, so whoever waits on a line wakes
  and can redraw. This is how the hub leaves the GIF demo.
- **`Screen.key()`.** One poll, no echo, no waiting. Polling
  spends the key: a playing GIF does not stop, and the next
  `next` will not see that key.

Ordinary keys report their ASCII byte (shifted where the key
has two legends). The arrows report 28 (left), 29 (right),
30 (up) and 31 (down); Enter reports `\n`, Backspace 8.

## The GIF player

The firmware embeds one generated animation
(`fixtures/esp32s3/demo-160x190.gif`, see its `NOTICE.txt`) and
decodes it on chip (`src/gif.rs`): global or local palettes,
transparency, the four disposal modes, interlaced frames, and
a loop back to the first frame at the trailer. Malformed input
ends the stream (`next` returns -1) instead of panicking; all
buffers reserve fallibly, and the large ones live in PSRAM
(next section). The program owns the pacing: it sleeps the
delay `next` returns and stops when it sees -1.

## Memory

The internal heap is one fixed region (272 KiB by default)
behind a counting allocator. Allocations of at least 32 KiB
(the 320x240 panel canvas and the GIF buffers) route to a
second allocator over PSRAM, counted separately; the VM's
free-bytes report stays the internal heap's, so
`RUNTIME-HEAP-LIMIT` keeps guarding what most allocations
use. See design.md section 5 for the general model.

## Console output in each mode

USB always hears the console text, so a diagnostic after a
failure in draw mode is not lost. The panel differs:

- text mode: stdout draws with the 6x10 font (ASCII; other
  bytes show as `?`), wrapping at the right edge and scrolling
  by clearing; a backspace erases one cell;
- draw mode: panel stdout is dropped and the `Screen` draws
  own the canvas until `present`.

The firmware also writes a `gfx fps=... frame=...ms
blit=...ms` report to USB about every two seconds while
frames are presented; that is the frame pacing measure.

## The hub program

`fixtures/esp32s3/hub.agc` is the default embedded program and
the reference for writing badge programs:

1. a shield splash for up to 5 s (any key skips it);
2. a focused menu, four entries per page, moved with the
   arrows, Tab/W/S/J/K or digits 1-5; Enter opens; `q` quits
   the program (the firmware then restarts into the splash);
3. badge info (a drawn page; any key returns), echo test
   (loops until the line is `q`), a spin demo drawn frame by
   frame through `Screen` (any key exits), and the GIF demo
   (any key exits, back to the menu).

Where `Screen.mode("draw")` fails (hosted, QEMU), the same
program falls back to a plain text menu over stdin/stdout, so
it runs under the native runner unchanged.

## Hosted stubs

The hosted adapter registers the same table with stub calls:
`open`, `next`, `line`, `rect`, `text` and `present` fail with
"no screen here"; `close` and `mode("text")` succeed (there is
nothing to close or leave); `mode("draw")` fails; `key()`
always returns -1. Programs that handle `Screen` errors run
on the host exactly as written.
