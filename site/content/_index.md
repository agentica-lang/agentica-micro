---
title: agentica-micro
description: A small Rust VM for Agentica bytecode on WASI and microcontrollers.
---

agentica-micro is a small Rust virtual machine that loads and runs `.agcb` bytecode made by the official Agentica compiler.

It is built for small targets, including WASI and microcontrollers, with a `no_std` core that uses `alloc`.

The Linux native runner, WASI adapter, and QEMU Cortex-M samples are available today.

Phase 7 is done: the VM has cooperative tasks, channels, and timers.

The scheduler runs one task at a time; it does not run tasks in parallel.

Values use reference counting, so the VM has no tracing garbage collector.

Read [Getting started](getting-started.md), [Microcontrollers](microcontrollers/_index.md), [Android](android/index.md), [Compatibility](compatibility.md), [Design](design.md), or [Roadmap](roadmap.md).

## What it is not

- It is not a replacement for the C VM on servers; it has no network, files, processes, or FFI yet.
- It uses one scheduler and runs one task at a time.
- It supports bytecode release 0.46.0.
