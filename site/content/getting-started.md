---
title: Getting started
weight: 1
description: Download a release or build agentica-micro and run an Agentica program.
---

## Install

Download a release from [GitHub Releases](https://github.com/agentica-lang/agentica-micro/releases) when one is available.

Each release on [GitHub Releases](https://github.com/agentica-lang/agentica-micro/releases) includes a Linux x86_64 tarball and a `wasm32-wasip1` module; `SHA256SUMS` provides checksums for both.

## Build from source

Install Rust with rustup and install [just](https://just.systems); the pinned Rust toolchain includes the WASI and Cortex-M targets.

Run `just verify` to check formatting, clippy, tests, target builds, and Rust documentation.

Build the Linux runner with `cargo build --locked -p micro-native`.

## Compile and run a program

The official `agentica` compiler turns an Agentica source file into `.agcb` bytecode.

```agentica
def main() -> Void
  puts("Hello from Agentica")
end
```

Run `agentica compile hello.agc -o hello.agcb`, then `target/debug/agentica-micro run -- hello.agcb`.

## Run with WASI

Build the WASI runner with `cargo build --locked --release --target wasm32-wasip1 -p micro-wasi`.

Run it with Wasmtime using `wasmtime run --dir=. -- target/wasm32-wasip1/release/agentica-micro-wasi.wasm run -- hello.agcb`.

## Run the QEMU samples

For details on embedding a program in a microcontroller image, see [Microcontrollers](microcontrollers/_index.md).

Run `just qemu` to build and run the Cortex-M samples in QEMU.

## Run on Android

To run a program in an Android app, with Android's own widgets, see [Android](android/index.md).


## Using several cores

Linux programs can use the `Link` host module to run the same bytecode on
several VM threads. Copy the module declaration from
[`boards/link/link.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/link/link.agc)
and define the message type in your program.

[Download the complete prime-counting example](https://raw.githubusercontent.com/agentica-lang/agentica-micro/main/fixtures/link/demo.agc)
as `demo.agc` and run it with one VM and then with four.

```sh
agentica compile demo.agc -o demo.agcb
agentica-micro run -- demo.agcb 1
agentica-micro run -- demo.agcb 4
```

The first VM divides the range, sends a part to each child, counts its own
part, then adds the results. Pass `auto` to choose up to eight VMs using
`Link.cores()`. Each VM costs a thread and about 80 KB before program data.
Messages are copied. Small jobs and work that sends large messages often
take longer to split than to run in one VM.

With `--max-heap`, N VMs have N times that budget after loading. Add the
pipes, which each take twice their requested room, and host memory. The
program has 256 slots including the first VM. A child keeps its slot until
its thread and both pipe ends are gone.
