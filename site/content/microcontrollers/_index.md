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

The host adapter supplies the `Clock`, `Console` and `Memory` ports, plus non-blocking stdin, as described in the [design](../design.md). The VM core supports cooperative tasks, channels and timers with one scheduler. I/O goes through the host's console. There are no files, network access or FFI on this target.

The shared mechanics come first, in [Board functions](board-functions.md). Then pick a board:

- [QEMU](qemu.md): try a program on QEMU's Cortex-M3 machine, with the `Serial` and `Gpio` host modules.
- [ESP32-S3 badge](esp32s3.md): build, flash and run the firmware on the AVM badge.
