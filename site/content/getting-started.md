# Getting started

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

Run `just qemu` to build and run the Cortex-M samples in QEMU.

The 0.1.0 release binaries are coming: a WASI `.wasm` module and a Linux x86_64 binary.
