# agentica-micro

An experimental, small second VM for Agentica bytecode (`.agcb`), written in Rust
and aimed at WASI and microcontrollers. Phases 1 to 6 are complete and cover
the core language, data values, diagnostics and the memory limit. Tasks and
channels are next.
See [issue #1][#1] for the roadmap.

Its targets include the browser, ESP32 and Raspberry Pi Pico. It also has a
native Linux CLI.

It does not compile. The official `agentica` compiler of the pinned release
makes the `.agcb` files, and this VM loads and runs them. It trusts that
bytecode: a bad file is the problem of whoever made it, so the loader checks
only what keeps the VM from panicking ([AGENTS.md](AGENTS.md), Rules).

Pinned upstream release: `0.43.0`. A file from another release is
refused (`crates/core/format/src/version.rs`).

## Status

- Phases 1 to 6 are done, starting with bytecode loading ([#7]).
- Tasks and channels are phase 7.
- The goal is [#1]. The plan and its owner decisions are in [#6]; phases 2
  to 10 are [#8] to [#16], in that order.

## Try it

Install the Rust toolchain in `rust-toolchain.toml` (rustup reads it).

```sh
cargo build --locked -p micro-native
target/debug/agentica-micro run -- prog.agcb
```

`prog.agcb` comes from the pinned compiler:
`agentica compile prog.agc -o prog.agcb`. A file that loads exits 0 with no
output. A refusal exits 2.

Pass `--max-heap SIZE` to cap the runtime heap. SIZE is a positive byte
count with an optional binary K, M or G suffix (case-insensitive), up to
1024G when the target can represent it. Without the flag there is no cap.
A run that exhausts this budget exits 70 with `RUNTIME-HEAP-LIMIT`.

## Check

`just verify` runs the format check, clippy, the tests, the builds for
`wasm32-wasip1` and `thumbv6m-none-eabi` (no std, so the core stays
`no_std`), and the docs. Clippy and the docs treat warnings as errors.
`just fmt` formats.

The pre-commit hook runs `just verify`. Enable it once per clone:

```sh
git config core.hooksPath .githooks
```

## Layout

- `crates/core/`: the `no_std` core: diagnostics, the bytecode format, the
  host ports and the VM.
- `crates/adapters/`: one crate per target. `native` is the Linux CLI.
- `crates/testkit/`: test helpers only: fixture tables and a fake host.
- `crates/tests/`: tests across crates: the dependency rule and the
  conformance goldens.
- `fixtures/`: test data: hand-built `.hex` rows, CLI files and the
  conformance manifest.
- `docs/design.md`: the design, with the folder tree and the memory rules.
- `.agents/skills/micro-development/`: recipes for the usual changes.

## Contribute

Read [AGENTS.md](AGENTS.md) first. Work from an issue and build only what it
asks. A PR is about 200 to 900 changed lines, with fixtures counted.

[#1]: https://github.com/agentica-lang/agentica-micro/issues/1
[#6]: https://github.com/agentica-lang/agentica-micro/issues/6
[#7]: https://github.com/agentica-lang/agentica-micro/issues/7
[#8]: https://github.com/agentica-lang/agentica-micro/issues/8
[#16]: https://github.com/agentica-lang/agentica-micro/issues/16
