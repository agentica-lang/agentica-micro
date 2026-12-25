# agentica-micro

agentica-micro is a small virtual machine (VM) for Agentica bytecode. Agentica
is a programming language. Its compiler turns a program into a `.agcb` file,
which is bytecode: a compact form that a VM runs. The official `agentica` VM is
written in C. This project is a second VM, written in Rust, that runs the same
bytecode. It is experimental.

Read the [documentation](https://www.agentica-lang.com/agentica-micro/)
and the [changelog](CHANGELOG.md).

## Demo

The hub program ([`fixtures/esp32s3/hub.agc`](fixtures/esp32s3/hub.agc)) on
the ESP32-S3 badge: the menu, the badge info, the echo test, the spin demo and
the GIF, all driven from Agentica. Click the preview for the full video
([`demo/esp32s3-hub.mp4`](demo/esp32s3-hub.mp4)).

<a href="demo/esp32s3-hub.mp4"><img src="demo/esp32s3-hub.webp" width="270" alt="The agentica-micro hub program running on an ESP32-S3 badge: a menu, an info page, a spinning shape and a GIF on its screen, driven from its keyboard."></a>

## Install

Download the Linux x86_64 archive or the WASI module and `SHA256SUMS`
from the [releases page][releases].
In the download folder, check that each file you downloaded prints `OK`:

```sh
sha256sum --ignore-missing -c SHA256SUMS
```

On Linux x86_64, unpack the archive and run the binary:

```sh
tar -xzf agentica-micro-0.6.2-linux-x86_64.tar.gz
./agentica-micro --version
./agentica-micro run -- prog.agcb
```

For WASI preview 1, use a runtime such as Wasmtime. Give it access to the
folder with the bytecode:

```sh
wasmtime run --dir=. -- agentica-micro-0.6.2-wasm32-wasip1.wasm run -- prog.agcb
```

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

Pinned upstream release: `0.49.0`. Files from 0.49.0 or newer, with the same
format, are accepted; older ones are refused
(`crates/core/format/src/version.rs`).

## Status

The Linux CLI and WASI module run programs with tasks, channels and timers.
Run `just qemu` to try the Cortex-M samples in QEMU. To embed one compiled
program instead, run `just qemu-run fixtures/qemu/hello.agcb`. An optional
second argument sets the static heap in bytes (default 524288). The program
writes through semihosting, reads EOF on stdin and sets QEMU's exit status.
`just qemu-check` checks output, exit status and the heap limit; CI runs it
too. It needs the pinned Agentica release as `agentica` (or in `AGENTICA`).

`just browser prog.agcb` serves a page that runs the program, to this machine
and to the local network: what it prints and draws is in the page. The pictures
of `Canvas.load` are in the folder `assets` beside the program. Touches, the
mouse and a keyboard work, and Escape is `Event.Back`; the keyboard of a phone
does not open yet ([#237]).

The roadmap is [#1]. The plan and the owner's decisions are in [#6].

## Build and check

Install Rust with rustup. `rust-toolchain.toml` pins the Rust version and the
targets that the build needs (`wasm32-wasip1`, `wasm32-unknown-unknown` and
`thumbv6m-none-eabi`), so rustup installs them for you. Install
[just](https://just.systems) too.

```sh
just verify
```

`just verify` runs the format check, clippy, the tests, the builds for those
targets (`thumbv6m-none-eabi` has no std, so it proves the core is `no_std`),
and the docs. Clippy and the docs treat warnings as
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
- [docs/esp32s3.md](docs/esp32s3.md): the ESP32-S3 badge guide: build and
  flash, with a pointer to the full reference on the site.
- `.agents/skills/micro-development/`: recipes for the usual changes.

## Contribute

Read [AGENTS.md](AGENTS.md) first. Work from an issue and build only what it
asks. A PR is about 200 to 900 changed lines, with fixtures counted.

## License

Apache License 2.0. See [LICENSE](LICENSE).

[releases]: https://github.com/agentica-lang/agentica-micro/releases
[#1]: https://github.com/agentica-lang/agentica-micro/issues/1
[#6]: https://github.com/agentica-lang/agentica-micro/issues/6
[#237]: https://github.com/agentica-lang/agentica-micro/issues/237
