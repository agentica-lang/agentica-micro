# agentica-micro

agentica-micro is a small virtual machine (VM) for Agentica bytecode. Agentica
is a programming language. Its compiler turns a program into a `.agcb` file,
which is bytecode: a compact form that a VM runs. The official `agentica` VM is
written in C. This project is a second VM, written in Rust, that runs the same
bytecode. It is experimental.

It is built for WASI (the WebAssembly System Interface) and for small boards
such as the ESP32 and the Raspberry Pi Pico. Only the native Linux command line
tool exists today. The other targets are planned.

## Why it exists

- **Small.** The VM has no JIT (a compiler that makes machine code while the
  program runs) and no tracing garbage collector. Values are reference counted,
  so each one is freed when its last owner lets go.
- **Bounded.** The `--max-heap` flag caps the memory a run may use.
- **Portable.** The core is `no_std` Rust (no standard library), so it can run
  on targets with no operating system.

It does not compile. The official `agentica` compiler makes the `.agcb` files,
and this VM loads and runs them. It trusts that bytecode from the pinned
compiler: a bad file is the problem of whoever made it. The loader checks only
what keeps the VM from panicking ([AGENTS.md](AGENTS.md), Rules).

Pinned upstream release: `0.43.0`. A file from another release is refused
(`crates/core/format/src/version.rs`).

## Status

- Phases 1 to 6 are done: loading bytecode ([#7]), running programs, builtins
  and data values, diagnostics, and the memory limit (`--max-heap`).
- Next is phase 7: tasks and channels. After it come untyped JSON, the WASI
  adapter and the first board.
- The roadmap is [#1]. The plan and the owner's decisions are in [#6]. Phases 2
  to 10 are [#8] to [#16], in that order.

## Build and check

Install Rust with rustup. `rust-toolchain.toml` pins the Rust version and the
two targets that the build needs (`wasm32-wasip1` and `thumbv6m-none-eabi`),
so rustup installs them for you. Install [just](https://just.systems) too.

```sh
just verify
```

`just verify` runs the format check, clippy, the tests, the builds for
`wasm32-wasip1` and `thumbv6m-none-eabi` (the second has no std, so it proves
the core is `no_std`), and the docs. Clippy and the docs treat warnings as
errors. `just fmt` formats the code.

The pre-commit hook runs `just verify`. Enable it once per clone:

```sh
git config core.hooksPath .githooks
```

## Run a program

Compile the program with the official compiler, then run the bytecode with this
VM:

```sh
agentica compile prog.agc -o prog.agcb
cargo build --locked -p micro-native
target/debug/agentica-micro run -- prog.agcb
```

The arguments after the file go to the program as `System.args`. The `run`
command takes these options before the `--`:

- `--max-heap SIZE` caps the heap. SIZE is a positive byte count with an
  optional binary K, M or G suffix (case-insensitive), up to 1024G when the
  target can represent it. Without the flag there is no cap.
- `--max-steps N` limits the steps the program may run. N is a positive
  integer.
- `--json` prints a failure's diagnostic as JSON on standard error.

Exit codes:

- `0`: the program ended normally.
- `1`: a failure. A `System.exit` code from 1 to 255 exits with that code.
- `2`: the file cannot be read or is refused, or the command line is wrong.
- `70`: the run used up the `--max-heap` budget (`RUNTIME-HEAP-LIMIT`).
- `141`: the reader of standard output has gone.

## Layout

- `crates/core/`: the `no_std` core: diagnostics, the bytecode format, the
  host ports and the VM.
- `crates/adapters/`: one crate per target. `native` is the Linux CLI.
- `crates/testkit/`: test helpers only: fixture tables and a fake host.
- `crates/tests/`: tests across crates: the dependency rule and the
  conformance goldens.
- `fixtures/`: test data: hand-built `.hex` rows, CLI files and the
  conformance manifest. The `task-cancel` golden covers shutdown with live tasks.
  The `cancel_explicit` fixture exercises `Task.cancel` directly.
- [docs/design.md](docs/design.md): the design, with the folder tree and the
  memory rules.
- `.agents/skills/micro-development/`: recipes for the usual changes.

## Contribute

Read [AGENTS.md](AGENTS.md) first. Work from an issue and build only what it
asks. A PR is about 200 to 900 changed lines, with fixtures counted.

## License

Apache License 2.0. See [LICENSE](LICENSE).

[#1]: https://github.com/agentica-lang/agentica-micro/issues/1
[#6]: https://github.com/agentica-lang/agentica-micro/issues/6
[#7]: https://github.com/agentica-lang/agentica-micro/issues/7
[#8]: https://github.com/agentica-lang/agentica-micro/issues/8
[#16]: https://github.com/agentica-lang/agentica-micro/issues/16
