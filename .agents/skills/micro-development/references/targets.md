# Targets

An adapter crate is the driver of its target: it implements the ports, owns
the entry point, the wait (`docs/design.md` section 3) and the memory region
(section 5). It uses `micro-vm` and `micro-ports` only; the load goes through
`Vm::load`, never `format`. It may dev-depend on `micro-testkit`. A
target-specific crate (a HAL, `wasm-bindgen`) belongs to the adapter, never to
the core.

| Target | Crate | Rust target | Wait | Notes |
|---|---|---|---|---|
| desktop, CI | `adapters/native` | host | `thread::sleep` or a poll | the command line; also the quickest manual check |
| WASI | `adapters/wasi` | `wasm32-wasip1` | `poll_oneoff` | first target of the spike; run under wasmtime |
| browser | `adapters/browser` | `wasm32-unknown-unknown` | JS event loop (`setTimeout`); never blocks | a `Waiting` status schedules the next `run` |
| ESP32 | `adapters/esp32` | Xtensa or RISC-V, by chip | light sleep until the deadline or a pin | needs the `esp` toolchain for Xtensa chips |
| Pico | `adapters/pico` | `thumbv6m-none-eabi` (RP2040) or `thumbv8m.main-none-eabihf` (RP2350) | `wfe` until the deadline | a global allocator over a static array |

## What every adapter does

1. Reserves the memory region and installs an allocator that counts it and
   answers `Memory::available()`. On a board: a static array under a global
   allocator (a simple first-fit list to start; the allocator crate is a pinned
   dependency of the adapter). On a hosted target: the system allocator inside a
   counting wrapper with a limit. This is the one place `unsafe` is allowed.
2. Builds a type that implements `Clock` and `Console` (`Host`).
3. Gets the `.agcb` bytes (a file, an argument, flash, a fetched buffer).
4. Sets the limits (`max_steps`; the heap limit is the region of step 1).
5. Calls `Vm::load`, then `run_to_end` with its own `wait` (the browser runs
   single turns instead).
6. Maps `Exit` to the exit of the target (an exit code, a log line, a return).
   A diagnostic prints its `code`.

Nothing else belongs in an adapter. If you copy logic between two adapters, it
belongs in the core or in a port.

## The checks

- Every PR: `micro-vm` builds for `wasm32-wasip1` and for `thumbv6m-none-eabi`
  (the second has no `std`, so it proves the core is `no_std`).
- `cargo test` runs on the host only. Target code that cannot run on the host
  keeps its logic in a function over `Host`, tested with `FakeHost`, and leaves
  the entry point thin.
- WASI: run the conformance tier under wasmtime in CI when the spike needs it
  (measure size, start time and speed, as issue #1 asks).

## A board gets its own workspace

While a board crate is empty it is a member of the root workspace. When it
takes a HAL crate or a special toolchain, move it:

1. `adapters/<board>/` becomes its own workspace (own `Cargo.toml` with
   `[workspace]`, own `rust-toolchain.toml`, own `Cargo.lock`), with path
   dependencies on the core crates. Its release profile sets `panic = "abort"`
   and keeps `overflow-checks = true`.
2. The root `Cargo.toml` lists it under `exclude`; `members` and the tables of
   `architecture.rs` change in the same PR.
3. A CI job builds it with its toolchain (one board is enough, as in issue #1).
4. Document how to flash and run it in this file.

## Adding a target

A crate is created with its first code. New folder in `crates/adapters/`, a
crate `micro-<target>`, `members`, a row in the table above and, if its name is
not in `RULES` of `architecture.rs`, a row there, and a build step in CI. Start
with a host that prints, to get `hello` running before anything else.
