# agentica-micro

agentica-micro is a small Rust virtual machine that loads and runs `.agcb` bytecode made by the official Agentica compiler.

It is built for small targets, including WASI and microcontrollers, with a `no_std` core that uses `alloc`.

The Linux native runner, WASI adapter, and QEMU Cortex-M samples are available today.

Phase 7 is done: the VM has cooperative tasks, channels, and timers.

The scheduler runs one task at a time; it does not run tasks in parallel.

Values use reference counting, so the VM has no tracing garbage collector.

Read [Getting started](getting-started.md), [Compatibility](compatibility.md), [Design](design.md), or [Roadmap](roadmap.md).
