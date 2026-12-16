---
title: Microcontrollers
weight: 2
description: How the VM and an Agentica program run on a microcontroller.
---

A microcontroller image contains both the VM and one compiled program. The board has no file system or program loader, so changing the program means building and flashing the firmware again.

| Part | What goes into the firmware |
| --- | --- |
| VM | The `no_std` core, using `alloc` for heap memory. |
| Program | One `.agcb` file embedded at build time. |
| Memory | A static heap region, sized when the firmware is built. |
| Host | An adapter for the board's clock, console, stdin and optional host functions. |

The host adapter supplies the `Clock`, `Console` and `Memory` ports, plus non-blocking stdin, as described in the [design](design.md). The VM core supports cooperative tasks, channels and timers with one scheduler. I/O goes through the host's console. There are no files, network access or FFI on this target.

## Board functions

A board adapter can expose a function such as `Board.read` to an Agentica
`host module`. Fill a `micro_ports::HostRegistry` before loading the program.
For example, a function taking one `Int` and returning a `Bool` can read a
pin through the board's own `read_pin` function.

```rust
use micro_ports::{HostCall, HostFunction, HostRegistry, HostReturn, HostType, HostValue};
use micro_vm::Vm;

let functions = [HostFunction {
    key: "Board.read",
    params: &[HostType::Int],
    returns: HostReturn::Value(HostType::Bool),
    call: &|args| match args.as_slice() {
        [HostValue::Int(pin)] => read_pin(*pin).map(|level| HostCall::Done(HostValue::Bool(level))),
        _ => Err("expected a pin number"),
    },
}];
let vm = Vm::load_with_registry(bytes, HostRegistry::new(&functions))?;
```

Here `read_pin` returns `Result<bool, &'static str>` without blocking.
Match the parameter and return types to the Agentica declaration. Register
each name and argument count once. The loader rejects duplicates and pairs
already reserved by the VM, even if the program never calls them. A missing
function or wrong argument count fails at load time. The ordinary
`Vm::load` provides no board functions.

### Passing collections and records

A board can also exchange lists, maps, optionals, results and non-generic
structs and enums. Use nested types in the signature. For example,
`HostType::List(&HostType::Int)` describes `List[Int]`. To return two
readings, build the list header followed by its values.

```rust
use micro_ports::{HostCall, HostNode, HostTree, HostValue};

fn readings(a: i64, b: i64) -> Result<HostCall, &'static str> {
    let mut tree = HostTree::try_with_capacity(3).map_err(|_| "no room")?;
    for node in [
        HostNode::List(2),
        HostNode::Scalar(HostValue::Int(a)),
        HostNode::Scalar(HostValue::Int(b)),
    ] {
        tree.try_push(node).map_err(|_| "cannot buffer readings")?;
    }
    Ok(HostCall::Done(HostValue::Compound(tree)))
}
```

For incoming data, match `HostValue::Compound(tree)` and walk
`tree.nodes()`. Parents come first. A map gives each key followed by its
value. A struct gives its fields in declaration order. A failed Result
includes the full Error record and its causes.

### Resources

A `resource` in a host module is an opaque object the board owns, such
as an open serial port or a sensor. Describe its type as
`HostType::Resource("Counter")` (qualify the name when two modules use
the same short name) and return `HostValue::Resource(id)` with an id
from your own table. Later calls receive the same id back. A program
cannot compare, print or encode a resource; it can only store it and
hand it back. When the last program copy of a resource drops, the VM
queues a `HostRelease { name, id }`. Drain it between turns with
`vm.take_releases()` and free your state for that id. Passing a stale
id or a resource of another type fails the call with `RUNTIME-HOST`.
Returning an id that is still live shares it: one release comes after
the last copy drops. Reuse an id for a new resource only after you have
drained its release.

A function returns at most one resource: bare, or inside `Optional` or
`Result`. A return type with a resource inside a list, map, struct or
enum fails at load with `LOAD-HOST-NESTED-RESOURCE`. To hand over
several resources, return plain ids, or call once per resource.

