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
| Host | An adapter for the board's clock, console and stdin. |

The host adapter supplies the `Clock`, `Console` and `Memory` ports, plus non-blocking stdin, as described in the [design](design.md). The VM core supports cooperative tasks, channels and timers with one scheduler. I/O goes through the host's console. There are no files, network access or FFI on this target.

## Try a program in QEMU

The `just qemu-run` recipe builds the firmware for `thumbv6m-none-eabi` and runs it on QEMU's Cortex-M3 MPS2-AN385 machine. The `text` size below is the code that goes to flash.

Write `hello.agc`:

```agentica
def main() -> Void
  puts("hello")
end
```

Compile it with the official Agentica 0.43.0 compiler, then build and run the firmware with the bytecode embedded:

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

## First physical board

Phase 10 plans the first physical target as a Raspberry Pi Pico class board, with a console over USB serial or UART. Issue #6 decides the board and its RAM and flash floor.
