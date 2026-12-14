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

Compile it with Agentica 0.44.0, then build and run the firmware
with the bytecode embedded.

```sh
agentica compile hello.agc -o hello.agcb
just qemu-run hello.agcb
```

The program prints `hello` followed by a newline, and QEMU exits with status 0. The optional second argument sets the static heap size in bytes; the default is 524288:

```sh
just qemu-run hello.agcb 262144
```

A program that calls `System.exit(42)` makes QEMU exit with status 42. `just qemu-check` runs `fixtures/cli/heap-growth.agcb` with a 65,536-byte heap; it prints `before`, reports `RUNTIME-HEAP-LIMIT`, and exits with status 70.

## Image and RAM sizes

For the release build targeting `thumbv6m-none-eabi`, the firmware text is 321,132 bytes with the hello program embedded and 457,072 bytes with the nine sample programs. The static heap is 512 KiB by default and can be set at build time. The image uses about 4 KiB of other static RAM. Peak heap use and stack use have not been measured.

## ESP32-S3 badge

The first board is the AVM badge: an ESP32-S3 with 512 KiB of SRAM and a USB-C port that is the chip's USB serial console. The adapter is `crates/adapters/esp32s3`, a workspace of its own on `esp-hal` 1.3.0. It embeds one `.agcb`, gives the VM a 256 KiB static heap, reads the clock from the system timer, and spins until each deadline. It writes program output and errors to the USB serial console, then a last line such as `agentica-micro: exit 0 steps=131 heap=262144B free_after_load=255097B us=74656`. After that it waits until the next reset. A panic halts the chip.

### Tools

The build needs Espressif's Xtensa toolchain (espup 0.19.0, toolchain 1.100.0.0) and espflash 4.7.0. The backup, flash and restore steps use esptool 5.7.0.

```sh
cargo install espup --version 0.19.0 --locked
espup install --toolchain-version 1.100.0.0 --targets esp32s3
. ~/export-esp.sh
cargo install espflash --version 4.7.0 --locked
pip install esptool==5.7.0
```

### Build

`just esp32s3` checks, tests and builds the badge image, `crates/adapters/esp32s3/target/app.bin`, and prints its size. Set `MICRO_ESP32S3_PROGRAM` to the `.agcb` to embed (the default prints `hello`) and `MICRO_ESP32S3_HEAP_BYTES` to the heap size:

```sh
MICRO_ESP32S3_PROGRAM=$PWD/hello.agcb just esp32s3
```

With the hello program the image is 421,344 bytes. The badge's factory partition holds 1,920 KiB.

### Back up the badge first

The badge ships with its own firmware (AtomVM). Its NVS partition, at `0x9000` (24 KiB), holds the owner's profile, collected badges and Wi-Fi credentials. The steps below never write it. Read the whole flash to a file before the first flash, and keep the file.

Plug the badge in; it shows up as a serial port such as `/dev/ttyACM0`. If esptool cannot connect, hold BOOT, press RESET, and release BOOT. Ask for the flash size, then read that many bytes (here 16 MiB):

```sh
PORT=/dev/ttyACM0
esptool --chip esp32s3 --port $PORT flash-id
esptool --chip esp32s3 --port $PORT read-flash 0 0x1000000 badge-full.bin
esptool --chip esp32s3 --port $PORT read-flash 0 0x1000000 badge-check.bin
sha256sum badge-full.bin badge-check.bin
```

The two sums must match. Keep `badge-full.bin` somewhere safe.

### Flash

The badge keeps its own bootloader and partition table. Only the factory app partition, at `0x10000`, gets the new image:

```sh
esptool --chip esp32s3 --port $PORT write-flash 0x10000 crates/adapters/esp32s3/target/app.bin
espflash monitor --port $PORT
```

The monitor shows the program's output after a reset. Never write at address `0x0` with a merged image, and never erase the whole flash: both would destroy NVS.

### Restore the original firmware

Write back the factory partition from the backup (`0x10000` to `0x1f0000`):

```sh
dd if=badge-full.bin of=badge-factory.bin bs=4096 skip=16 count=480
esptool --chip esp32s3 --port $PORT write-flash 0x10000 badge-factory.bin
```

If anything else went wrong, write back everything except NVS: the bootloader and partition table (`0x0` to `0x9000`) and the rest from `0xf000`.

```sh
dd if=badge-full.bin of=badge-head.bin bs=4096 count=9
dd if=badge-full.bin of=badge-tail.bin bs=4096 skip=15
esptool --chip esp32s3 --port $PORT write-flash 0x0 badge-head.bin 0xf000 badge-tail.bin
```

### QEMU

Espressif's QEMU fork runs the image on `-machine esp32s3`. It has no USB serial device for that chip, so `--features qemu` moves the console to UART0 (stdout) and UART1 (stderr). On the badge those UART0 pins drive the IR LED, which is why the badge build does not use them. `just esp32s3-qemu-run PROGRAM [HEAP]` builds a merged flash image, runs it, and exits with the program's code. `ESP_QEMU` names the `qemu-system-xtensa` binary. `just esp32s3-qemu-check` runs the goldens of `arithmetic`, `strings`, `lists`, `maps`, `closures`, `results`, `task-basic`, `channel-fifo` and `json-round-trip`, and `heap-growth` with a 65,536-byte heap. Under QEMU, the heap left after load is 234,060 to 256,942 bytes of 262,144.