### Calls that wait

A callback that needs to wait for hardware (for example, bytes on a
serial line) returns `HostCall::Pending(ticket)` with a ticket id of
your choice instead of blocking. Never reuse a ticket id: take it from
a counter. A cancel can arrive after you completed a ticket, and it
would name the new call if the id came back. The calling task parks;
other tasks keep running. When the event arrives, complete the call:

```rust
let done = vm.complete_host(ticket, Ok(HostValue::Bytes(bytes)))?;
```

`complete_host` returns `false` for an unknown or already completed
ticket. An `Err` outcome answers the call as a callback error would.
If the VM is out of memory it returns `RUNTIME-HEAP-LIMIT`; the call
stays pending and you keep the outcome. A resource you complete a call
with is the VM's once `complete_host` returns `true`: you get it back
as one release, as for a callback's return. If the waiting task is
cancelled, or the run ends, the VM calls the `on_cancel` hook of the
registry with a `HostCancel`; abandon your pending work then. If you
had completed it but the task never read the outcome, its `outcome`
gives that outcome back, so bytes taken from a device are not lost.
The hook runs at once, inside `vm.run`, before the program's next host
call, so it can put bytes back before another read takes newer ones.
A function that returns `HostCall::Pending` needs the hook: without it
the call fails with `RUNTIME-HOST`.

Keep the hook small. Do not panic in it: the panic leaves `vm.run` and
that cancel is lost. Do not allocate without bound: it shares the
heap, so reserve room ahead. It cannot reach the VM. Several cancels
(one `Task.cancel` of a task tree, or the end of the run) come in no
set order, so put data back by ticket or stream order. A VM dropped
before it finishes reports nothing.

A resource in a reported outcome is only a report: the VM still owns
it, the program may still use it, and its one release always comes
after the hook. Never free, reuse or keep a resource because its
ticket was cancelled; wait for its release.

The VM never tells you when a task reads its outcome. If you keep
something per completed ticket, check `vm.host_open(ticket)` between
turns: it is `true` while the call is parked or its outcome is unread,
and `false` once it was read, cancelled or the run ended. Drop what you
kept once it is `false`. This is one more reason never to reuse a
ticket id (see above): `host_open` would be `true` again for the new
call, and the old record would stay.

```rust
let hook = |cancel: HostCancel| board.abandon(cancel);
let registry = HostRegistry::new(&functions).on_cancel(&hook);
```

Each turn may report `Wait.host` while tasks wait this way. `run_to_end`
cannot complete tickets, so an adapter with waiting calls drives
`vm.run` itself: run turns, poll your hardware, complete tickets, and
drain releases between turns.

## Try a program in QEMU

The `just qemu-run` recipe builds the firmware for `thumbv6m-none-eabi` and runs it on QEMU's Cortex-M3 MPS2-AN385 machine. The `text` size below is the code that goes to flash.

Write `hello.agc`:

```agentica
def main() -> Void
  puts("hello")
end
```

Compile it with Agentica 0.45.0, then build and run the firmware
with the bytecode embedded.

```sh
agentica compile hello.agc -o hello.agcb
just qemu-run hello.agcb
```

The program prints `hello` followed by a newline, and QEMU exits with status 0. The optional second argument sets the static heap size in bytes; the default is 524288:

```sh
just qemu-run hello.agcb 262144
```

A program that calls `System.exit(42)` makes QEMU exit with status 42. `just qemu-check` runs sixteen programs and compares each exit status, stdout and stderr with the files next to the program (`NAME.expected` for stdout, `NAME.stderr` and `NAME.exit` when they are not empty and 0): `hello`, an old bytecode file (exit 2), `System.exit(42)`, `fixtures/qemu/heap-growth.agcb` with a 65,536-byte heap (it prints `before`, reports `RUNTIME-HEAP-LIMIT`, and exits with status 70), and the board programs of `fixtures/board/` described below. The check is `checks/qemu_test.agc`, which the pinned Agentica release runs with `agentica test`: put that `agentica` on `PATH`, or its path in `AGENTICA`. CI runs it on every pull request; `just esp32s3-qemu-check` runs locally only.

