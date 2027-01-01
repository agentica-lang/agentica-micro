---
title: Getting started
weight: 1
description: Download a release or build agentica-micro and run an Agentica program.
---

This page runs a program on Linux and on WASI. For the other targets, see
[Android](android/index.md), [The browser](browser.md) and
[Microcontrollers](microcontrollers/_index.md).

## Install

Each release on [GitHub Releases](https://github.com/agentica-lang/agentica-micro/releases) has a Linux x86_64 archive, a `wasm32-wasip1` module and `SHA256SUMS`. In the download folder, check the files and unpack the archive:

```sh
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf agentica-micro-*-linux-x86_64.tar.gz
./agentica-micro --version
```

## Compile and run a program

The official [`agentica`](https://www.agentica-lang.com/agentica/) compiler, 0.49.0 or newer, turns an Agentica source file into `.agcb` bytecode. Save this as `hello.agc`:

```agentica
def main() -> Void
  puts("Hello from Agentica")
end
```

```sh
agentica compile hello.agc -o hello.agcb
./agentica-micro run -- hello.agcb
```

## Options and exit codes

The arguments after the file go to the program as `System.args`. The options go before the `--`:

- `--max-heap SIZE` caps the heap. SIZE is a positive byte count with an optional K, M or G (binary, upper or lower case), up to 1024G on Linux and 4294967295 bytes on WASI. Without it there is no cap.
- `--max-steps N` limits the steps that the program may run. N is a positive integer.
- `--json` prints the diagnostic of a failure as JSON on standard error.

| Exit code | What it means |
| --- | --- |
| 0 | The program ended normally. |
| 1 | It failed. |
| 1 to 255 | The code that the program gave to `System.exit`. |
| 2 | The file cannot be read or is refused, or the command line is wrong. |
| 70 | The run used up the `--max-heap` budget (`RUNTIME-HEAP-LIMIT`). |
| 141 | The reader of standard output has gone. |

## Run with WASI

The WASI module has the same command line. Its runtime, such as Wasmtime, must give it the folder with the bytecode:

```sh
wasmtime run --dir=. -- agentica-micro-*-wasm32-wasip1.wasm run -- hello.agcb
```

## Build from source

Install Rust with rustup and [just](https://just.systems). `rust-toolchain.toml` pins the version of Rust and the targets, and rustup installs them for you.

```sh
cargo build --locked -p micro-native
target/debug/agentica-micro run -- hello.agcb
```

For WASI, the module is `target/wasm32-wasip1/release/agentica-micro-wasi.wasm`:

```sh
cargo build --locked --release --target wasm32-wasip1 -p micro-wasi
```

`just verify` checks the format, clippy, the tests, the builds for each target and the Rust docs.

## Using several cores

Programs on Linux, on [Android](android/index.md#link) and in
[the browser](browser.md#link) can use the `Link` host module to run the same
bytecode in several VMs at the same time. Copy the module declaration from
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
