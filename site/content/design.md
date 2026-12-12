---
title: Design
weight: 3
description: The core, host ports, adapters, scheduler, and memory model.
---

The core is `no_std` Rust with `alloc`; it runs the VM without direct access to operating system services.

The `micro-ports` crate defines host ports such as `Clock`, `Console`, and non-blocking stdin; adapters provide those services.

The native, WASI, and QEMU adapters connect the core to their hosts, while `FakeHost` supplies a test host without real I/O.

The scheduler gives each task a turn in one FIFO queue; tasks cooperate by yielding, waiting on channels, or waiting for timers.

The core does not run tasks in parallel.

Values are immutable and use reference-counted `Rc` pointers; there is no tracing garbage collector.

See the repository's [design document](https://github.com/agentica-lang/agentica-micro/blob/main/docs/design.md) for the full architecture and memory rules.