## Serial and Gpio on the QEMU board

The QEMU board ships two host modules, declared in `boards/qemu/serial.agc` and `boards/qemu/gpio.agc`. Import them by path from your program; the firmware provides their functions.

- `Serial.open(number, baud)` opens UART 0 to 4 and returns a `Serial.Port`. Port 0 is QEMU's first serial line, the terminal that runs `just qemu-run`.
- `Serial.write(port, data)` sends what the transmitter takes now and returns how many bytes.
- `Serial.read(port, max, timeout_ms)` returns 1 to `max` bytes. If none are there it parks the task, so other tasks keep running, and fails with an error when `timeout_ms` passes first. A timeout of 0 only looks. Reads waiting on one port get the bytes in the order they were made, and the bytes of a read whose task is cancelled before it takes them go to the next reads.
- `Serial.close(port)` closes the port at once. A read waiting on it fails.
- `Gpio.open(number)` returns a `Gpio.Pin`. On QEMU, pins 0 and 1 are the two user LEDs of the FPGA, so they are outputs only: `Gpio.set_output(pin, false)` fails. Call `Gpio.set_output(pin, true)` before `Gpio.write(pin, high)`; `Gpio.read(pin)` reads the level back.

A port or pin also closes at the end of the turn in which the program drops its last copy, and when the program ends; a pin goes back to low. Opening a port or pin that is already open fails. A program builds the bytes it sends with `"text".bytes`, `+` and `Bytes.from_list`, and reads the bytes it gets with `length`, `[i]`, `slice`, `index`, `to_i` and `String.from_bytes`.

This program echoes what arrives on port 0 until the line is quiet for 200 ms, then lights LED 0:

```agentica
import {Gpio} from "boards/qemu/gpio"
import {Serial} from "boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  echoing = true
  while echoing
    case Serial.read(port, 64, 200)
      ok(data) -> _ = Serial.write(port, data).unwrap!
      error(_) -> echoing = false
    end
  end
  led = Gpio.open(0).unwrap!
  Gpio.set_output(led, true).unwrap!
  Gpio.write(led, true).unwrap!
  puts(Gpio.read(led).unwrap!)
end
```

Save it at the root of the repository as `echo.agc` and give the firmware an input file as the third argument:

```sh
agentica compile echo.agc -o echo.agcb
printf 'ping\n' > input.txt
just qemu-run echo.agcb 524288 input.txt
```

It prints `ping` and `true`. A program that calls a module the board does not have, such as `Radio.send`, is refused before it runs, with exit status 2.

## Image and RAM sizes

For the release build targeting `thumbv6m-none-eabi`, the firmware text is about 360 KB with the hello program embedded and about 490 KB with the nine sample programs. The exact count changes by a few hundred bytes with the path of the checkout, which the panic locations of the path dependencies hold. The static heap is 512 KiB by default and can be set at build time. The image uses about 4 KiB of other static RAM. Peak heap use and stack use have not been measured.

## ESP32-S3 badge

The first board is the AVM badge (Goatmire Badge rev. v0.2): an ESP32-S3 at 240 MHz with 512 KiB of SRAM, 2 MB of PSRAM, 4 MB of flash, a USB-C port that is the chip's USB serial console, an ST7789 panel (320x240, SPI2, streamed by DMA with a dirty rectangle) and a 6x13 matrix keyboard. The adapter is `crates/adapters/esp32s3`, a workspace of its own on `esp-hal` 1.3.0. It embeds one `.agcb` (the hub program by default, see below), gives the VM a 272 KiB static heap by default, reads the clock from the system timer, and spins until each deadline. Allocations of at least 32 KiB (the panel canvas and the GIF buffers, and any large VM allocation) route to PSRAM when present, counted separately, so the internal heap is left mainly to the VM and small firmware buffers. It writes program output and errors to the USB serial console. That console sends only full 64-byte blocks, so the board flushes at each newline and before each wait. Last comes an `agentica-micro: exit ...` line with the step count, the heap size, the free bytes after load and the elapsed time; then the chip resets and runs the embedded program again. A panic prints `agentica-micro: panic at FILE:LINE` and halts the chip.

