---
title: agentica-micro
description: A small Rust VM for Agentica bytecode, for Android, the browser, microcontrollers, Linux and WASI.
---

agentica-micro runs programs written in [Agentica](https://www.agentica-lang.com/agentica/) on a phone, in a web page or on a microcontroller. It is a small virtual machine (VM) in Rust that loads the `.agcb` bytecode made by the official Agentica compiler. It is experimental.

| Where it runs | Start here |
| --- | --- |
| Android: apps with Android's own widgets, 2D and 3D drawing, sound and network | [Android](android/index.md) |
| The browser: programs that print or draw with `Canvas` | [The browser](browser.md) |
| The ESP32-S3 badge, and a Cortex-M in QEMU | [Microcontrollers](microcontrollers/_index.md) |
| Linux x86_64 and WASI, from the command line | [Getting started](getting-started.md) |

The VM has cooperative tasks, channels and timers. Values use reference counting, so there is no tracing garbage collector. The core is `no_std` Rust that uses `alloc`.

[Compatibility](compatibility.md) says which bytecode and which builtins it takes, and [Design](design.md) how it is made.

## What it is not

- It is not a replacement for the C VM on servers: it has no files, processes, FFI, HTTP server or TLS server.
- One VM runs one task at a time. [`Link`](getting-started.md#using-several-cores) runs several VMs, on Linux, on Android and in the browser.