### Tools

The build needs Espressif's Xtensa toolchain (espup 0.19.0, toolchain 1.100.0.0) and espflash 4.7.0. The backup, flash and restore steps use esptool 5.7.0. The crate's `rust-toolchain.toml` names the `esp` channel but cannot pin its version, so install these versions.

```sh
cargo install espup --version 0.19.0 --locked
espup install --toolchain-version 1.100.0.0 --targets esp32s3
. ~/export-esp.sh
cargo install espflash --version 4.7.0 --locked
pip install esptool==5.7.0
```

### Build

`just esp32s3` checks, tests and builds the badge image, `crates/adapters/esp32s3/target/app.bin`, and prints its size. With espflash installed, it fails when the image does not fit the badge's factory partition (1,920 KiB). Set `MICRO_ESP32S3_PROGRAM` to the `.agcb` to embed (the default is the hub program, `fixtures/esp32s3/hub.agcb`) and `MICRO_ESP32S3_HEAP_BYTES` to the heap size:

```sh
MICRO_ESP32S3_PROGRAM=hello.agcb just esp32s3
```

With the hub program and its embedded GIF the image is about 750 KB.

### What runs on it: the hub

The default embedded program (`fixtures/esp32s3/hub.agc`) opens with a shield splash (up to 5 s, any key skips), then a focused menu, four entries per page: badge info (a drawn page, any key returns), echo test (loops until the line is `q`), a spin demo drawn frame by frame (any key exits) and a GIF demo (any key exits back to the menu). A fifth entry, quit, ends the program so the firmware restarts into the splash. Where drawing fails (the hosted runner), the same program falls back to a plain text menu over stdin and stdout. Under QEMU there is no keyboard and stdin is at end-of-input, so the text menu prints and its first read fails.

### The Screen module

A program imports `Screen` from `boards/esp32s3/screen.agc` (host module; the declaration is the reference). Colors are packed RGB565 integers. Coordinates clamp to -512..1024, sizes to 0..1024, line width to 1..16 and colors to 0..65535; off-panel drawing is clipped.

| Call | Returns | Notes |
|---|---|---|
| `open()` | `Result[Clip]` | Shows the embedded GIF's first frame. One clip at a time. |
| `next(clip)` | `Result[Int]` | Delay in ms of the frame now showing, or -1 (a key is down, or the GIF ended). A key stops playback and closes the clip. |
| `close(clip)` | `Void` | Stops playback and clears the panel. Infallible and idempotent. |
| `mode(name)` | `Result[Void]` | `"draw"`: cleared canvas, panel stdout dropped. `"text"`: panel cleared, stdout is text again. |
| `line(x1, y1, x2, y2, color, width)` | `Result[Void]` | Canvas line. Draw mode only. |
| `rect(x, y, w, h, color)` | `Result[Void]` | Filled rectangle. Draw mode only. |
| `text(x, y, color, text)` | `Result[Void]` | 6x10 font at the panel position. Draw mode only. |
| `present()` | `Result[Void]` | Streams the drawn box to the panel, then clears the canvas. Draw mode only. |
| `key()` | `Int` | One keyboard poll: a key byte, or -1. Never waits, and spends the key. |

Failures are host errors a program handles with `case`: drawing outside draw mode, `next` on a closed clip, a second `open`, an unknown mode name, or a panel call with no panel. On the hosted runner the stub table fails `open`, `next` and the draws with "no screen here"; under QEMU the same calls fail with other texts (`open`: "no gif on this board"; draws: "draw mode is off"). In both, `close` and `mode("text")` succeed and `key()` returns -1. The GIF decoder (`crates/adapters/esp32s3/src/gif.rs`) handles palettes, transparency, interlacing and the four disposal modes, loops at the trailer, and ends the stream instead of panicking on malformed input; the embedded animation is generated in this repository (see `fixtures/esp32s3/NOTICE.txt`).

### Keyboard

The scanner debounces each press for 15 ms and requires a release before the next press counts. Ordinary keys report their ASCII byte, except Esc, which reports 8 (backspace) on this board; the arrows report 28 (left), 29 (right), 30 (up) and 31 (down). Keys also reach the program as stdin, echoed as they are read — except while the GIF plays: then a key stops playback, is spent, and the reader gets a bare newline instead.

### Before you flash

The badge ships with its own firmware: the AtomVM virtual machine in the factory partition and the badge app in data partitions after it. Flashing this image replaces AtomVM, so the badge app does not run until you restore it. The NVS partition, at `0x9000` (24 KiB), holds the owner's profile, collected badges and Wi-Fi credentials. The steps below never write it.

Write only the app image at `0x10000`. Never use `cargo run` (it refuses), `espflash flash`, or a merged image from `espflash save-image --merge`: they write a bootloader at `0x0` and a partition table at `0x8000`, which deletes the badge app's partitions. Never erase the flash.

The badge shows up as a serial port. Its stable name is under `/dev/serial/by-id/`:

```sh
PORT=$(ls /dev/serial/by-id/usb-Espressif_USB_JTAG_serial_debug_unit_*)
```

esptool resets the chip over the USB serial port by itself, and the backup below shows that this works. If your board has BOOT and RESET buttons and esptool cannot connect, hold BOOT, press RESET, and release BOOT.

### Back up the badge

Read the whole flash twice and compare. The first read leaves the chip in its bootloader, so the badge app cannot write NVS between the two reads:

```sh
esptool --chip esp32s3 --port $PORT --after no-reset read-flash 0 ALL badge-full.bin
esptool --chip esp32s3 --port $PORT --before no-reset read-flash 0 ALL badge-check.bin
cmp badge-full.bin badge-check.bin
stat -c %s badge-full.bin
```

Each read prints `Detected flash size: 4MB`, and `stat` prints 4194304. If not, stop: this is not the badge these steps are for. `cmp` must print nothing. If it reports a difference, `cmp -l badge-full.bin badge-check.bin | head` lists the byte positions, counted from 1. Positions from 36,865 to 61,440 only (`0x9000` to `0xf000`) are NVS that the badge wrote between the reads: run both reads again. Any other difference: stop, and check the cable and the port. Keep `badge-full.bin` somewhere safe.

### Check before you write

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

### Flash

The badge keeps its own bootloader and partition table. Only the factory app partition, at `0x10000`, gets the new image:

```sh
esptool --chip esp32s3 --port $PORT write-flash 0x10000 crates/adapters/esp32s3/target/app.bin
espflash monitor --port $PORT
```

The monitor shows the program's output after the reset.

### Restore the original firmware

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

### QEMU

Espressif's QEMU fork runs the image on `-machine esp32s3`. It has no USB serial device for that chip, so `--features qemu` moves the console to UART0 (stdout) and UART1 (stderr). On the badge those UART0 pins drive the IR LED, which is why the badge build does not use them. `just esp32s3-qemu-run PROGRAM [HEAP]` builds a merged flash image, runs it, and exits with the program's code. `ESP_QEMU` names the `qemu-system-xtensa` binary. `just esp32s3-qemu-check` runs the goldens of `arithmetic`, `strings`, `lists`, `maps`, `closures`, `results`, `task-basic`, `channel-fifo` and `json-round-trip`, and `heap-growth` with a 65,536-byte heap (`checks/esp32s3_qemu_test.agc`, run by the pinned Agentica release as for `just qemu-check`). Under QEMU, the heap left after load is 234,060 to 256,942 bytes of 262,144.
